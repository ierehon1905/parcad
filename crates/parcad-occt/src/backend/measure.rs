use super::*;

/// What building a subtree measured that the report carries: the worst fit
/// deviation, and the thinnest and thickest wall of any walled loft.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measured {
    pub deviation_mm: Option<f64>,
    pub loft_wall_mm: Option<[f64; 2]>,
    pub facet_sag_mm: Option<f64>,
    /// The thinnest and thickest any `thicken` measured, square to its surface.
    pub thickened_mm: Option<[f64; 2]>,
    /// The least and greatest distance any `offsetSurface` moved its surface.
    pub offset_mm: Option<[f64; 2]>,
    /// The widest any filled patch's boundary strays from the edges it fills.
    pub patch_gap_mm: Option<f64>,
    /// The largest step in normal curvature where any `smooth()` blend meets
    /// the faces it joins, per mm; 0 is curvature continuous.
    pub curvature_jump_per_mm: Option<f64>,
}

pub(in crate::backend) fn widen(range: &mut Option<[f64; 2]>, other: Option<[f64; 2]>) {
    if let Some([lo, hi]) = other {
        *range = Some(range.map_or([lo, hi], |[a, b]| [a.min(lo), b.max(hi)]));
    }
}

impl Measured {
    pub(in crate::backend) fn merge(&mut self, other: &Measured) {
        widen(&mut self.thickened_mm, other.thickened_mm);
        widen(&mut self.offset_mm, other.offset_mm);
        if let Some(d) = other.patch_gap_mm {
            self.patch_gap_mm = Some(self.patch_gap_mm.map_or(d, |worst| worst.max(d)));
        }
        if let Some(d) = other.deviation_mm {
            self.deviation_mm = Some(self.deviation_mm.map_or(d, |worst| worst.max(d)));
        }
        if let Some([lo, hi]) = other.loft_wall_mm {
            self.loft_wall_mm = Some(self.loft_wall_mm.map_or([lo, hi], |[a, b]| [a.min(lo), b.max(hi)]));
        }
        if let Some(sag) = other.facet_sag_mm {
            self.facet_sag_mm = Some(self.facet_sag_mm.map_or(sag, |worst| worst.max(sag)));
        }
        if let Some(jump) = other.curvature_jump_per_mm {
            self.curvature_jump_per_mm = Some(self.curvature_jump_per_mm.map_or(jump, |worst| worst.max(jump)));
        }
    }
}

thread_local! {
    /// What has been measured so far, one frame per subtree being measured:
    /// the outermost is the request's, the rest are cache entries in the
    /// making.
    pub(in crate::backend) static MEASURED: std::cell::RefCell<Vec<Measured>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(in crate::backend) fn record(measured: Measured) {
    MEASURED.with(|frames| {
        for frame in frames.borrow_mut().iter_mut() {
            frame.merge(&measured);
        }
    });
}

pub(in crate::backend) fn record_fit(deviation_mm: f64) {
    record(Measured { deviation_mm: Some(deviation_mm), ..Measured::default() });
}

pub(in crate::backend) fn push_measured_frame() {
    MEASURED.with(|frames| frames.borrow_mut().push(Measured::default()));
}

pub(in crate::backend) fn pop_measured_frame() -> Measured {
    MEASURED.with(|frames| frames.borrow_mut().pop().unwrap_or_default())
}

/// Run `build` and return, beside its result, what it measured on the way —
/// the worst deviation of any curve fitted and the range of any loft wall.
/// A subtree the cache reused reports what was measured when it was built.
pub fn measuring_fits<T>(build: impl FnOnce() -> T) -> (T, Measured) {
    push_measured_frame();
    let out = build();
    (out, pop_measured_frame())
}

/// Bounding box of a shape, from its tessellation.
///
/// Meshing to measure is not free: on a fine smooth surface it is millions of
/// triangles, where `Shape::bounds_optimal` reads the exact geometry instead
/// (the loft's bulge check). Tessellation only ever sits *inside* a curved surface, so the box can
/// be very slightly small — irrelevant at 0.01 mm deflection against the
/// tolerances it is compared with.
pub(in crate::backend) fn bbox(shape: &Shape) -> (DVec3, DVec3) {
    let mesh = shape.mesh();
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for v in &mesh.vertices {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    (lo, hi)
}

/// Check that a solid offset actually moved the whole shape.
///
/// `offset_surface` is exact on a primitive and quietly *wrong* on a boolean:
/// offsetting the union of a plate and a post returns only the post, with no
/// error and a perfectly valid solid to show for it. A wrong answer that looks
/// right is worse than a refusal, and the refusal has to be automatic — an
/// allow-list of "shapes known to work" would be a guess that rots, while this
/// is a fact about the result in hand.
///
/// Offsetting by `d` moves every extreme of the bounding box out by exactly `d`,
/// whatever the shape, so a dropped body shows up immediately. Returns how far
/// off the result is, in mm.
pub(in crate::backend) fn offset_slip(before: (DVec3, DVec3), after: (DVec3, DVec3), d: f64) -> f64 {
    let expected_min = before.0 - DVec3::splat(d);
    let expected_max = before.1 + DVec3::splat(d);
    (after.0 - expected_min)
        .abs()
        .max((after.1 - expected_max).abs())
        .max_element()
}

/// Check that an edge treatment did not enlarge the part.
///
/// Same argument as [`offset_slip`], applied to fillets and chamfers: OCCT will
/// return a shape rather than an error for a radius the material cannot take,
/// and the shape is wrong. Measured — `box(10,10,10).edges(">Z").fillet(8)`
/// came back 14.95 x 14.10 x 10.54 mm. (At radius 5 the same call reports
/// not-done, caught and refused with a measured radius; radius 8 is the
/// silent case.)
///
/// A fillet removes material at a convex edge and adds it inside a concavity.
/// Neither moves a bounding-box extreme outward, whatever the shape or the
/// selection, so containment is a fact about the result rather than a guess
/// about the input. The check is one-sided: shrinking is the normal outcome.
///
/// Returns how far outside the original box the result reaches, in mm.
pub(in crate::backend) fn growth_slip(before: (DVec3, DVec3), after: (DVec3, DVec3)) -> f64 {
    let below = before.0 - after.0; // the low corner moved down
    let above = after.1 - before.1; // the high corner moved up
    below.max(above).max_element().max(0.0)
}

/// Five times the mesher's deflection: loose enough not to trip on
/// tessellation, far tighter than any real geometry error.
pub(in crate::backend) const SLIP_TOLERANCE_MM: f64 = 0.05;

/// The widest a `smooth()` blend's normal may lean from its face's along a
/// rail before the blend is refused as not tangent. The kernel's blends
/// measure under 0.001° on cylinders; the three-edge corner it cannot make
/// measures 2.8°.
pub(in crate::backend) const SMOOTH_TANGENT_TOLERANCE_DEG: f64 = 0.05;

/// The largest step in normal curvature a `smooth()` blend may have along a
/// rail, as a fraction of the 1/R a fillet steps by. The built sections
/// measure 1e-13/mm and below; this is where a reflection line would start
/// to show a kink.
pub(in crate::backend) const SMOOTH_CURVATURE_TOLERANCE: f64 = 0.01;

/// How far an edge of a `smooth()` blend may run off the faces it bounds, mm.
/// The edges the kernel draws measure 1e-4 and below; a blend that stopped
/// short of the face that ends it measures 0.01 and up, in a solid that is
/// valid to every other check and has the wrong volume.
pub(in crate::backend) const SMOOTH_EDGE_GAP_MM: f64 = 1e-3;

/// Where three or more of the edges a `smooth()` selects meet, as a sentence
/// naming the first such corner, or `None` when every vertex has at most two.
/// A closed edge, a hole's rim, has no corner and does not count.
pub(in crate::backend) fn smoothed_corner(edges: &[Edge]) -> Option<String> {
    let mut incident: BTreeMap<[i64; 3], (usize, DVec3)> = BTreeMap::new();
    for edge in edges {
        let (start, end) = (edge.start_point(), edge.end_point());
        if (end - start).length_squared() <= 1e-16 {
            continue;
        }
        for point in [start, end] {
            incident.entry(vertex_key(point)).or_insert((0, point)).0 += 1;
        }
    }
    let corners: Vec<(usize, DVec3)> = incident.into_values().filter(|(n, _)| *n >= 3).collect();
    let (ways, at) = corners.iter().max_by_key(|(n, _)| *n)?;
    Some(format!(
        "{ways} of them meet at ({:.2}, {:.2}, {:.2}){}",
        at.x,
        at.y,
        at.z,
        match corners.len() {
            1 => String::new(),
            n => format!(", one of {n} such corners"),
        }
    ))
}

/// How far a helical sweep's fitted spine may stray from the exact helix, and
/// how many points along it that is measured at.
pub(in crate::backend) const HELIX_TOLERANCE_MM: f64 = 1e-4;
pub(in crate::backend) const HELIX_SAMPLES: i32 = 4000;

/// Follow a chain of translations down to the node underneath.
///
/// Lets an operation ask "what shape is this really, and where" without caring
/// how many `.at()` calls the script stacked up on the way. Only translations
/// are peeled: any other transform changes what the underlying shape *is*.
pub(in crate::backend) fn peel_translations(doc: &Doc, mut id: NodeId, mut offset: DVec3) -> Result<(NodeId, DVec3)> {
    while let Op::Translate { child, by } = &doc.node(id)?.op {
        offset += v(*by);
        id = *child;
    }
    Ok((id, offset))
}

/// What to call an operation when explaining why it was refused.
pub(in crate::backend) fn op_name(op: &Op) -> &'static str {
    match op {
        Op::Cuboid { .. } => "box",
        Op::Sphere { .. } => "sphere",
        Op::Revolve { .. } => "revolve",
        Op::Torus { .. } => "torus",
        Op::Extrude { .. } => "extrude",
        Op::Loft { .. } => "loft",
        Op::Sweep { .. } => "sweep",
        Op::Thread { .. } => "thread",
        Op::Mirror { .. } => "mirror",
        Op::Cylinder { .. } => "cylinder",
        Op::Union { .. } => "union",
        Op::Difference { .. } => "difference",
        Op::Intersection { .. } => "intersection",
        Op::Translate { .. } => "translation",
        Op::Rotate { .. } => "rotation",
        Op::Scale { .. } => "scale",
        Op::Offset { .. } => "offset",
        Op::Shell { .. } => "shell",
        Op::BridgeHoles { .. } => "bridge holes",
        Op::TeardropHoles { .. } => "teardrop holes",
        Op::SplitAt { .. } => "split",
        Op::Pin { .. } => "pin",
        Op::Mark { .. } => "mark",
        Op::StepIn { .. } => "step in",
        Op::PocketFor { .. } => "pocket for",
        Op::Piece { .. } => "piece",
        Op::SelectBody { .. } => "select body",
        Op::Fillet { .. } => "fillet",
        Op::Chamfer { .. } => "chamfer",
        Op::Bodies { .. } => "bodies",
        Op::Group { .. } => "group",
        Op::GroupMember { .. } => "group member",
        Op::SurfaceExtrude { .. } => "surface extrude",
        Op::SurfaceRevolve { .. } => "surface revolve",
        Op::SurfaceLoft { .. } => "surface loft",
        Op::SurfaceSweep { .. } => "surface sweep",
        Op::Patch { .. } => "patch",
        Op::Stitch { .. } => "stitch",
        Op::Trim { .. } => "trim",
        Op::Thicken { .. } => "thicken",
        Op::OffsetSurface { .. } => "surface offset",
        Op::Place { .. } => "place",
        Op::DefineAnchor { .. } => "define anchor",
    }
}

/// [`op_name`] with its article, for a sentence: "an extrude", "a union".
pub(in crate::backend) fn op_phrase(op: &Op) -> String {
    let name = op_name(op);
    let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    format!("{article} {name}")
}

