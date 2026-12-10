use crate::primitives::{FaceOrientation, Shape};
use cxx::UniquePtr;
use glam::{dvec2, dvec3, DVec2, DVec3};
use opencascade_sys::ffi;

/// Which face a run of triangles came from. `start`/`count` are in triangles.
#[derive(Debug, Clone, Copy)]
pub struct FaceRun {
    /// Position in the shape's own face traversal, counted across the faces
    /// this mesher skips. Not the run's position. See PARCAD-CHANGES.md.
    pub face: usize,
    pub start: usize,
    pub count: usize,
}

#[derive(Debug, Clone)]
pub struct Mesh {
    pub vertices: Vec<DVec3>,
    pub uvs: Vec<DVec2>,
    /// Each vertex's own surface parameters on its face, as the triangulation
    /// holds them — `uvs` is these normalised per face for texturing. Added
    /// for parcad; see PARCAD-CHANGES.md.
    pub face_uvs: Vec<DVec2>,
    pub normals: Vec<DVec3>,
    pub indices: Vec<usize>,
    /// One run per *triangulated* face, in traversal order — so shorter than
    /// the shape's face count when a face carried none.
    pub faces: Vec<FaceRun>,
}

/// What `BRepMesh_IncrementalMesh` is asked for: the `IMeshTools_Parameters`
/// fields parcad sets, defaulting to what [`Mesher::new`] has always passed.
/// Added for parcad; see PARCAD-CHANGES.md.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshSettings {
    /// Linear deflection of edges and, unless `deflection_interior`, faces, mm.
    pub deflection: f64,
    /// Angular deflection of edges, rad.
    pub angle: f64,
    /// Linear deflection inside faces; 0 for `deflection`.
    pub deflection_interior: f64,
    /// Angular deflection inside faces; 0 for twice `angle`.
    pub angle_interior: f64,
    /// Shortest mesh edge; 0 for a tenth of the smaller deflection.
    pub min_size: f64,
    pub in_parallel: bool,
    pub relative: bool,
    pub internal_vertices: bool,
    pub control_surface_deflection: bool,
    pub control_surface_deflection_all_surfaces: bool,
    pub adjust_min_size: bool,
    pub force_face_deflection: bool,
    pub allow_quality_decrease: bool,
    pub delabella: bool,
}

impl Default for MeshSettings {
    fn default() -> Self {
        Self {
            deflection: 0.01,
            angle: 0.5,
            deflection_interior: 0.0,
            angle_interior: 0.0,
            min_size: 0.0,
            in_parallel: true,
            relative: false,
            internal_vertices: true,
            control_surface_deflection: true,
            control_surface_deflection_all_surfaces: false,
            adjust_min_size: false,
            force_face_deflection: false,
            allow_quality_decrease: false,
            delabella: false,
        }
    }
}

impl MeshSettings {
    /// In the order `parcad_mesh` (include/surfacing.hxx) reads them.
    pub(crate) fn packed(&self) -> [f64; 14] {
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        [
            self.deflection,
            self.angle,
            self.deflection_interior,
            self.angle_interior,
            self.min_size,
            flag(self.in_parallel),
            flag(self.relative),
            flag(self.internal_vertices),
            flag(self.control_surface_deflection),
            flag(self.control_surface_deflection_all_surfaces),
            flag(self.adjust_min_size),
            flag(self.force_face_deflection),
            flag(self.allow_quality_decrease),
            flag(self.delabella),
        ]
    }
}

pub struct Mesher {
    inner: UniquePtr<ffi::BRepMesh_IncrementalMesh>,
}

impl Mesher {
    pub fn new(shape: &Shape) -> Self {
        let inner = ffi::BRepMesh_IncrementalMesh_ctor_full(&shape.inner, 0.01, false, 0.5, true);

        if !inner.IsDone() {
            // TODO(bschwind) - Add proper Error type and return Result.
            panic!("Call to ffi::BRepMesh_IncrementalMesh_ctor failed");
        }

        Self { inner }
    }

    pub fn mesh(mut self) -> Mesh {
        let triangulated_shape = ffi::TopoDS_Shape_to_owned(self.inner.pin_mut().Shape());
        Mesh::read(&Shape { inner: triangulated_shape })
    }
}

impl Mesh {
    /// The triangulation already on `shape`'s faces, as it stands.
    pub fn read(triangulated_shape: &Shape) -> Mesh {
        let mut vertices = vec![];
        let mut uvs = vec![];
        let mut face_uvs = vec![];
        let mut normals = vec![];
        let mut indices = vec![];
        let mut faces = vec![];

        for (face_index, face) in triangulated_shape.faces().enumerate() {
            let mut location = ffi::TopLoc_Location_ctor();

            let triangulation_handle =
                ffi::BRep_Tool_Triangulation(&face.inner, location.pin_mut());

            let Ok(triangulation) = ffi::Handle_Poly_Triangulation_Get(&triangulation_handle)
            else {
                // TODO(bschwind) - Do better error handling, use Results.
                println!("Encountered a face with no triangulation");
                continue;
            };

            let index_offset = vertices.len();
            let face_point_count = triangulation.NbNodes();

            for i in 1..=face_point_count {
                let mut point = ffi::Poly_Triangulation_Node(triangulation, i);
                point.pin_mut().Transform(&ffi::TopLoc_Location_Transformation(&location));
                vertices.push(dvec3(point.X(), point.Y(), point.Z()));
            }

            let mut u_min = f64::INFINITY;
            let mut v_min = f64::INFINITY;

            let mut u_max = f64::NEG_INFINITY;
            let mut v_max = f64::NEG_INFINITY;

            for i in 1..=(face_point_count) {
                let uv = ffi::Poly_Triangulation_UV(triangulation, i);
                let (u, v) = (uv.X(), uv.Y());

                u_min = u_min.min(u);
                v_min = v_min.min(v);

                u_max = u_max.max(u);
                v_max = v_max.max(v);

                uvs.push(dvec2(u, v));
                face_uvs.push(dvec2(u, v));
            }

            // Normalize the newly added UV coordinates.
            for uv in &mut uvs[index_offset..(index_offset + face_point_count as usize)] {
                uv.x = (uv.x - u_min) / (u_max - u_min);
                uv.y = (uv.y - v_min) / (v_max - v_min);

                if face.orientation() != FaceOrientation::Forward {
                    uv.x = 1.0 - uv.x;
                }
            }

            // Add in the normals.
            // TODO(bschwind) - Use `location` to transform the normals.
            let normal_array = ffi::Array1OfDir_ctor(0, face_point_count);

            ffi::compute_normals(&face.inner, &triangulation_handle);

            // A reversed face's material lies on the other side of its surface,
            // which is why the winding below is flipped for it; the surface
            // normals OCCT computes do not know that, so they are flipped here
            // too. Without this every underside of a box pointed into the
            // solid and rendered unlit.
            let flip = if face.orientation() == FaceOrientation::Forward { 1.0 } else { -1.0 };
            // TODO(bschwind) - Why do we start at 1 here?
            for i in 1..(normal_array.Length() as usize) {
                let normal = ffi::Poly_Triangulation_Normal(triangulation, i as i32);
                normals.push(dvec3(normal.X(), normal.Y(), normal.Z()) * flip);
            }

            let first_triangle = indices.len() / 3;
            for i in 1..=triangulation.NbTriangles() {
                let triangle = triangulation.Triangle(i);

                if face.orientation() == FaceOrientation::Forward {
                    indices.push(index_offset + triangle.Value(1) as usize - 1);
                    indices.push(index_offset + triangle.Value(2) as usize - 1);
                    indices.push(index_offset + triangle.Value(3) as usize - 1);
                } else {
                    indices.push(index_offset + triangle.Value(3) as usize - 1);
                    indices.push(index_offset + triangle.Value(2) as usize - 1);
                    indices.push(index_offset + triangle.Value(1) as usize - 1);
                }
            }
            faces.push(FaceRun {
                face: face_index,
                start: first_triangle,
                count: indices.len() / 3 - first_triangle,
            });
        }

        Mesh { vertices, uvs, face_uvs, normals, indices, faces }
    }
}
