use crate::{
    adhoc::AdHocShape,
    history::ffi as history,
    mesh::{Mesh, MeshSettings, Mesher},
    primitives::{
        make_dir, make_point, make_vec, BooleanShape, Compound, Edge, EdgeIterator, Face,
        FaceIterator, ShapeType, Solid, Vertex, Wire,
    },
    Error,
};
use cxx::UniquePtr;
use glam::{dvec3, DVec2, DVec3};
use opencascade_sys::ffi;
use std::path::Path;

pub struct Shape {
    pub(crate) inner: UniquePtr<ffi::TopoDS_Shape>,
}

/// What [`Shape::self_interference`] found.
#[derive(Debug, Clone)]
pub struct SelfInterference {
    /// How many pairs of sub-shapes meet.
    pub pairs: usize,
    /// The checker stopped with an error, so the pairs may be incomplete.
    pub aborted: bool,
    /// The first few pairs, each with a point where they meet.
    pub meetings: Vec<SelfMeeting>,
}

#[derive(Debug, Clone)]
pub struct SelfMeeting {
    /// `"face"`, `"edge"` or `"vertex"`, for each of the two.
    pub kinds: (String, String),
    pub at: Option<DVec3>,
}

impl SelfInterference {
    fn parse(report: &str) -> Option<Self> {
        let mut lines = report.lines();
        let mut head = lines.next()?.split_whitespace();
        let pairs = head.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let aborted = head.next() == Some("1");
        let meetings = lines
            .map(|line| {
                let mut words = line.split_whitespace();
                let a = words.next().unwrap_or("shape").to_string();
                let b = words.next().unwrap_or("shape").to_string();
                let at: Vec<f64> = words.filter_map(|w| w.parse().ok()).collect();
                SelfMeeting { kinds: (a, b), at: (at.len() == 3).then(|| DVec3::new(at[0], at[1], at[2])) }
            })
            .collect();
        Some(Self { pairs, aborted, meetings })
    }
}

fn clamp_count(n: usize) -> i32 {
    n.min(i32::MAX as usize) as i32
}

/// Cheap: `TopoDS_Shape` is a handle onto a reference-counted `TShape`, so this
/// shares the underlying geometry rather than copying it. Needed because several
/// operations here take `self` by value while the caller still wants the
/// original — hollowing a solid, for instance, needs both the solid and a
/// shrunken copy of it.
impl Clone for Shape {
    fn clone(&self) -> Self {
        Self {
            inner: ffi::TopoDS_Shape_to_owned(&self.inner),
        }
    }
}

impl AsRef<Shape> for Shape {
    fn as_ref(&self) -> &Shape {
        self
    }
}

impl From<Vertex> for Shape {
    fn from(vertex: Vertex) -> Self {
        let shape = ffi::cast_vertex_to_shape(&vertex.inner);
        let inner = ffi::TopoDS_Shape_to_owned(shape);

        Shape { inner }
    }
}

impl From<Edge> for Shape {
    fn from(edge: Edge) -> Self {
        let shape = ffi::cast_edge_to_shape(&edge.inner);
        let inner = ffi::TopoDS_Shape_to_owned(shape);

        Shape { inner }
    }
}

impl From<Wire> for Shape {
    fn from(wire: Wire) -> Self {
        let shape = ffi::cast_wire_to_shape(&wire.inner);
        let inner = ffi::TopoDS_Shape_to_owned(shape);

        Shape { inner }
    }
}

impl From<Face> for Shape {
    fn from(face: Face) -> Self {
        let shape = ffi::cast_face_to_shape(&face.inner);
        let inner = ffi::TopoDS_Shape_to_owned(shape);

        Shape { inner }
    }
}

impl From<Solid> for Shape {
    fn from(solid: Solid) -> Self {
        let shape = ffi::cast_solid_to_shape(&solid.inner);
        let inner = ffi::TopoDS_Shape_to_owned(shape);

        Shape { inner }
    }
}

impl From<Compound> for Shape {
    fn from(compound: Compound) -> Self {
        let shape = ffi::cast_compound_to_shape(&compound.inner);
        let inner = ffi::TopoDS_Shape_to_owned(shape);

        Shape { inner }
    }
}

impl From<BooleanShape> for Shape {
    fn from(boolean_shape: BooleanShape) -> Self {
        boolean_shape.shape
    }
}

impl From<AdHocShape> for Shape {
    fn from(adhoc_shape: AdHocShape) -> Self {
        adhoc_shape.0
    }
}

impl Shape {
    // PARCAD: sweep a profile face along a spine wire (BRepOffsetAPI_MakePipe).
    // The spine must be G1-continuous — straight runs joined by tangent arcs —
    // which the caller is responsible for; a sharp corner makes the sweep's
    // frame ambiguous and OCCT resolves it however it likes.
    pub fn sweep_profile_along(profile: &Face, spine: &Wire) -> Self {
        let profile_shape = ffi::cast_face_to_shape(&profile.inner);
        let mut make_pipe = ffi::BRepOffsetAPI_MakePipe_ctor(&spine.inner, profile_shape);
        let shape = make_pipe.pin_mut().Shape();

        Self {
            inner: ffi::TopoDS_Shape_to_owned(shape),
        }
    }

    pub fn shape_type(&self) -> ShapeType {
        self.inner.ShapeType().into()
    }

    /// Run OpenCASCADE's shape-healing pass over this shape.
    ///
    /// Added for parcad; see PARCAD-CHANGES.md. `precision` and `max_tolerance`
    /// bound how far the repair may move geometry — the caller is expected to
    /// measure the result rather than trust it, because healing is free to
    /// change the part.
    pub fn healed(&self, precision: f64, max_tolerance: f64) -> Self {
        let fixed = ffi::ShapeFix_repair(&self.inner, precision, max_tolerance);
        Self {
            inner: ffi::TopoDS_Shape_to_owned(&fixed),
        }
    }

    /// Ask OpenCASCADE whether this shape is valid, and if not, what is wrong.
    ///
    /// Added for parcad; see PARCAD-CHANGES.md. `Ok(())` means valid. This is a
    /// different question from the `IsDone()` an operation reports about itself:
    /// a fillet has been observed returning `IsDone() == true` alongside a solid
    /// whose surface will not close.
    ///
    /// `exact` enables per-point checking, which is slow and off by default in
    /// OpenCASCADE — a face carrying an unusable surface can pass without it.
    pub fn check_validity(&self, exact: bool) -> Result<(), String> {
        let report = ffi::BRepCheck_report(&self.inner, exact);
        if report.is_empty() {
            Ok(())
        } else {
            Err(report)
        }
    }

    /// Where this shape runs into itself: every pair of its faces, edges and
    /// vertices that meet other than through a sub-shape they share, as
    /// `BOPAlgo_CheckerSI` finds them. `None` when nothing does.
    ///
    /// Added for parcad; see PARCAD-CHANGES.md. `check_validity` judges each
    /// face against its own boundary and passes a solid whose faces cross.
    /// `fuzzy` widens every tolerance by that much; `located` bounds how many
    /// pairs are given a point, which is the costly part of the report.
    pub fn self_interference(&self, fuzzy: f64, located: usize) -> Option<SelfInterference> {
        SelfInterference::parse(&ffi::Shape_self_interference_report(&self.inner, fuzzy, clamp_count(located)))
    }

    /// [`Self::self_interference`] asked of what changed since `before`:
    /// this shape's faces that are not faces of `before`, against every face
    /// near them. Faces an operation left alone met nothing before it, and
    /// intersecting them again is most of what the whole check costs.
    pub fn self_interference_since(&self, before: &Shape, fuzzy: f64, located: usize) -> Option<SelfInterference> {
        SelfInterference::parse(&ffi::Shape_self_interference_since(&self.inner, &before.inner, fuzzy, clamp_count(located)))
    }

    /// Full topology dump: faces, wires, edges, vertices with geometry types
    /// and tolerances. Added for parcad as a diagnostic; see PARCAD-CHANGES.md.
    pub fn topology_report(&self) -> String {
        ffi::Shape_topology_report(&self.inner)
    }

    /// Write the native BREP format, which preserves exact topology.
    /// Added for parcad as a diagnostic; see PARCAD-CHANGES.md.
    pub fn write_brep(&self, path: &str) -> bool {
        ffi::BRepTools_write_brep(&self.inner, path.to_string())
    }

    /// Measured geometry of this shape as JSON: per-solid exact mass
    /// properties and every face's surface data, down to B-spline pole grids.
    /// Added for parcad, which uses it to read a foreign STEP export back
    /// into numbers a part can be authored from; the schema is what
    /// parcad's `protocol.rs` deserialises. See PARCAD-CHANGES.md.
    pub fn geometry_json(&self) -> String {
        ffi::Shape_geometry_json(&self.inner)
    }

    /// What each face *is*, as JSON: kind, exact area, centroid, placement
    /// direction and radius, and the faces it shares an edge with. Every face
    /// of the shape, in the order [`Self::faces`] and `Mesh::faces` number
    /// them.
    ///
    /// The compact companion to [`Self::geometry_json`], for a caller that
    /// wants to describe a part rather than recreate one. It writes no boundary
    /// wires and does not descend into a B-spline's poles, which is where
    /// almost all of the full report's cost is. Added for parcad; see
    /// PARCAD-CHANGES.md.
    pub fn faces_json(&self) -> String {
        ffi::Shape_faces_json(&self.inner)
    }

    /// Whether any face lies on an offset, an extrusion or revolution of a
    /// curve, or another surface `BRepGProp` cannot be trusted to integrate.
    /// Added for parcad; see PARCAD-CHANGES.md.
    pub fn has_derived_surfaces(&self) -> bool {
        ffi::Shape_has_derived_surfaces(&self.inner)
    }

    /// Whether every face lies on a plane, cylinder, cone, sphere or torus,
    /// where a distance is a closed form and not a search. Added for parcad;
    /// see PARCAD-CHANGES.md.
    pub fn is_analytic(&self) -> bool {
        ffi::Shape_is_analytic(&self.inner)
    }

    pub fn fillet_edge(&mut self, radius: f64, edge: &Edge) {
        let mut make_fillet = ffi::BRepFilletAPI_MakeFillet_ctor(&self.inner);
        make_fillet.pin_mut().add_edge(radius, &edge.inner);

        let filleted_shape = make_fillet.pin_mut().Shape();

        self.inner = ffi::TopoDS_Shape_to_owned(filleted_shape);
    }

    pub fn chamfer_edge(&mut self, distance: f64, edge: &Edge) {
        let mut make_chamfer = ffi::BRepFilletAPI_MakeChamfer_ctor(&self.inner);
        make_chamfer.pin_mut().add_edge(distance, &edge.inner);

        let chamfered_shape = make_chamfer.pin_mut().Shape();

        self.inner = ffi::TopoDS_Shape_to_owned(chamfered_shape);
    }

    pub fn fillet_edges<T: AsRef<Edge>>(
        &mut self,
        radius: f64,
        edges: impl IntoIterator<Item = T>,
    ) {
        let mut make_fillet = ffi::BRepFilletAPI_MakeFillet_ctor(&self.inner);

        for edge in edges.into_iter() {
            make_fillet.pin_mut().add_edge(radius, &edge.as_ref().inner);
        }

        let filleted_shape = make_fillet.pin_mut().Shape();

        self.inner = ffi::TopoDS_Shape_to_owned(filleted_shape);
    }

    /// Fillet selected edges without touching `self`, and say why when the
    /// kernel cannot.
    ///
    /// The infallible forms above abort the process on an unbuildable radius:
    /// `Build` raises `Standard_Failure`, nothing on the plain bridge path
    /// catches it, and the uncaught exception calls `std::terminate`. This
    /// form catches it at the C++ boundary and returns the kernel's own
    /// words. Non-mutating so a caller can probe several radii against one
    /// input. Added for parcad; see PARCAD-CHANGES.md.
    pub fn filleted_edges<T: AsRef<Edge>>(
        &self,
        radius: f64,
        edges: impl IntoIterator<Item = T>,
    ) -> Result<Self, String> {
        self.treated_edges(radius, edges, false)
    }

    /// Chamfer selected edges without touching `self`; the fallible sibling of
    /// [`Self::filleted_edges`].
    pub fn chamfered_edges<T: AsRef<Edge>>(
        &self,
        distance: f64,
        edges: impl IntoIterator<Item = T>,
    ) -> Result<Self, String> {
        self.treated_edges(distance, edges, true)
    }

    fn treated_edges<T: AsRef<Edge>>(
        &self,
        distance: f64,
        edges: impl IntoIterator<Item = T>,
        chamfer: bool,
    ) -> Result<Self, String> {
        let mut treatment = if chamfer {
            history::parcad_chamfer_with_history(&self.inner)
        } else {
            history::parcad_fillet_with_history(&self.inner, 0.0)
        };
        for edge in edges {
            treatment.pin_mut().add(distance, &edge.as_ref().inner);
        }
        if !treatment.pin_mut().build() {
            return Err(treatment_failure(&treatment));
        }
        Ok(Self {
            inner: ffi::TopoDS_Shape_to_owned(treatment.pin_mut().result()),
        })
    }

    /// Fillet selected edges and retain the result shapes generated from them.
    ///
    /// The generated shapes are exact OCCT history, suitable for transient
    /// feature inspection. They are not stable entity IDs and must not escape
    /// the current evaluation.
    pub fn fillet_edges_with_history<T: AsRef<Edge>>(
        &mut self,
        radius: f64,
        edges: impl IntoIterator<Item = T>,
        continuity: BlendContinuity,
    ) -> Result<Treatment, String> {
        self.treat_edges_with_history(radius, edges, TreatmentKind::Fillet(continuity))
    }

    pub fn chamfer_edges<T: AsRef<Edge>>(
        &mut self,
        distance: f64,
        edges: impl IntoIterator<Item = T>,
    ) {
        let mut make_chamfer = ffi::BRepFilletAPI_MakeChamfer_ctor(&self.inner);

        for edge in edges.into_iter() {
            make_chamfer
                .pin_mut()
                .add_edge(distance, &edge.as_ref().inner);
        }

        let chamfered_shape = make_chamfer.pin_mut().Shape();

        self.inner = ffi::TopoDS_Shape_to_owned(chamfered_shape);
    }

    /// Chamfer selected edges and retain the result shapes generated from them.
    pub fn chamfer_edges_with_history<T: AsRef<Edge>>(
        &mut self,
        distance: f64,
        edges: impl IntoIterator<Item = T>,
    ) -> Result<Treatment, String> {
        self.treat_edges_with_history(distance, edges, TreatmentKind::Chamfer)
    }

    /// Chamfer selected edges with unequal legs and retain the result shapes
    /// generated from them: `distance` lies on the face paired with each
    /// edge, one of its two, and `second` says how far the bevel reaches on
    /// the other. Added for parcad; see PARCAD-CHANGES.md.
    pub fn chamfer_edges_unequal_with_history(
        &mut self,
        distance: f64,
        second: SecondLeg,
        edges: &[(Edge, Face)],
    ) -> Result<Treatment, String> {
        let mut treatment = history::parcad_chamfer_with_history(&self.inner);
        let (amount, by_angle) = match second {
            SecondLeg::Distance(other) => (other, false),
            SecondLeg::AngleDeg(angle) => (angle.to_radians(), true),
        };
        for (edge, face) in edges {
            treatment.pin_mut().add_unequal(distance, amount, by_angle, &edge.inner, &face.inner);
        }
        self.finish_treatment(treatment, edges.iter().map(|(edge, _)| edge.clone()).collect())
    }

    fn treat_edges_with_history<T: AsRef<Edge>>(
        &mut self,
        distance: f64,
        edges: impl IntoIterator<Item = T>,
        kind: TreatmentKind,
    ) -> Result<Treatment, String> {
        let edges: Vec<Edge> = edges
            .into_iter()
            .map(|edge| edge.as_ref().clone())
            .collect();
        let mut treatment = match kind {
            TreatmentKind::Chamfer => history::parcad_chamfer_with_history(&self.inner),
            TreatmentKind::Fillet(continuity) => history::parcad_fillet_with_history(
                &self.inner,
                match continuity {
                    BlendContinuity::Tangent => 0.0,
                    BlendContinuity::Curvature { reach } => reach,
                },
            ),
        };
        for edge in &edges {
            treatment.pin_mut().add(distance, &edge.inner);
        }
        self.finish_treatment(treatment, edges)
    }

    fn finish_treatment(
        &mut self,
        mut treatment: UniquePtr<history::ParcadEdgeTreatment>,
        edges: Vec<Edge>,
    ) -> Result<Treatment, String> {
        if !treatment.pin_mut().build() {
            return Err(treatment_failure(&treatment));
        }

        let mut generated = Vec::new();
        for edge in edges {
            let shapes = treatment.pin_mut().generated(&edge.inner);
            let made: Vec<Self> = shapes
                .iter()
                .map(|shape| Self {
                    inner: ffi::TopoDS_Shape_to_owned(shape),
                })
                .collect();
            generated.push((edge, made));
        }
        self.inner = ffi::TopoDS_Shape_to_owned(treatment.pin_mut().result());
        Ok(Treatment {
            generated,
            history: treatment,
        })
    }

    /// Performs fillet of `radius` on all edges of the shape
    pub fn fillet(&mut self, radius: f64) {
        self.fillet_edges(radius, self.edges());
    }

    /// Performs chamfer of `distance` on all edges of the shape
    pub fn chamfer(&mut self, distance: f64) {
        self.chamfer_edges(distance, self.edges());
    }

    pub fn subtract(&self, other: &Shape) -> BooleanShape {
        BooleanShape::cut(self, other)
    }

    pub fn read_step(path: impl AsRef<Path>) -> Result<Self, Error> {
        let mut reader = ffi::STEPControl_Reader_ctor();

        let status = ffi::read_step(
            reader.pin_mut(),
            path.as_ref().to_string_lossy().to_string(),
        );

        if status != ffi::IFSelect_ReturnStatus::IFSelect_RetDone {
            return Err(Error::StepReadFailed);
        }

        reader
            .pin_mut()
            .TransferRoots(&ffi::Message_ProgressRange_ctor());

        let inner = ffi::one_shape(&reader);

        Ok(Self { inner })
    }

    /// Write the whole shape as STEP, or nothing: the writer calls a transfer
    /// done that made nothing of some of the faces.
    pub fn write_step(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        let mut writer = ffi::STEPControl_Writer_ctor();

        let status = ffi::transfer_shape(writer.pin_mut(), &self.inner);

        if status != ffi::IFSelect_ReturnStatus::IFSelect_RetDone {
            return Err(Error::StepWriteFailed);
        }

        let left_out = crate::step::ffi::parcad_faces_left_out(&writer, &self.inner).map_err(|_| Error::StepWriteFailed)?;
        if let [x, y, z, ..] = left_out[..] {
            return Err(Error::StepLeftFacesOut { left: left_out.len() / 3, of: self.faces().count(), near: dvec3(x, y, z) });
        }

        let status = ffi::write_step(
            writer.pin_mut(),
            path.as_ref().to_string_lossy().to_string(),
        );

        if status != ffi::IFSelect_ReturnStatus::IFSelect_RetDone {
            return Err(Error::StepWriteFailed);
        }

        Ok(())
    }

    pub fn union(&self, other: &Shape) -> BooleanShape {
        BooleanShape::fuse(self, other)
    }

    /// Write the shape as STL, meshed to `deflection` where it is not already
    /// meshed at least that finely. A shape the caller has already meshed at
    /// this tolerance is written as it stands; a finer request re-meshes it.
    pub fn write_stl<P: AsRef<Path>>(&self, path: P, deflection: f64) -> Result<(), Error> {
        self.triangulate(&MeshSettings { deflection, ..Default::default() }).map_err(|_| Error::StlWriteFailed)?;
        let mut stl_writer = ffi::StlAPI_Writer_ctor();
        let success = ffi::write_stl(
            stl_writer.pin_mut(),
            &self.inner,
            path.as_ref().to_string_lossy().to_string(),
        );

        if success {
            Ok(())
        } else {
            Err(Error::StlWriteFailed)
        }
    }

    pub fn clean(&mut self) {
        *self = self.clone().into_unified(&[]).shape;
    }

    /// The least distance to `other`, and the two points it is measured
    /// between; `None` when the search fails. Zero when the shapes touch or
    /// cross. One wholly inside the other is zero only where the holder is
    /// a bare `TopoDS_Solid`: `BRepExtrema_DistShapeShape` looks inside
    /// nothing else, so a compound's is the gap between the two skins.
    /// Added for parcad; see PARCAD-CHANGES.md.
    pub fn least_distance_to(&self, other: &Shape) -> Option<(f64, DVec3, DVec3)> {
        let mut on_self = make_point(DVec3::ZERO);
        let mut on_other = make_point(DVec3::ZERO);
        let distance = ffi::BRepExtrema_least_distance(
            &self.inner,
            &other.inner,
            on_self.pin_mut(),
            on_other.pin_mut(),
        );
        (distance >= 0.0).then(|| {
            (
                distance,
                dvec3(on_self.X(), on_self.Y(), on_self.Z()),
                dvec3(on_other.X(), on_other.Y(), on_other.Z()),
            )
        })
    }

    /// `clean()` with its history kept: the unified shape, and what every
    /// face and edge of this one became. `made_from` is what the boolean that
    /// made this shape was given, or nothing: faces it handed on as they were
    /// are not looked at again. Added for parcad; see PARCAD-CHANGES.md.
    pub fn into_unified(self, made_from: &[Shape]) -> Unification {
        let mut history = history::parcad_unify_with_history(&self.inner);
        for input in made_from {
            history.pin_mut().settled(&input.inner);
        }
        history.pin_mut().build();
        let shape = Shape {
            inner: ffi::TopoDS_Shape_to_owned(history.result()),
        };
        Unification { shape, history }
    }

    /// Unwrap a compound that contains exactly one solid.
    ///
    /// Several OCCT builders — `BRepFilletAPI_MakeFillet` among them — hand back
    /// a `TopoDS_Compound` wrapping a single solid rather than the solid itself.
    /// That distinction is invisible until you feed the result to a boolean,
    /// which can then quietly produce nothing. Returns `None` when the shape is
    /// not a compound of exactly one solid, so callers can tell "unwrapped" from
    /// "left alone".
    pub fn single_solid(&self) -> Option<Self> {
        let mut explorer =
            ffi::TopExp_Explorer_ctor(&self.inner, ffi::TopAbs_ShapeEnum::TopAbs_SOLID);

        let mut found: Option<UniquePtr<ffi::TopoDS_Shape>> = None;
        while explorer.More() {
            if found.is_some() {
                // More than one: unwrapping would silently discard a body.
                return None;
            }
            let solid = ffi::TopoDS_cast_to_solid(explorer.Current());
            found = Some(ffi::TopoDS_Shape_to_owned(ffi::cast_solid_to_shape(solid)));
            explorer.pin_mut().Next();
        }

        found.map(|inner| Self { inner })
    }

    /// Every solid of the shape, each as a shape of its own. Added for parcad.
    pub fn solids(&self) -> Vec<Self> {
        let mut explorer =
            ffi::TopExp_Explorer_ctor(&self.inner, ffi::TopAbs_ShapeEnum::TopAbs_SOLID);
        let mut found = Vec::new();
        while explorer.More() {
            let solid = ffi::TopoDS_cast_to_solid(explorer.Current());
            found.push(Self { inner: ffi::TopoDS_Shape_to_owned(ffi::cast_solid_to_shape(solid)) });
            explorer.pin_mut().Next();
        }
        found
    }

    /// How many sealed internal voids the shape's solids enclose.
    ///
    /// A solid is bounded by one outer shell; every further shell bounds a
    /// cavity with no path to the outside. Counted per solid, so a compound of
    /// several bodies reports the voids inside them, not the bodies.
    pub fn internal_void_count(&self) -> usize {
        let mut voids = 0;
        let mut solids =
            ffi::TopExp_Explorer_ctor(&self.inner, ffi::TopAbs_ShapeEnum::TopAbs_SOLID);
        while solids.More() {
            let mut shells =
                ffi::TopExp_Explorer_ctor(solids.Current(), ffi::TopAbs_ShapeEnum::TopAbs_SHELL);
            let mut bounded_by = 0usize;
            while shells.More() {
                bounded_by += 1;
                shells.pin_mut().Next();
            }
            voids += bounded_by.saturating_sub(1);
            solids.pin_mut().Next();
        }
        voids
    }

    /// The tight bounds of every sealed internal void, one entry per cavity
    /// shell. A solid's outer shell encloses its cavities, so it is the shell
    /// with the largest box, and every other shell is a void. Added for parcad.
    pub fn internal_void_bounds(&self) -> Vec<(DVec3, DVec3)> {
        let mut voids = Vec::new();
        let mut solids =
            ffi::TopExp_Explorer_ctor(&self.inner, ffi::TopAbs_ShapeEnum::TopAbs_SOLID);
        while solids.More() {
            let mut shells =
                ffi::TopExp_Explorer_ctor(solids.Current(), ffi::TopAbs_ShapeEnum::TopAbs_SHELL);
            let mut bounds = Vec::new();
            let mut all = Vec::new();
            while shells.More() {
                all.push(Shape { inner: ffi::TopoDS_Shape_to_owned(shells.Current()) });
                shells.pin_mut().Next();
            }
            // A solid of one shell has no cavity, and its box is not needed:
            // bounding a pleated shade's 600 offset faces took seconds.
            if all.len() < 2 {
                solids.pin_mut().Next();
                continue;
            }
            for shell in all {
                if let Some(extent) = shell.bounds_optimal() {
                    bounds.push(extent);
                }
            }
            let size = |(lo, hi): &(DVec3, DVec3)| (*hi - *lo).length_squared();
            if let Some(outer) = (0..bounds.len()).max_by(|&a, &b| size(&bounds[a]).total_cmp(&size(&bounds[b]))) {
                bounds.swap_remove(outer);
                voids.extend(bounds);
            }
            solids.pin_mut().Next();
        }
        voids
    }

    /// A point on every shell of the shape: the first vertex each one has,
    /// `None` for a shell with no vertex. A shell is connected, so a shell
    /// clear of another shape's boundary is wholly inside or wholly outside
    /// it, and this one point says which. Added for parcad; see
    /// PARCAD-CHANGES.md.
    pub fn shell_points(&self) -> Vec<Option<DVec3>> {
        let mut points = Vec::new();
        let mut shells = ffi::TopExp_Explorer_ctor(&self.inner, ffi::TopAbs_ShapeEnum::TopAbs_SHELL);
        while shells.More() {
            let vertices = ffi::TopExp_Explorer_ctor(shells.Current(), ffi::TopAbs_ShapeEnum::TopAbs_VERTEX);
            points.push(vertices.More().then(|| {
                let point = ffi::BRep_Tool_Pnt(ffi::TopoDS_cast_to_vertex(vertices.Current()));
                dvec3(point.X(), point.Y(), point.Z())
            }));
            shells.pin_mut().Next();
        }
        points
    }

    /// Apply an arbitrary rigid transform, returning a new shape.
    ///
    /// The general escape hatch the rest of the transforms are built on. Unlike
    /// [`Self::set_global_translation`], which overwrites a shape's location
    /// and therefore cannot be nested, this bakes the transform into the
    /// geometry and composes.
    pub fn transformed(&self, transform: &ffi::gp_Trsf) -> Self {
        let mut builder = ffi::BRepBuilderAPI_Transform_ctor(&self.inner, transform, true);
        let inner = ffi::TopoDS_Shape_to_owned(builder.pin_mut().Shape());

        Self { inner }
    }

    /// Rotate by `radians` about the line through `origin` along `axis`,
    /// right-handed.
    pub fn rotated(&self, origin: DVec3, axis: DVec3, radians: f64) -> Self {
        let point = make_point(origin);
        let dir = make_dir(axis);
        let line = ffi::gp_Ax1_ctor(&point, &dir);

        let mut transform = ffi::new_transform();
        transform.pin_mut().SetRotation(&line, radians);

        self.transformed(&transform)
    }

    /// Scale about the origin by a different factor on each axis, or `None` when
    /// OCCT's general transform fails. Every surface comes back as its exact
    /// B-spline conversion — an ellipsoid is a rational B-spline, not an
    /// approximation of one. Added for parcad; see PARCAD-CHANGES.md.
    pub fn scaled_axes(&self, by: DVec3) -> Option<Self> {
        let scaled = ffi::Shape_scaled_axes(&self.inner, by.x, by.y, by.z);
        let shape = Self {
            inner: ffi::TopoDS_Shape_to_owned(&scaled),
        };
        (shape.faces().count() > 0).then_some(shape)
    }

    /// Scale about `origin` by one factor in every direction.
    ///
    /// Uniform only, because `gp_Trsf` is a similarity transform and cannot
    /// represent anything else. Non-uniform scaling would need `gp_GTrsf` and
    /// `BRepBuilderAPI_GTransform`, which `opencascade-sys` does not bind — and
    /// it is not merely a bigger matrix: stretching one axis turns a cylinder
    /// into an elliptical one and a fillet's arc into an ellipse, so the exact
    /// surfaces have to change type, not just move.
    pub fn scaled_uniform(&self, origin: DVec3, factor: f64) -> Self {
        let point = make_point(origin);

        let mut transform = ffi::new_transform();
        transform.pin_mut().SetScale(&point, factor);

        self.transformed(&transform)
    }

    /// Translate, composably.
    pub fn translated(&self, by: DVec3) -> Self {
        let mut transform = ffi::new_transform();
        let vec = make_vec(by);
        transform.pin_mut().set_translation_vec(&vec);

        self.transformed(&transform)
    }

    pub fn set_global_translation(&mut self, translation: DVec3) {
        let mut transform = ffi::new_transform();
        let translation_vec = make_vec(translation);
        transform.pin_mut().set_translation_vec(&translation_vec);

        let location = ffi::TopLoc_Location_from_transform(&transform);

        self.inner
            .pin_mut()
            .set_global_translation(&location, false);
    }

    pub fn mesh(&self) -> Mesh {
        let mesher = Mesher::new(self);
        mesher.mesh()
    }

    pub fn edges(&self) -> EdgeIterator {
        let explorer = ffi::TopExp_Explorer_ctor(&self.inner, ffi::TopAbs_ShapeEnum::TopAbs_EDGE);

        EdgeIterator { explorer }
    }

    pub fn faces(&self) -> FaceIterator {
        let explorer = ffi::TopExp_Explorer_ctor(&self.inner, ffi::TopAbs_ShapeEnum::TopAbs_FACE);

        FaceIterator { explorer }
    }

    // TODO(bschwind) - Convert the return type to an iterator.
    pub fn faces_along_ray(&self, ray_start: DVec3, ray_dir: DVec3) -> Vec<(Face, DVec3)> {
        let mut intersector = ffi::BRepIntCurveSurface_Inter_ctor();
        let tolerance = 0.0001;
        intersector.pin_mut().Init(
            &self.inner,
            &ffi::gp_Lin_ctor(&make_point(ray_start), &make_dir(ray_dir)),
            tolerance,
        );

        let mut results = vec![];

        while intersector.More() {
            let face = ffi::BRepIntCurveSurface_Inter_face(&intersector);
            let point = ffi::BRepIntCurveSurface_Inter_point(&intersector);

            let face = Face {
                inner: ffi::TopoDS_Face_to_owned(&face),
            };

            results.push((face, dvec3(point.X(), point.Y(), point.Z())));

            intersector.pin_mut().Next();
        }

        results
    }

    pub fn hollow<T: AsRef<Face>>(
        self,
        offset: f64,
        faces_to_remove: impl IntoIterator<Item = T>,
    ) -> Self {
        let mut faces_list = ffi::new_list_of_shape();

        for face in faces_to_remove.into_iter() {
            ffi::shape_list_append_face(faces_list.pin_mut(), &face.as_ref().inner);
        }

        let mut solid_maker = ffi::BRepOffsetAPI_MakeThickSolid_ctor();
        ffi::MakeThickSolidByJoin(
            solid_maker.pin_mut(),
            &self.inner,
            &faces_list,
            offset,
            0.001,
        );

        let hollowed_shape = solid_maker.pin_mut().Shape();
        let inner = ffi::TopoDS_Shape_to_owned(hollowed_shape);

        Self { inner }
    }

    pub fn offset_surface(self, offset: f64) -> Self {
        let faces_to_remove: [Face; 0] = [];
        self.hollow(offset, faces_to_remove)
    }

    /// Hollow `self` by removing `faces_to_remove` and offsetting every
    /// remaining face by `offset` (negative for inward walls), with `join`
    /// choosing `OffsetJoin::Arc` (rolling-ball pipe/sphere at parting corners)
    /// or `OffsetJoin::Intersection` (extended sharp corners). Returns `None`
    /// when the kernel cannot build the thick solid instead of aborting.
    /// Added for parcad; see PARCAD-CHANGES.md.
    pub fn hollow_joined<T: AsRef<Face>>(
        &self,
        offset: f64,
        faces_to_remove: impl IntoIterator<Item = T>,
        join: OffsetJoin,
    ) -> Option<Self> {
        let mut faces_list = ffi::new_list_of_shape();
        for face in faces_to_remove.into_iter() {
            ffi::shape_list_append_face(faces_list.pin_mut(), &face.as_ref().inner);
        }
        let mut solid_maker = ffi::BRepOffsetAPI_MakeThickSolid_ctor();
        ffi::MakeThickSolidByJoinSharp(
            solid_maker.pin_mut(),
            &self.inner,
            &faces_list,
            offset,
            0.001,
            join == OffsetJoin::Intersection,
        );
        if !solid_maker.IsDone() {
            return None;
        }
        let inner = ffi::TopoDS_Shape_to_owned(solid_maker.pin_mut().Shape());
        Some(Self { inner })
    }

    /// [`Self::offset_surface`] with the join chosen: where two offset faces
    /// part, `OffsetJoin::Arc` fills the gap with a pipe or a sphere of the
    /// offset's radius and `OffsetJoin::Intersection` extends the faces until
    /// they meet. Added for parcad; see PARCAD-CHANGES.md.
    pub fn offset_surface_joined(self, offset: f64, join: OffsetJoin) -> Self {
        self.hollow_joined(offset, std::iter::empty::<&Face>(), join)
            .unwrap_or_else(|| Shape::from(Compound::from_shapes(std::iter::empty::<&Shape>())))
    }

    /// The one solid this shape is or bounds: a single solid as it is, or a
    /// single closed shell made into a solid facing outward; `None` for
    /// anything else. Added for parcad; see PARCAD-CHANGES.md.
    pub fn closed_solid(&self) -> Option<Self> {
        let solid = ffi::Shape_closed_solid(&self.inner);
        let solid = Self { inner: ffi::TopoDS_Shape_to_owned(&solid) };
        (solid.faces().next().is_some()).then_some(solid)
    }

    /// Every solid of this shape that does not face outward, one line each,
    /// measured three ways: a point outside its box classifies outside, its
    /// outer shell encloses a positive volume, its void shells negative ones.
    /// Empty when all do. Added for parcad; see PARCAD-CHANGES.md.
    pub fn orientation_faults(&self) -> Vec<String> {
        ffi::Shape_orientation_report(&self.inner).lines().map(str::to_string).collect()
    }

    /// This shape with each solid's shells turned so it faces outward, for a
    /// caller to measure again with [`Self::orientation_faults`]. Added for
    /// parcad; see PARCAD-CHANGES.md.
    pub fn turned_outward(&self) -> Self {
        let turned = ffi::Shape_turned_outward(&self.inner);
        Self { inner: ffi::TopoDS_Shape_to_owned(&turned) }
    }

    /// This shape facing the other way. Added for parcad; see PARCAD-CHANGES.md.
    pub fn reversed(&self) -> Self {
        let reversed = ffi::Shape_reversed(&self.inner);
        Self { inner: ffi::TopoDS_Shape_to_owned(&reversed) }
    }

    /// The enclosed volume with its sign: negative when the shape's faces are
    /// oriented inward, which is what an inside-out solid looks like to every
    /// later boolean. Added for parcad; see PARCAD-CHANGES.md.
    pub fn signed_volume(&self) -> f64 {
        self.volume_properties().0
    }

    /// [`Shape::signed_volume`] with the centre of that volume, which the
    /// same integration computes. Added for parcad; see PARCAD-CHANGES.md.
    pub fn volume_properties(&self) -> (f64, DVec3) {
        let mut props = ffi::GProp_GProps_ctor();
        // Adaptive to 1e-7 relative: the fixed-order default is not exact on
        // B-spline faces, and every caller compares this against a closed form.
        ffi::BRepGProp_VolumeProperties_eps(&self.inner, props.pin_mut(), 1e-7);
        let centre = ffi::GProp_GProps_CentreOfMass(&props);
        (props.Mass(), dvec3(centre.X(), centre.Y(), centre.Z()))
    }

    /// The area of every face in this shape, mm², and their area-weighted
    /// centre — `BRepGProp` on the exact surfaces, never a tessellation.
    /// One integral over the whole shape, where `faces_json` measures face
    /// by face. Added for parcad; see PARCAD-CHANGES.md.
    pub fn surface_properties(&self) -> (f64, DVec3) {
        let mut props = ffi::GProp_GProps_ctor();
        // Adaptive, for the reason `volume_properties` is. 1e-5 is a bound;
        // what it achieves on the corpus is near 1e-7.
        ffi::BRepGProp_SurfaceProperties_eps(&self.inner, props.pin_mut(), 1e-5);
        let centre = ffi::GProp_GProps_CentreOfMass(&props);
        (props.Mass(), dvec3(centre.X(), centre.Y(), centre.Z()))
    }

    /// Which side of the solid's boundary a point is on, `BRepClass3d`. Added
    /// for parcad; see PARCAD-CHANGES.md.
    pub fn classify_point(&self, point: DVec3, tolerance: f64) -> PointState {
        match ffi::BRepClass3d_classify(&self.inner, point.x, point.y, point.z, tolerance) {
            0 => PointState::Inside,
            1 => PointState::Outside,
            2 => PointState::OnBoundary,
            _ => PointState::Unknown,
        }
    }

    /// [`Shape::classify_point`] for every one of `points`, loading the solid
    /// once a thread: the points are classified in runs side by side, which
    /// answers as one run does unless a run says a point's answer rested on
    /// the points before it, and then one run is what is made. Added for
    /// parcad; see PARCAD-CHANGES.md.
    pub fn classify_points(&self, points: &[DVec3], tolerance: f64) -> Vec<PointState> {
        /// Points a run is worth loading the solid again for.
        const RUN: usize = 64;
        if points.is_empty() {
            return Vec::new();
        }
        // A finished shape is only read here, and OCCT reads one from many threads.
        struct Read<'a>(&'a Shape);
        unsafe impl Sync for Read<'_> {}
        impl Read<'_> {
            fn run(&self, points: &[f64], tolerance: f64) -> (Vec<i32>, bool) {
                let mut carried = false;
                let states = ffi::BRepClass3d_classify_points(&self.0.inner, points, tolerance, &mut carried);
                (states, carried)
            }
        }
        let shape = Read(self);
        let run = |points: &[f64]| shape.run(points, tolerance);
        let flat: Vec<f64> = points.iter().flat_map(|p| p.to_array()).collect();
        let threads = if cfg!(target_family = "wasm") {
            1
        } else {
            std::thread::available_parallelism().map_or(1, |n| n.get()).min(points.len() / RUN)
        };
        let side_by_side = (threads > 1).then(|| {
            let each = points.len().div_ceil(threads) * 3;
            std::thread::scope(|scope| {
                let runs: Vec<_> = flat.chunks(each).map(|part| scope.spawn(|| run(part))).collect();
                let mut states = Vec::with_capacity(points.len());
                let mut carried = false;
                for part in runs {
                    let (part, moved) = part.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                    states.extend(part);
                    carried |= moved;
                }
                (!carried).then_some(states)
            })
        });
        side_by_side
            .flatten()
            .unwrap_or_else(|| run(&flat).0)
            .into_iter()
            .map(PointState::of)
            .collect()
    }

    /// The least distance from a point to this shape, and the point of it that
    /// is measured to: 0 for a point inside a solid. Ask a compound of its
    /// faces for the distance to its boundary. Added for parcad.
    pub fn distance_to_point(&self, point: DVec3) -> Option<(f64, DVec3)> {
        let probe: Shape = Vertex::new(point).into();
        probe
            .least_distance_to(self)
            .map(|(distance, _, on_shape)| (distance, on_shape))
    }

    /// Load this shape for repeated ray casts. Added for parcad.
    pub fn ray_caster(&self, tolerance: f64) -> RayCaster {
        let mut inner = ffi::BRepIntCurveSurface_Inter_ctor();
        ffi::BRepIntCurveSurface_Inter_load(inner.pin_mut(), &self.inner, tolerance);
        RayCaster {
            inner,
            faces: self.face_map(),
        }
    }

    /// Points on every face: a `per_side` by `per_side` grid over each face's
    /// parameters, those inside the face kept. Added for parcad.
    pub fn face_grid(&self, per_side: usize) -> Vec<DVec3> {
        ffi::Shape_face_grid(&self.inner, per_side as i32)
            .chunks_exact(3)
            .map(|c| dvec3(c[0], c[1], c[2]))
            .collect()
    }

    /// Points on this shape's faces that lie in each of `boxes`, `per_side`
    /// squared a face, off its middle and its edges. Added for parcad; see
    /// PARCAD-CHANGES.md.
    pub fn face_points_in(&self, boxes: &[(DVec3, DVec3)], per_side: usize) -> Vec<Vec<DVec3>> {
        let flat: Vec<f64> = boxes.iter().flat_map(|(lo, hi)| [lo.to_array(), hi.to_array()].concat()).collect();
        let mut out = vec![Vec::new(); boxes.len()];
        for p in ffi::Shape_face_points_in(&self.inner, &flat, per_side as i32).chunks_exact(4) {
            out[p[0] as usize].push(dvec3(p[1], p[2], p[3]));
        }
        out
    }

    /// This shape's faces, held to ask what of other shapes lies on them.
    /// Added for parcad; see PARCAD-CHANGES.md.
    pub fn hold_faces(&self) -> HeldFaces {
        HeldFaces { inner: ffi::HeldFaces_new(&self.inner) }
    }

    /// Load this solid for point-in-solid questions asked a call at a time.
    /// Added for parcad; see PARCAD-CHANGES.md.
    pub fn solid_probe(&self) -> SolidProbe {
        SolidProbe { inner: ffi::SolidProbe_new(&self.inner) }
    }

    /// Load this shape for repeated nearest-boundary-point questions. Added
    /// for parcad; see PARCAD-CHANGES.md.
    pub fn nearest_boundary(&self) -> NearestBoundary {
        NearestBoundary {
            inner: ffi::NearestBoundary_new(&self.inner),
        }
    }

    /// Every face of this shape, numbered in traversal order — the numbering
    /// `Mesh::faces` and `faces_json` use. Added for parcad.
    pub fn face_map(&self) -> FaceMap {
        let mut inner = ffi::new_indexed_map_of_shape();
        ffi::map_shapes(
            &self.inner,
            ffi::TopAbs_ShapeEnum::TopAbs_FACE,
            inner.pin_mut(),
        );
        FaceMap { inner }
    }

    /// Two boxes either side of [`Self::bounds_optimal`], both cheap: one that
    /// encloses the shape (control points and tolerances), and the box of its
    /// triangulation's nodes, which lie on it — `None` unless every face is
    /// triangulated. `None` for a shape with no extent. Added for parcad.
    #[allow(clippy::type_complexity)]
    pub fn bounds_bracket(&self) -> Option<((DVec3, DVec3), Option<(DVec3, DVec3)>)> {
        let mut o = [0.0f64; 6];
        let mut i = [f64::NAN; 6];
        let [x0, y0, z0, x1, y1, z1] = &mut o;
        let [a0, b0, c0, a1, b1, c1] = &mut i;
        if !ffi::Shape_bounds_bracket(&self.inner, x0, y0, z0, x1, y1, z1, a0, b0, c0, a1, b1, c1) {
            return None;
        }
        let outer = (dvec3(o[0], o[1], o[2]), dvec3(o[3], o[4], o[5]));
        let inner = i.iter().all(|v| v.is_finite()).then(|| (dvec3(i[0], i[1], i[2]), dvec3(i[3], i[4], i[5])));
        Some((outer, inner))
    }

    /// A box no point of the shape lies outside, from control points and
    /// analytic extents: never inside [`Self::bounds_optimal`], and many
    /// times cheaper on a spline surface. `None` for a shape with no extent.
    /// Added for parcad.
    pub fn bounds_enclosing(&self) -> Option<(DVec3, DVec3)> {
        let mut b = [0.0f64; 6];
        let [x0, y0, z0, x1, y1, z1] = &mut b;
        ffi::Shape_bounds_enclosing(&self.inner, x0, y0, z0, x1, y1, z1)
            .then(|| (dvec3(b[0], b[1], b[2]), dvec3(b[3], b[4], b[5])))
    }

    /// Whether the shape is proven to lie inside the box `low..high`, from
    /// boxes that are certain to hold each of its pieces. `false` is not a
    /// claim that it leaves the box: measure [`Self::bounds_optimal`] then.
    /// Added for parcad; see PARCAD-CHANGES.md.
    pub fn proven_within(&self, low: DVec3, high: DVec3) -> bool {
        ffi::Shape_proven_within(&self.inner, low.x, low.y, low.z, high.x, high.y, high.z)
    }

    /// Tight bounds from the exact geometry, `BRepBndLib::AddOptimal` with no
    /// triangulation and no tolerance gap. `None` for a shape with no extent.
    /// Added for parcad.
    pub fn bounds_optimal(&self) -> Option<(DVec3, DVec3)> {
        let (mut x0, mut y0, mut z0, mut x1, mut y1, mut z1) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        ffi::Shape_bounds_optimal(
            &self.inner,
            &mut x0,
            &mut y0,
            &mut z0,
            &mut x1,
            &mut y1,
            &mut z1,
        )
        .then(|| (dvec3(x0, y0, z0), dvec3(x1, y1, z1)))
    }
}

/// How an offset fills the gap where two offset faces part; see
/// [`Shape::offset_surface_joined`]. Added for parcad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffsetJoin {
    /// A pipe or a sphere of the offset's radius: every point exactly the offset away.
    Arc,
    /// The faces extended until they meet: a sharp corner.
    Intersection,
}

/// Where a point lies relative to a solid. Added for parcad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointState {
    Inside,
    Outside,
    /// Within the classification tolerance of a face.
    OnBoundary,
    Unknown,
}

impl PointState {
    fn of(code: i32) -> Self {
        match code {
            0 => PointState::Inside,
            1 => PointState::Outside,
            2 => PointState::OnBoundary,
            _ => PointState::Unknown,
        }
    }
}

/// Which way a line crosses the material at a hit. Added for parcad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crossing {
    Entering,
    Leaving,
    /// The line grazes the surface without passing through it.
    Tangent,
}

/// A sub-shape by identity — `TopoDS_Shape::IsSame`: the same `TShape` at the
/// same location, orientation aside — hashing as OCCT's own shape maps do, so
/// a `HashSet<Identity>` holds each face or edge once however many times a
/// history handed it back. Added for parcad; see PARCAD-CHANGES.md.
pub struct Identity<'a>(&'a ffi::TopoDS_Shape);

impl PartialEq for Identity<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.IsSame(other.0)
    }
}

impl Eq for Identity<'_> {}

impl std::hash::Hash for Identity<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_usize(ffi::Shape_identity_hash(self.0));
    }
}

impl Shape {
    /// Whether this is `other`'s own `TShape` at its location, orientation
    /// aside: the same object, not an equal one. Added for parcad.
    pub fn is_same(&self, other: &Shape) -> bool {
        self.inner.IsSame(&other.inner)
    }
}

impl Face {
    pub fn identity(&self) -> Identity<'_> {
        Identity(ffi::cast_face_to_shape(&self.inner))
    }
}

impl Edge {
    pub fn identity(&self) -> Identity<'_> {
        Identity(ffi::cast_edge_to_shape(&self.inner))
    }
}

/// A shape's faces by traversal number. Added for parcad.
pub struct FaceMap {
    inner: UniquePtr<ffi::IndexedMapOfShape>,
}

impl FaceMap {
    /// The face's 0-based traversal number, or `None` for a face that is not
    /// a sub-shape of the mapped shape (a copy, however exactly placed).
    pub fn index_of(&self, face: &Face) -> Option<usize> {
        let found = ffi::IndexedMapOfShape_find_index(&self.inner, ffi::cast_face_to_shape(&face.inner));
        (found > 0).then(|| found as usize - 1)
    }

    pub fn len(&self) -> usize {
        self.inner.Extent() as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One place a line meets a shape's boundary. Added for parcad.
pub struct RayHit {
    /// Parameter along the line from its origin, in the direction's units —
    /// millimetres for a unit direction. Negative behind the origin.
    pub distance: f64,
    pub point: DVec3,
    /// Traversal number of the face hit, in the shape's own face order.
    pub face: usize,
    pub crossing: Crossing,
    /// The hit lies on the face's boundary rather than inside it, which is
    /// where a neighbouring face reports the same hit again.
    pub on_boundary: bool,
}

/// A shape held ready for many lines, `BRepIntCurveSurface_Inter` loaded
/// once. Added for parcad; see PARCAD-CHANGES.md.
pub struct RayCaster {
    inner: UniquePtr<ffi::BRepIntCurveSurface_Inter>,
    faces: FaceMap,
}

impl RayCaster {
    /// Every hit along the infinite line through `origin` in `direction`,
    /// sorted by parameter, hits behind the origin included.
    pub fn cast(&mut self, origin: DVec3, direction: DVec3) -> Vec<RayHit> {
        let line = ffi::gp_Lin_ctor(&make_point(origin), &make_dir(direction));
        ffi::BRepIntCurveSurface_Inter_init_line(self.inner.pin_mut(), &line);

        let mut hits = Vec::new();
        while self.inner.More() {
            let point = ffi::BRepIntCurveSurface_Inter_point(&self.inner);
            let face = ffi::BRepIntCurveSurface_Inter_face(&self.inner);
            let face = Face {
                inner: ffi::TopoDS_Face_to_owned(&face),
            };
            hits.push(RayHit {
                distance: ffi::BRepIntCurveSurface_Inter_w(&self.inner),
                point: dvec3(point.X(), point.Y(), point.Z()),
                face: self.faces.index_of(&face).unwrap_or(usize::MAX),
                crossing: match ffi::BRepIntCurveSurface_Inter_transition(&self.inner) {
                    0 => Crossing::Entering,
                    1 => Crossing::Leaving,
                    _ => Crossing::Tangent,
                },
                on_boundary: ffi::BRepIntCurveSurface_Inter_state(&self.inner) == 1,
            });
            self.inner.pin_mut().Next();
        }
        hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        hits
    }
}

/// The faces of a shape, for what of another lies on them. Added for parcad;
/// see PARCAD-CHANGES.md.
pub struct HeldFaces {
    inner: UniquePtr<ffi::HeldFaces>,
}

impl HeldFaces {
    /// The points of `shape`'s [`Shape::face_grid`] that are not shown to be on
    /// these faces. A face that is one of them contributes none, nor does a
    /// point inside one on the same surface.
    pub fn grid_off(&self, shape: &Shape, per_side: usize) -> Vec<DVec3> {
        ffi::HeldFaces_grid_off(&self.inner, &shape.inner, per_side as i32)
            .chunks_exact(3)
            .map(|c| dvec3(c[0], c[1], c[2]))
            .collect()
    }
}

/// A solid held loaded for point-in-solid questions; each call answers as
/// [`Shape::classify_points`] on its own would. Added for parcad; see
/// PARCAD-CHANGES.md.
pub struct SolidProbe {
    inner: UniquePtr<ffi::SolidProbe>,
}

impl SolidProbe {
    pub fn classify_points(&mut self, points: &[DVec3], tolerance: f64) -> Vec<PointState> {
        let flat: Vec<f64> = points.iter().flat_map(|p| p.to_array()).collect();
        ffi::SolidProbe_classify(self.inner.pin_mut(), &flat, tolerance).into_iter().map(PointState::of).collect()
    }
}

/// A shape held ready for many nearest-point questions, every face's and
/// edge's projector built once. Added for parcad; see PARCAD-CHANGES.md.
pub struct NearestBoundary {
    inner: UniquePtr<ffi::NearestBoundary>,
}

/// A boundary point, and the traversal number of a face it lies on.
#[derive(Debug, Clone, Copy)]
pub struct BoundaryPoint {
    pub distance: f64,
    pub point: DVec3,
    pub face: usize,
}

impl NearestBoundary {
    /// The boundary point nearest `point`, if one is nearer than `within`. A
    /// point on an edge names one of the faces that share it.
    pub fn nearest_within(&mut self, point: DVec3, within: f64) -> Option<BoundaryPoint> {
        let mut at = make_point(DVec3::ZERO);
        let mut face = -1;
        let distance = ffi::NearestBoundary_nearest(
            self.inner.pin_mut(),
            point.x,
            point.y,
            point.z,
            within,
            at.pin_mut(),
            &mut face,
        );
        (distance >= 0.0 && face >= 0).then(|| BoundaryPoint {
            distance,
            point: dvec3(at.X(), at.Y(), at.Z()),
            face: face as usize,
        })
    }

    /// The point of face `face`'s surface nearest `point`, and the face's
    /// outward unit normal there. `None` where the surface has no normal, or
    /// where that point is outside the face.
    pub fn project(&mut self, face: usize, point: DVec3) -> Option<(DVec3, DVec3)> {
        let mut at = make_point(DVec3::ZERO);
        let mut normal = ffi::new_vec(0.0, 0.0, 0.0);
        let ok = ffi::NearestBoundary_project(
            self.inner.pin_mut(),
            face as i32,
            point.x,
            point.y,
            point.z,
            at.pin_mut(),
            normal.pin_mut(),
        );
        let n = dvec3(normal.X(), normal.Y(), normal.Z());
        let len = n.length();
        (ok && len.is_finite() && len > 1e-12).then(|| (dvec3(at.X(), at.Y(), at.Z()), n / len))
    }

    /// The point of face `face` at surface parameters `uv` — the raw ones
    /// [`crate::mesh::Mesh::face_uvs`] holds — and the outward unit normal
    /// there. `None` where the surface has no normal, or, with `inside`, where
    /// the point is outside the face.
    pub fn evaluate(&mut self, face: usize, uv: DVec2, inside: bool) -> Option<(DVec3, DVec3)> {
        let mut at = make_point(DVec3::ZERO);
        let mut normal = ffi::new_vec(0.0, 0.0, 0.0);
        let ok = ffi::NearestBoundary_evaluate(
            self.inner.pin_mut(),
            face as i32,
            uv.x,
            uv.y,
            inside,
            at.pin_mut(),
            normal.pin_mut(),
        );
        let n = dvec3(normal.X(), normal.Y(), normal.Z());
        let len = n.length();
        (ok && len.is_finite() && len > 1e-12).then(|| (dvec3(at.X(), at.Y(), at.Z()), n / len))
    }

    /// Every edge between two different faces, sampled at most `spacing`
    /// apart and at least eight times: the angle the material encloses
    /// between the two faces at each sample.
    pub fn edge_wedges(&mut self, spacing: f64) -> Vec<EdgeWedge> {
        let mut out = Vec::new();
        ffi::NearestBoundary_edge_wedges(self.inner.pin_mut(), spacing, &mut out);
        out.chunks_exact(11)
            .map(|r| EdgeWedge {
                edge: r[0] as usize,
                faces: (r[1] as usize, r[2] as usize),
                point: dvec3(r[3], r[4], r[5]),
                angle_deg: r[6],
                corrected: r[7] as usize,
                into: dvec3(r[8], r[9], r[10]),
            })
            .collect()
    }

    /// The least distance between faces `a` and `b` nearest `near`, one point
    /// on each, settled on the surfaces: where a line or a patch of equal
    /// distances continues from a point [`Self::close_pairs`] gave. The two
    /// points and whether both are inside their faces.
    pub fn settle_pair(&mut self, a: usize, b: usize, near: (DVec3, DVec3)) -> Option<ClosePair> {
        let mut pa = make_point(DVec3::ZERO);
        let mut pb = make_point(DVec3::ZERO);
        let mut inside = false;
        let d = ffi::NearestBoundary_settle_pair(
            self.inner.pin_mut(),
            a as i32,
            b as i32,
            &make_point(near.0),
            &make_point(near.1),
            pa.pin_mut(),
            pb.pin_mut(),
            &mut inside,
        );
        (d >= 0.0).then(|| ClosePair {
            faces: (a, b),
            distance: d,
            points: (dvec3(pa.X(), pa.Y(), pa.Z()), dvec3(pb.X(), pb.Y(), pb.Z())),
            inside,
        })
    }

    /// Pairs of faces sharing no edge that come nearer each other than
    /// `reach`, found on the shape's triangulation and settled on the
    /// surfaces. Needs the shape meshed first; faces without triangles are
    /// left out.
    pub fn close_pairs(&mut self, reach: f64) -> Vec<ClosePair> {
        let mut out = Vec::new();
        ffi::NearestBoundary_close_pairs(self.inner.pin_mut(), reach, &mut out);
        out.chunks_exact(10)
            .map(|r| ClosePair {
                faces: (r[0] as usize, r[1] as usize),
                distance: r[2],
                points: (dvec3(r[3], r[4], r[5]), dvec3(r[6], r[7], r[8])),
                inside: r[9] != 0.0,
            })
            .collect()
    }
}

/// Two faces nearer each other than a reach, and where.
#[derive(Debug, Clone, Copy)]
pub struct ClosePair {
    pub faces: (usize, usize),
    /// The least distance between the two surfaces, mm; the triangles' when
    /// `inside` is false.
    pub distance: f64,
    /// Where it is attained, on the first face and on the second.
    pub points: (DVec3, DVec3),
    /// Whether both points are inside their faces, so that the distance is
    /// measured square to both surfaces.
    pub inside: bool,
}

/// One sample along an edge between two faces.
#[derive(Debug, Clone, Copy)]
pub struct EdgeWedge {
    /// The edge's traversal number.
    pub edge: usize,
    /// The two faces' traversal numbers.
    pub faces: (usize, usize),
    pub point: DVec3,
    /// The angle the material encloses between the faces: 0 a knife edge,
    /// 90 a box's, 180 smooth, above 180 concave.
    pub angle_deg: f64,
    /// Faces of this edge whose side the classifier had to correct; zero
    /// unless the orientation rule failed.
    pub corrected: usize,
    /// Unit direction into the material, halving the angle between the faces.
    pub into: DVec3,
}

/// A fillet or chamfer that built, with its history still alive. Added for
/// parcad; see PARCAD-CHANGES.md. `generated` is what each treated edge became
/// (its new faces, usually one); the methods answer what any input face or
/// edge became, which is what lets a name survive the treatment.
pub struct Treatment {
    pub generated: Vec<(Edge, Vec<Shape>)>,
    history: UniquePtr<history::ParcadEdgeTreatment>,
}

/// How a fillet's surface meets the faces it joins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlendContinuity {
    /// The rolling ball's circle: tangent to each face, its curvature 1/R
    /// against the face's own.
    Tangent,
    /// A section whose curvature matches each face's where it meets it, so
    /// the blend is G2 to its faces. Built by a vendored kernel patch. It is as
    /// round as the circle of the same radius and starts `reach` times further
    /// from the edge; `reach` is 1 or more.
    Curvature { reach: f64 },
}

/// The leg of an unequal chamfer on the face across the edge from the one
/// its distance lies on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SecondLeg {
    /// Its own distance from the edge, mm.
    Distance(f64),
    /// The angle between the bevel and the face the first distance lies on.
    AngleDeg(f64),
}

/// Which local operation `Shape::treat_edges_with_history` runs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum TreatmentKind {
    Fillet(BlendContinuity),
    Chamfer,
}

/// How a fillet's blends meet the faces they were rolled on, measured on the
/// result along every rail (see `ParcadEdgeTreatment::join_continuity`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JoinContinuity {
    /// The widest angle between a blend's normal and its face's, in degrees.
    pub angle_deg: f64,
    /// The largest difference in normal curvature across a rail, per mm.
    pub curvature_jump_per_mm: f64,
    /// How many rails were measured.
    pub rails: usize,
}

impl Treatment {
    /// The copy of the input the builder treated, which the result shares its
    /// untouched faces with. The builder is given a copy because it widens
    /// tolerances on what it is given, even when the result is then refused.
    pub fn input(&self) -> Shape {
        Shape { inner: ffi::TopoDS_Shape_to_owned(self.history.input()) }
    }

    /// How the blends meet the faces they were rolled on, measured on the
    /// result. No rails for a chamfer.
    pub fn join_continuity(&mut self) -> JoinContinuity {
        let mut angle_deg = 0.0;
        let mut curvature_jump_per_mm = 0.0;
        let rails = self
            .history
            .pin_mut()
            .join_continuity(&mut angle_deg, &mut curvature_jump_per_mm);
        JoinContinuity { angle_deg, curvature_jump_per_mm, rails }
    }

    /// How far a blend's edge runs off the faces it bounds, mm, at worst, as the
    /// kernel measured it. Zero for a chamfer.
    pub fn widest_edge_gap(&mut self) -> f64 {
        self.history.pin_mut().widest_edge_gap()
    }

    pub fn modified_edge(&mut self, edge: &Edge) -> Vec<Edge> {
        super::boolean_shape::edges(
            self.history
                .pin_mut()
                .modified(ffi::cast_edge_to_shape(&edge.inner)),
        )
    }

    pub fn is_deleted_edge(&mut self, edge: &Edge) -> bool {
        self.history
            .pin_mut()
            .is_deleted(ffi::cast_edge_to_shape(&edge.inner))
    }

    pub fn modified_face(&mut self, face: &Face) -> Vec<Face> {
        super::boolean_shape::faces(
            self.history
                .pin_mut()
                .modified(ffi::cast_face_to_shape(&face.inner)),
        )
    }

    pub fn is_deleted_face(&mut self, face: &Face) -> bool {
        self.history
            .pin_mut()
            .is_deleted(ffi::cast_face_to_shape(&face.inner))
    }
}

/// A same-domain unify pass that built, with its history alive: the merged
/// shape, and the answer to what any input face or edge became.
pub struct Unification {
    pub shape: Shape,
    history: UniquePtr<history::ParcadUnify>,
}

impl Unification {
    pub fn modified_edge(&self, edge: &Edge) -> Vec<Edge> {
        super::boolean_shape::edges(self.history.modified(ffi::cast_edge_to_shape(&edge.inner)))
    }

    pub fn is_deleted_edge(&self, edge: &Edge) -> bool {
        self.history.is_deleted(ffi::cast_edge_to_shape(&edge.inner))
    }

    pub fn modified_face(&self, face: &Face) -> Vec<Face> {
        super::boolean_shape::faces(self.history.modified(ffi::cast_face_to_shape(&face.inner)))
    }

    pub fn is_deleted_face(&self, face: &Face) -> bool {
        self.history.is_deleted(ffi::cast_face_to_shape(&face.inner))
    }
}

/// The kernel's own words for a treatment that did not build: what `Build`
/// raised, or the quiet not-done when it raised nothing.
fn treatment_failure(treatment: &UniquePtr<history::ParcadEdgeTreatment>) -> String {
    let raised = treatment.failure();
    if raised.is_empty() {
        "the builder reported the command not done and raised nothing".into()
    } else {
        raised
    }
}
