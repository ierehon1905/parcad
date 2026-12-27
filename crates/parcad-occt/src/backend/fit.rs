use super::*;

pub fn build(doc: &Doc) -> Result<Shape> {
    // Reject cycles and dangling references before touching the kernel, where
    // the same mistakes would be far less survivable.
    doc.topo_order()?;
    let shape = build_node(doc, doc.root, DVec3::ZERO)?.shape;
    validity_probe("final shape", &shape);
    check_finished(&shape, "part")?;
    Ok(shape)
}

/// Lay `reference` against `doc` and measure how they sit: the volume they
/// share, and when they share none, the least distance between them.
pub fn check_fit(doc: &Doc, reference: &Doc) -> Result<crate::protocol::FitReport> {
    doc.topo_order()?;
    reference.topo_order()?;
    breadcrumb("building the part");
    let part = build_node(doc, doc.root, DVec3::ZERO)?.shape;
    check_finished(&part, "part")?;
    breadcrumb("building the reference");
    let other = in_document(reference, || build_node(reference, reference.root, DVec3::ZERO))?.shape;
    for (who, shape) in [("the part", &part), ("the reference", &other)] {
        if kind_of(shape)? != Kind::Solid {
            bail!(
                "{who} is a surface, and a fit is measured between solids: there is no volume to interfere. Thicken it first — .thicken(t) — to check how the made part fits"
            );
        }
    }
    check_finished(&other, "reference")?;
    // The boxes first, on the 0.01 mm mesh they have always been read off, and the fit measured after as it always was.
    let (p0, p1) = bbox(&part);
    let (r0, r1) = bbox(&other);
    let mut fit = fit_between(&part, &other)?;
    fit.part_bounds = [p0.to_array(), p1.to_array()];
    fit.reference_bounds = [r0.to_array(), r1.to_array()];
    Ok(fit)
}

/// How two exact solids sit against each other. The measurement behind
/// [`check_fit`], and behind the pairwise report of a part in several bodies.
pub fn fit_between(part: &Shape, other: &Shape) -> Result<crate::protocol::FitReport> {
    Ok(fit_measured(part, other, false, false)?.0)
}

/// [`fit_between`] for two shapes [`clear_by_at_least`] has put apart: the
/// same report, without the boolean that would find nothing shared.
pub fn fit_apart(part: &Shape, other: &Shape) -> Result<crate::protocol::FitReport> {
    Ok(fit_measured(part, other, true, false)?.0)
}

/// [`fit_between`], and where the two interfere as a round body sunk into a
/// round hole, that seat, read off the solid the fit already intersected.
pub fn fit_seated(part: &Shape, other: &Shape) -> Result<(crate::protocol::FitReport, Option<crate::press_fit::Seat>)> {
    fit_measured(part, other, false, true)
}

/// What a bound on a body's distance from another reads of it: a box that
/// holds each of its faces, and what proves it holds none of the other.
#[derive(Clone)]
pub struct Outline {
    pub(in crate::backend) whole: Option<(DVec3, DVec3)>,
    /// Empty when a face has no extent, which bounds nothing.
    pub(in crate::backend) faces: Vec<(DVec3, DVec3)>,
    pub(in crate::backend) holds: Holds,
}

#[derive(Clone)]
pub(in crate::backend) enum Holds {
    /// A surface, which shares no volume: only its distance is measured.
    Nothing,
    /// One solid, by a point on each of its shells.
    Shells(Vec<DVec3>),
    /// Several solids, or a shell with no vertex: nothing here proves what it holds.
    Unproven,
}

impl Outline {
    pub fn of(shape: &Shape) -> Result<Self> {
        let faces: Option<Vec<_>> = shape.faces().map(|face| Shape::from(face).bounds_enclosing()).collect();
        let holds = match kind_of(shape)? {
            Kind::Surface => Holds::Nothing,
            _ if shape.single_solid().is_none() => Holds::Unproven,
            _ => shape.shell_points().into_iter().collect::<Option<Vec<_>>>().map_or(Holds::Unproven, Holds::Shells),
        };
        Ok(Self { whole: shape.bounds_enclosing(), faces: faces.unwrap_or_default(), holds })
    }

    /// How many pairs of their faces have boxes that meet: about how much work
    /// fitting the two is, since a boolean intersects those.
    pub fn faces_meeting(&self, other: &Self) -> usize {
        let meeting = |face: &(DVec3, DVec3)| other.faces.iter().filter(|other| box_gap(*face, **other) <= 0.0).count();
        self.faces.iter().map(meeting).sum()
    }
}

/// The least the two can be apart, mm, from their outlines: the gap between
/// the nearest two face boxes, once neither is shown to hold the other. Zero
/// where that is not shown, or where they could touch.
///
/// Two solids whose faces are apart share volume only if one holds a shell
/// of the other, and a shell clear of a boundary is wholly on one side of
/// it, so one point of each shell, classified, settles it.
pub fn clear_by_at_least(first: (&Shape, &Outline), second: (&Shape, &Outline)) -> f64 {
    let ((a, of_a), (b, of_b)) = (first, second);
    let gap = of_a
        .faces
        .iter()
        .flat_map(|f| of_b.faces.iter().map(move |g| box_gap(*f, *g)))
        .fold(f64::INFINITY, f64::min);
    if !gap.is_finite() || gap <= MISS_GAP_MM + ENCLOSING_SLACK_MM {
        return 0.0;
    }
    let all_outside = |points: &[DVec3], shape: &Shape, outline: &Outline| {
        points.iter().all(|p| {
            let within = outline.whole.is_some_and(|(lo, hi)| p.cmpge(lo).all() && p.cmple(hi).all());
            !within || shape.classify_point(*p, CLASSIFY_TOLERANCE_MM) == PointState::Outside
        })
    };
    match (&of_a.holds, &of_b.holds) {
        (Holds::Nothing, _) | (_, Holds::Nothing) => gap,
        _ if boxes_apart(of_a.whole, of_b.whole, 0.0) => gap,
        (Holds::Shells(in_a), Holds::Shells(in_b)) if all_outside(in_a, b, of_b) && all_outside(in_b, a, of_a) => gap,
        _ => 0.0,
    }
}

/// `Precision::Confusion()`: a shell point is further than any bound that
/// settles a pair from the boundary it is classified against.
pub(in crate::backend) const CLASSIFY_TOLERANCE_MM: f64 = 1e-7;

/// The least distance between a point of one box and a point of the other.
pub(crate) fn box_gap((a0, a1): (DVec3, DVec3), (b0, b1): (DVec3, DVec3)) -> f64 {
    (b0 - a1).max(a0 - b1).max(DVec3::ZERO).length()
}

pub(in crate::backend) fn fit_measured(part: &Shape, other: &Shape, apart: bool, seated: bool) -> Result<(crate::protocol::FitReport, Option<crate::press_fit::Seat>)> {
    let surfaces = [kind_of(part)?, kind_of(other)?];
    if surfaces.contains(&Kind::Surface) {
        // A surface has no volume to share: it is clear of the other body,
        // touches it, or passes through it, which splitting it shows.
        breadcrumb("measuring a surface against a body");
        let Some((distance, on_part, on_other)) = part.least_distance_to(other) else {
            bail!("the kernel could not measure the distance between the two bodies");
        };
        let verdict = if distance > 1e-6 {
            "clear"
        } else {
            let (surface, tool) = if surfaces[0] == Kind::Surface { (part, other) } else { (other, part) };
            let before = surface.faces().count();
            match surface.split_by(tool) {
                Ok((split, _)) if split.faces().count() > before => "crossing",
                _ => "touching",
            }
        };
        let report = crate::protocol::FitReport {
            verdict: verdict.to_owned(),
            interference_mm3: 0.0,
            clearance_mm: Some(distance),
            closest_mm: Some([on_part.to_array(), on_other.to_array()]),
            depth_mm: None,
            deepest_mm: None,
            contact_mm2: None,
            contact_patches: None,
            contact_center_mm: None,
            gap_mm: None,
            gap_at_mm: None,
            part_bounds: [[0.0; 3]; 2],
            reference_bounds: [[0.0; 3]; 2],
        };
        return Ok((report, None));
    }

    // Two solids whose boxes are apart share no volume, and the boolean that
    // would say so was 1.9 s of a 24-body part's 300 pairs.
    let common = if apart || Reach::of(part).apart_from(&Reach::of(other)) {
        None
    } else {
        breadcrumb("intersecting the two");
        let mut common = AdHocShape(part.clone());
        common.intersect(other);
        Some(common.0)
    };
    let interference = match &common {
        Some(common) if common.faces().count() > 0 => common.signed_volume().abs(),
        _ => 0.0,
    };

    let (verdict, clearance, closest) = if interference > 1e-6 {
        ("interfering", None, None)
    } else {
        breadcrumb("measuring the clearance");
        match part.least_distance_to(other) {
            Some((distance, on_part, on_other)) => (
                if distance <= 1e-6 { "touching" } else { "clear" },
                Some(distance),
                Some([on_part.to_array(), on_other.to_array()]),
            ),
            None => bail!(
                "the two solids do not overlap, and the kernel could not measure the \
                 distance between them"
            ),
        }
    };
    // A verdict is half an answer: a volume read as a depth calls a 2 µm graze
    // retention, and `touching` is returned alike for a seated face and a
    // corner. See docs/COIN_HOLDER_REVIEW.md §2.3.
    let (depth_mm, deepest_mm) = match verdict {
        "interfering" => {
            breadcrumb("measuring how deep the overlap goes");
            match common.as_ref().and_then(crate::perceive::deepest_inside) {
                Some((depth, at)) => (Some(depth), Some(at.to_array())),
                None => (None, None),
            }
        }
        _ => (None, None),
    };
    let (contact, gap) = match verdict {
        "touching" => {
            breadcrumb("measuring where the two touch");
            let contact = crate::perceive::contact_between(part, other);
            breadcrumb("measuring the gap beside the contact");
            (Some(contact), crate::perceive::gap_beside_contact(part, other))
        }
        _ => (None, None),
    };
    let seat = match (&common, verdict) {
        (Some(common), "interfering") if seated => {
            breadcrumb("reading a press fit off the overlap");
            crate::press_fit::seat(part, other, common)
        }
        _ => None,
    };
    let report = crate::protocol::FitReport {
        verdict: verdict.to_owned(),
        interference_mm3: interference,
        clearance_mm: clearance,
        closest_mm: closest,
        depth_mm,
        deepest_mm,
        contact_mm2: contact.map(|(area, _, _)| area),
        contact_patches: contact.map(|(_, patches, _)| patches),
        contact_center_mm: contact.map(|(_, _, centre)| centre.to_array()),
        gap_mm: gap.map(|(mm, _, _)| mm),
        gap_at_mm: gap.map(|(_, on_part, on_other)| [on_part.to_array(), on_other.to_array()]),
        part_bounds: [[0.0; 3]; 2],
        reference_bounds: [[0.0; 3]; 2],
    };
    Ok((report, seat))
}

