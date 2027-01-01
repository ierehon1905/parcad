//! Measuring each named body of a part that returns several.
//!
//! The worker meshes bodies one at a time and concatenates them, recording
//! each body's run of triangles in [`BodySpan`]. This is the other half: cut
//! that run back out of the reply and measure it with the same code that
//! measures a whole part — welded first, mass properties, mesh statistics,
//! bed contact — so a body's numbers and the part's numbers are the same kind
//! of number. Host-side, no kernel: both the application and the eval corpus
//! call it on a [`Success`] the worker already returned.

use crate::protocol::{BodySpan, Success};
use parcad_core::{
    measure::{self, Aabb, MassProperties},
    mesh::{BedContact, MeshStats, Tessellation},
};

/// One named body, measured off its own slice of the part's mesh.
pub struct MeasuredBody {
    pub name: String,
    pub kind: crate::protocol::BodyKind,
    /// See `BodySpan::reference`.
    pub reference: bool,
    /// The kernel's own counts for this body alone.
    pub faces: usize,
    pub edges: usize,
    /// Tight bounds from the body's vertices.
    pub bounds: Aabb,
    /// The B-rep's own figures, or the mesh's where `mass_from_mesh` says so.
    pub mass: MassProperties,
    pub mass_from_mesh: bool,
    /// The centre of the body's area: where a surface, which encloses
    /// nothing, is.
    pub area_centroid: parcad_core::graph::V3,
    /// `stats.bodies` here is the number of free-standing pieces *inside this
    /// named body* — one when it is intact, which is the only defect the
    /// part-level count cannot separate from an intended second body.
    pub stats: MeshStats,
    pub stands_on: Option<BedContact>,
}

/// One named body's welded mesh measurements, independent of exact B-rep mass.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BodyMeshStats {
    /// Position of this body in [`Success::bodies`].
    pub index: usize,
    pub name: String,
    pub kind: crate::protocol::BodyKind,
    pub reference: bool,
    pub faces: usize,
    pub edges: usize,
    pub bounds: Aabb,
    pub mesh_mass: MassProperties,
    pub mesh_area_centroid: parcad_core::graph::V3,
    pub stats: MeshStats,
    pub stands_on: Option<BedContact>,
}

impl BodyMeshStats {
    /// Overlay the B-rep's exact figures from `span` onto these cached mesh
    /// measurements without re-welding the triangles.
    pub fn with_exact(&self, span: &BodySpan) -> MeasuredBody {
        let (mass, mass_from_mesh) =
            crate::protocol::mass_or(span.mass.as_ref(), self.mesh_mass.clone());
        let area_centroid = match &span.mass {
            Some(_) if !span.kind.is_solid() => mass.centroid,
            _ => self.mesh_area_centroid,
        };
        MeasuredBody {
            name: self.name.clone(),
            kind: self.kind,
            reference: self.reference,
            faces: self.faces,
            edges: self.edges,
            bounds: self.bounds,
            mass,
            mass_from_mesh,
            area_centroid,
            stats: self.stats.clone(),
            stands_on: self.stands_on.clone(),
        }
    }
}

/// Every named body's welded mesh measurements, in the script's order.
/// Empty for a one-solid part.
pub fn measure_body_stats(s: &Success) -> Vec<BodyMeshStats> {
    if s.bodies.is_empty() {
        return Vec::new();
    }
    let whole = unwelded(s);
    let each: Vec<(usize, &BodySpan)> = s.bodies.iter().enumerate().collect();
    parcad_core::par::map_with(&each, || (), |_, (index, span)| measure_body_mesh(&whole, *index, span)).into_iter().flatten().collect()
}

/// Every named body of a reply, in the script's order. Empty for a one-solid
/// part.
pub fn measure_bodies(s: &Success) -> Vec<MeasuredBody> {
    measure_body_stats(s)
        .into_iter()
        .map(|stats| stats.with_exact(&s.bodies[stats.index]))
        .collect()
}

/// Every named body's own mesh, welded, in the script's order. Empty for a
/// one-solid part.
pub fn body_meshes(s: &Success) -> Vec<(String, Tessellation)> {
    if s.bodies.is_empty() {
        return Vec::new();
    }
    let whole = unwelded(s);
    // A file holds the part: a reference body has no object in it.
    s.bodies
        .iter()
        .filter(|span| !span.reference)
        .map(|span| (span.name.clone(), body_mesh(&whole, span)))
        .collect()
}

fn body_mesh(whole: &Tessellation, span: &BodySpan) -> Tessellation {
    let end = (span.triangle_start + span.triangle_count).min(whole.triangles.len());
    whole.restricted_to(span.triangle_start..end).welded()
}

fn measure_body_mesh(whole: &Tessellation, index: usize, span: &BodySpan) -> Option<BodyMeshStats> {
    let tess = body_mesh(whole, span);
    let bounds = Aabb::from_points(&tess.vertices)?;
    let mesh_mass = measure::mass_properties(&tess.vertices, &tess.triangles);
    let mesh_area_centroid = if span.kind.is_solid() {
        parcad_core::graph::V3::new(0.0, 0.0, 0.0)
    } else {
        measure::area_centroid(&tess.vertices, &tess.triangles)
    };
    Some(BodyMeshStats {
        index,
        name: span.name.clone(),
        kind: span.kind,
        reference: span.reference,
        faces: span.faces,
        edges: span.edges,
        bounds,
        mesh_mass,
        mesh_area_centroid,
        stats: tess.stats(),
        stands_on: tess.bed_contact(),
    })
}

/// The reply's mesh exactly as the worker laid it out, one triangle per
/// three indices, so a body's recorded span still points where it did.
fn unwelded(s: &Success) -> Tessellation {
    Tessellation {
        vertices: s
            .positions
            .chunks_exact(3)
            .map(|c| [c[0], c[1], c[2]])
            .collect(),
        triangles: s
            .indices
            .chunks_exact(3)
            .map(|c| [c[0] as usize, c[1] as usize, c[2] as usize])
            .collect(),
        resolution_mm: s.deflection_mm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Timings, Topology};

    /// A unit cube as twelve triangles, its corners at `origin` plus 0 or 1.
    fn cube(origin: [f32; 3]) -> (Vec<f32>, Vec<u32>) {
        let mut positions = Vec::new();
        for i in 0..8u32 {
            positions.extend([
                origin[0] + (i & 1) as f32,
                origin[1] + ((i >> 1) & 1) as f32,
                origin[2] + ((i >> 2) & 1) as f32,
            ]);
        }
        // Outward-wound faces of the unit cube, by corner index.
        let indices = vec![
            0, 2, 1, 1, 2, 3, // z = 0
            4, 5, 6, 5, 7, 6, // z = 1
            0, 1, 4, 1, 5, 4, // y = 0
            2, 6, 3, 3, 6, 7, // y = 1
            0, 4, 2, 2, 4, 6, // x = 0
            1, 3, 5, 3, 7, 5, // x = 1
        ];
        (positions, indices)
    }

    #[test]
    fn each_body_is_measured_off_its_own_run_of_triangles() {
        let (mut positions, mut indices) = cube([0.0, 0.0, 0.0]);
        let (far_positions, far_indices) = cube([5.0, 0.0, 2.0]);
        positions.extend(far_positions);
        indices.extend(far_indices.iter().map(|i| i + 8));

        let s = Success {
            positions,
            normals: Vec::new(),
            indices,
            face_runs: Vec::new(),
            faces: Vec::new(),
            deflection_mm: 0.01,
            deviation_mm: None,
            loft_wall_mm: None,
            facet_sag_mm: None,
            thickened_mm: None,
            offset_mm: None,
            patch_gap_mm: None,
            curvature_jump_per_mm: None,
            kind: Default::default(),
            surfaces: Vec::new(),
            edges: Vec::new(),
            topology: Topology { faces: 12, edges: 24 },
            bodies: vec![
                BodySpan { name: "near".into(), kind: Default::default(), reference: false, faces: 6, edges: 12, triangle_start: 0, triangle_count: 12, mass: None },
                BodySpan { name: "far".into(), kind: Default::default(), reference: true, faces: 6, edges: 12, triangle_start: 12, triangle_count: 12, mass: None },
            ],
            between: Vec::new(),
            pairs_left: 0,
            drawing: false,
            tag_extents: Vec::new(),
            unlocated_tags: Vec::new(),
            collisions: Vec::new(),
            overhang: Vec::new(),
            treatment_edges: Vec::new(),
            uneven_finish: Vec::new(),
            openings: Vec::new(),
            loosest: Vec::new(),
            unmirrored: Vec::new(),
            joints: Vec::new(),
            dropped_in: Vec::new(),
            anchors: Vec::new(),
            anchors_unmeasured: 0,
            edge_finish: Default::default(),
            mass: None,
            timings: Timings::default(),
            step_path: None,
            stl_path: None,
        };

        let measured = measure_bodies(&s);
        assert_eq!(measured.len(), 2);
        let far = &measured[1];
        assert_eq!(far.name, "far");
        assert!((far.mass.volume_mm3 - 1.0).abs() < 1e-6, "{}", far.mass.volume_mm3);
        // Its own bounds and its own bed, not the part's: the far cube stands
        // at z = 2 on one square millimetre, the whole of its footprint.
        assert_eq!((far.bounds.min.x, far.bounds.min.z), (5.0, 2.0));
        let bed = far.stands_on.as_ref().unwrap();
        assert!((bed.z_mm - 2.0).abs() < 1e-6 && (bed.footprint_fraction - 1.0).abs() < 1e-6);
        assert!(far.stats.watertight);
        assert_eq!(far.stats.bodies, 1);
        assert!(far.reference && !measured[0].reference);

        // The far cube is a reference: measured above, drawn, but in no file
        // and in none of the part's own triangles.
        let meshes = body_meshes(&s);
        let shapes: Vec<_> = meshes.iter().map(|(name, m)| (name.as_str(), m.vertices.len(), m.triangles.len())).collect();
        assert_eq!(shapes, [("near", 8, 12)]);
        assert_eq!(s.part_indices().len(), 36);
        assert_eq!(s.reference_bodies(), ["far"]);
    }
}
