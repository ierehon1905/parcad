//! Exact B-rep curve, surface, and edge-to-face adjacency inspection via
//! `BRepAdaptor_Curve`, `BRepAdaptor_Surface`, `GCPnts_AbscissaPoint`, and
//! `TopExp::MapShapesAndAncestors`. Added for parcad; see PARCAD-CHANGES.md.

use crate::primitives::{Edge, Face, Shape};
use cxx::UniquePtr;
use glam::DVec3;

/// Exact OCCT curve type from `BRepAdaptor_Curve::GetType()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CurveType {
    Line,
    Circle,
    Ellipse,
    BSpline,
    Bezier,
    Other,
}

/// Exact circle geometry from `BRepAdaptor_Curve::Circle()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircleData {
    pub center: DVec3,
    pub axis: DVec3,
    pub radius: f64,
    pub closed: bool,
}

/// Exact curve geometry of a [`TopoDS_Edge`](Edge) via `BRepAdaptor_Curve`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveInfo {
    pub kind: CurveType,
    pub start: DVec3,
    pub end: DVec3,
    /// Point on the curve at arc-length `0.5 * length` (parameter midpoint fallback).
    pub midpoint: DVec3,
    /// Unit tangent along the curve's own parameter direction at `midpoint`.
    pub mid_tangent: DVec3,
    /// Unit tangent along the curve's own parameter direction at `start`.
    pub start_tangent: DVec3,
    /// Geometric centre: circle/ellipse centre or linear centre of mass for closed
    /// curves, and exact arc-length `midpoint` for open curves.
    pub centroid: DVec3,
    /// Exact arc length via `GCPnts_AbscissaPoint` (closed form for lines & circles).
    pub length: f64,
    pub closed: bool,
    /// True for `CurveType::Line` and for `BSpline`/`Bezier` curves whose poles are
    /// collinear with the chord and whose arc length equals the chord length.
    pub is_straight: bool,
    /// Exact line direction for `CurveType::Line` (or collinear straight B-spline/Bezier).
    pub line_direction: Option<DVec3>,
    /// Exact circle parameters when `kind == CurveType::Circle`.
    pub circle: Option<CircleData>,
}

/// Exact OCCT surface type from `BRepAdaptor_Surface::GetType()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceType {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    BSpline,
    Other,
}

/// Exact surface geometry of a [`TopoDS_Face`](Face) via `BRepAdaptor_Surface`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceInfo {
    pub kind: SurfaceType,
    /// Whether the face is reversed relative to its underlying surface.
    pub reversed: bool,
    /// Reference point: plane origin, cylinder/cone axis origin, sphere/torus center.
    pub origin: Option<DVec3>,
    /// Outward unit normal for `SurfaceType::Plane` (orientation & handedness applied).
    pub normal: Option<DVec3>,
    /// Symmetry axis unit direction for `Cylinder`, `Cone`, and `Torus`.
    pub axis: Option<DVec3>,
    /// Primary radius: cylinder radius, cone reference radius, sphere radius, torus major radius.
    pub radius: Option<f64>,
    /// Secondary radius: torus minor radius.
    pub minor_radius: Option<f64>,
    /// Cone half-angle in radians.
    pub semi_angle: Option<f64>,
}

/// One face bordering an edge in an [`EdgeFaceMap`], sampled at the edge's
/// arc-length midpoint (with fallback if degenerate).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeAdjacentFace {
    /// 0-based face index in `Shape::face_map()` order.
    pub face: usize,
    /// Outward unit normal of this face at `at`.
    pub normal: DVec3,
    /// Point on both the edge and this face where `normal` and `along` were sampled.
    pub at: DVec3,
    /// Unit edge tangent in this face's wire direction at `at` (`normal × along` points into face).
    pub along: DVec3,
}

/// Exact topological edge -> adjacent-face map built once via
/// `TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, map)`.
/// Lookups use OCCT `TShape` identity (`TopoDS_Shape::IsSame`).
pub struct EdgeFaceMap {
    inner: UniquePtr<ffi::ParcadEdgeFaceMap>,
}

impl EdgeFaceMap {
    pub fn edge_count(&self) -> usize {
        self.inner.edge_count()
    }

    pub fn face_count(&self) -> usize {
        self.inner.face_count()
    }

    /// 0-based edge index via OCCT `IsSame`, or `None` if not in this shape.
    pub fn edge_index(&self, edge: &Edge) -> Option<usize> {
        let idx = self.inner.edge_index(&edge.inner);
        (idx > 0).then(|| idx as usize - 1)
    }

    /// 0-based face index via OCCT `IsSame`, or `None` if not in this shape.
    pub fn face_index(&self, face: &Face) -> Option<usize> {
        let idx = self.inner.face_index(&face.inner);
        (idx > 0).then(|| idx as usize - 1)
    }

    pub fn edge(&self, index: usize) -> Edge {
        Edge {
            inner: self.inner.edge_at(index),
        }
    }

    pub fn face(&self, index: usize) -> Face {
        Face {
            inner: self.inner.face_at(index),
        }
    }

    /// Distinct 0-based face indices adjacent to edge `edge_index`.
    pub fn face_indices_at(&self, edge_index: usize) -> Vec<usize> {
        self.inner.face_indices_at(edge_index)
    }

    /// Distinct 0-based face indices adjacent to `edge` (via `IsSame`).
    pub fn face_indices(&self, edge: &Edge) -> Vec<usize> {
        self.edge_index(edge)
            .map(|idx| self.face_indices_at(idx))
            .unwrap_or_default()
    }

    /// Whether `edge` is bordered by exactly one face and is not a seam of it.
    pub fn is_free(&self, edge: &Edge) -> bool {
        self.edge_index(edge).is_some_and(|idx| self.inner.is_free_at(idx))
    }

    /// Adjacent faces of edge `edge_index`, with outward normals and wire
    /// tangents sampled at the edge's arc-length midpoint.
    pub fn adjacent_faces_at(&self, edge_index: usize) -> Vec<EdgeAdjacentFace> {
        let raw = self.inner.adjacent_faces_at(edge_index);
        raw.chunks_exact(10)
            .map(|c| EdgeAdjacentFace {
                face: c[0] as usize,
                normal: DVec3::new(c[1], c[2], c[3]),
                at: DVec3::new(c[4], c[5], c[6]),
                along: DVec3::new(c[7], c[8], c[9]),
            })
            .collect()
    }

    /// Adjacent faces of `edge` (via `IsSame`), with outward normals and wire
    /// tangents sampled at the edge's arc-length midpoint.
    pub fn adjacent_faces(&self, edge: &Edge) -> Vec<EdgeAdjacentFace> {
        self.edge_index(edge)
            .map(|idx| self.adjacent_faces_at(idx))
            .unwrap_or_default()
    }
}

impl Edge {
    /// Exact curve geometry via `BRepAdaptor_Curve`, or `None` for degenerated
    /// or geometry-less edges.
    pub fn curve_info(&self) -> Option<CurveInfo> {
        let raw = ffi::parcad_edge_curve_info(&self.inner);
        if !raw.is_valid() {
            return None;
        }
        let kind = match raw.curve_kind() {
            0 => CurveType::Line,
            1 => CurveType::Circle,
            2 => CurveType::Ellipse,
            3 => CurveType::BSpline,
            4 => CurveType::Bezier,
            _ => CurveType::Other,
        };
        let is_straight = raw.straight();
        let line_direction = is_straight.then(|| DVec3::from_array(raw.curve_axis()));
        let circle = (kind == CurveType::Circle).then(|| CircleData {
            center: DVec3::from_array(raw.curve_center()),
            axis: DVec3::from_array(raw.curve_axis()),
            radius: raw.curve_radius(),
            closed: raw.is_closed(),
        });
        Some(CurveInfo {
            kind,
            start: DVec3::from_array(raw.start_pnt()),
            end: DVec3::from_array(raw.end_pnt()),
            midpoint: DVec3::from_array(raw.mid_pnt()),
            mid_tangent: DVec3::from_array(raw.mid_tan()),
            start_tangent: DVec3::from_array(raw.start_tan()),
            centroid: DVec3::from_array(raw.center_pnt()),
            length: raw.arc_length(),
            closed: raw.is_closed(),
            is_straight,
            line_direction,
            circle,
        })
    }
}

impl Face {
    /// Exact surface geometry via `BRepAdaptor_Surface`, or `None` for a null
    /// or geometry-less face.
    pub fn surface_info(&self) -> Option<SurfaceInfo> {
        let raw = ffi::parcad_face_surface_info(&self.inner);
        if !raw.is_valid() {
            return None;
        }
        let kind = match raw.surface_kind() {
            0 => SurfaceType::Plane,
            1 => SurfaceType::Cylinder,
            2 => SurfaceType::Cone,
            3 => SurfaceType::Sphere,
            4 => SurfaceType::Torus,
            5 => SurfaceType::BSpline,
            _ => SurfaceType::Other,
        };
        Some(SurfaceInfo {
            kind,
            reversed: raw.is_reversed(),
            origin: raw.origin_present().then(|| DVec3::from_array(raw.surface_origin())),
            normal: raw.normal_present().then(|| DVec3::from_array(raw.surface_normal())),
            axis: raw.axis_present().then(|| DVec3::from_array(raw.surface_axis())),
            radius: raw.radius_present().then(|| raw.surface_radius()),
            minor_radius: raw.minor_radius_present().then(|| raw.surface_minor_radius()),
            semi_angle: raw.semi_angle_present().then(|| raw.surface_semi_angle()),
        })
    }
}

impl Shape {
    /// Exact edge -> adjacent-face map built once via
    /// `TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, map)`.
    pub fn edge_face_map(&self) -> EdgeFaceMap {
        EdgeFaceMap {
            inner: ffi::parcad_edge_face_map(&self.inner),
        }
    }
}

#[cxx::bridge]
pub(crate) mod ffi {
    unsafe extern "C++" {
        include!("include/inspect.hxx");

        type TopoDS_Shape = opencascade_sys::ffi::TopoDS_Shape;
        type TopoDS_Edge = opencascade_sys::ffi::TopoDS_Edge;
        type TopoDS_Face = opencascade_sys::ffi::TopoDS_Face;
        type ParcadCurveInfo;
        type ParcadSurfaceInfo;
        type ParcadEdgeFaceMap;

        fn parcad_edge_curve_info(edge: &TopoDS_Edge) -> UniquePtr<ParcadCurveInfo>;
        fn is_valid(self: &ParcadCurveInfo) -> bool;
        fn curve_kind(self: &ParcadCurveInfo) -> u8;
        fn is_closed(self: &ParcadCurveInfo) -> bool;
        fn straight(self: &ParcadCurveInfo) -> bool;
        fn start_pnt(self: &ParcadCurveInfo) -> [f64; 3];
        fn end_pnt(self: &ParcadCurveInfo) -> [f64; 3];
        fn mid_pnt(self: &ParcadCurveInfo) -> [f64; 3];
        fn mid_tan(self: &ParcadCurveInfo) -> [f64; 3];
        fn start_tan(self: &ParcadCurveInfo) -> [f64; 3];
        fn center_pnt(self: &ParcadCurveInfo) -> [f64; 3];
        fn arc_length(self: &ParcadCurveInfo) -> f64;
        fn curve_axis(self: &ParcadCurveInfo) -> [f64; 3];
        fn curve_center(self: &ParcadCurveInfo) -> [f64; 3];
        fn curve_radius(self: &ParcadCurveInfo) -> f64;

        fn parcad_face_surface_info(face: &TopoDS_Face) -> UniquePtr<ParcadSurfaceInfo>;
        fn is_valid(self: &ParcadSurfaceInfo) -> bool;
        fn surface_kind(self: &ParcadSurfaceInfo) -> u8;
        fn is_reversed(self: &ParcadSurfaceInfo) -> bool;
        fn origin_present(self: &ParcadSurfaceInfo) -> bool;
        fn surface_origin(self: &ParcadSurfaceInfo) -> [f64; 3];
        fn normal_present(self: &ParcadSurfaceInfo) -> bool;
        fn surface_normal(self: &ParcadSurfaceInfo) -> [f64; 3];
        fn axis_present(self: &ParcadSurfaceInfo) -> bool;
        fn surface_axis(self: &ParcadSurfaceInfo) -> [f64; 3];
        fn radius_present(self: &ParcadSurfaceInfo) -> bool;
        fn surface_radius(self: &ParcadSurfaceInfo) -> f64;
        fn minor_radius_present(self: &ParcadSurfaceInfo) -> bool;
        fn surface_minor_radius(self: &ParcadSurfaceInfo) -> f64;
        fn semi_angle_present(self: &ParcadSurfaceInfo) -> bool;
        fn surface_semi_angle(self: &ParcadSurfaceInfo) -> f64;

        fn parcad_edge_face_map(shape: &TopoDS_Shape) -> UniquePtr<ParcadEdgeFaceMap>;
        fn edge_count(self: &ParcadEdgeFaceMap) -> usize;
        fn face_count(self: &ParcadEdgeFaceMap) -> usize;
        fn edge_index(self: &ParcadEdgeFaceMap, edge: &TopoDS_Edge) -> i32;
        fn face_index(self: &ParcadEdgeFaceMap, face: &TopoDS_Face) -> i32;
        fn edge_at(self: &ParcadEdgeFaceMap, index: usize) -> UniquePtr<TopoDS_Edge>;
        fn face_at(self: &ParcadEdgeFaceMap, index: usize) -> UniquePtr<TopoDS_Face>;
        fn face_indices_at(self: &ParcadEdgeFaceMap, edge_idx: usize) -> Vec<usize>;
        fn is_free_at(self: &ParcadEdgeFaceMap, edge_idx: usize) -> bool;
        fn adjacent_faces_at(self: &ParcadEdgeFaceMap, edge_idx: usize) -> Vec<f64>;
    }
}
