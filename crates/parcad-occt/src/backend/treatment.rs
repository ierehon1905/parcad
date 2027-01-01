use super::*;

/// The second leg of an unequal chamfer, as the kernel takes it.
#[derive(Clone, Copy)]
pub(in crate::backend) struct UnequalLegs {
    pub(in crate::backend) second: SecondLeg,
    /// The distance `second` was written beside, which a probe scales it from.
    pub(in crate::backend) distance: f64,
}

/// How far a measured leg may lie from the one asked for. OpenCASCADE's
/// blend walk is held to 1e-4 mm; two planes come out exact.
pub(in crate::backend) const LEG_TOLERANCE_MM: f64 = 1.0e-3;
pub(in crate::backend) const LEG_TOLERANCE_DEG: f64 = 0.01;

impl UnequalLegs {
    pub(in crate::backend) fn of(legs: &ChamferLegs, distance: f64) -> Self {
        let second = match (legs.other, legs.angle) {
            (Some(other), _) => SecondLeg::Distance(other),
            (None, angle) => SecondLeg::AngleDeg(angle.unwrap_or(45.0)),
        };
        Self { second, distance }
    }

    /// The same bevel, scaled to a first leg of `size`.
    pub(in crate::backend) fn at(self, size: f64) -> SecondLeg {
        match self.second {
            SecondLeg::Distance(other) => SecondLeg::Distance(other * size / self.distance),
            angle => angle,
        }
    }

    /// The leg across the edge for a first leg of `size`, where the two
    /// faces turn `turn_deg` from one another: by the law of sines for an
    /// angle, and without bound where a bevel at that angle never meets the
    /// other face.
    pub(in crate::backend) fn across(self, size: f64, turn_deg: f64) -> f64 {
        match self.at(size) {
            SecondLeg::Distance(other) => other,
            SecondLeg::AngleDeg(angle) if angle < turn_deg => {
                size * angle.to_radians().sin() / (turn_deg - angle).to_radians().sin()
            }
            SecondLeg::AngleDeg(_) => f64::INFINITY,
        }
    }

    /// What was built at a first leg of `size`, when it is not what was
    /// asked: the first edge whose measured legs differ, in a clause.
    pub(in crate::backend) fn fault(self, size: f64, measured: &[MeasuredLegs]) -> Option<String> {
        if measured.iter().all(|legs| legs.on.is_none()) {
            return Some(
                "no edge of the result lies between a bevel and the face its distance was to lie on, so \
                 the legs built cannot be measured"
                    .to_owned(),
            );
        }
        measured.iter().find_map(|legs| {
            let at = format!("({:.2}, {:.2}, {:.2})", legs.at.x, legs.at.y, legs.at.z);
            let off = |got: f64, want: f64| (got - want).abs() > LEG_TOLERANCE_MM;
            match (self.at(size), legs.on, legs.across, legs.angle_deg) {
                (SecondLeg::Distance(other), Some(on), Some(across), _) if off(on, size) || off(across, other) => Some(format!(
                    "the bevel built on the edge at {at} measures {on:.4} mm on that face and {across:.4} mm \
                     across the edge, where {size} and {other} were asked"
                )),
                (SecondLeg::Distance(_), Some(on), None, _) | (SecondLeg::AngleDeg(_), Some(on), _, None) if off(on, size) => Some(format!(
                    "the bevel built on the edge at {at} measures {on:.4} mm on that face, where {size} was asked"
                )),
                (SecondLeg::AngleDeg(angle), Some(on), _, Some(built)) if off(on, size) || (built - angle).abs() > LEG_TOLERANCE_DEG => Some(format!(
                    "the bevel built on the edge at {at} measures {on:.4} mm on that face at {built:.3}° to it, \
                     where {size} mm at {angle}° were asked"
                )),
                _ => None,
            }
        })
    }
}

/// One treated edge's bevel as built: how far from the edge it meets each of
/// the edge's two faces, and the angle it makes with the first.
#[derive(Debug)]
pub(in crate::backend) struct MeasuredLegs {
    /// The middle of the edge.
    pub(in crate::backend) at: DVec3,
    /// On the face the distance was to lie on; `None` where the bevel shares no edge with it.
    pub(in crate::backend) on: Option<f64>,
    pub(in crate::backend) across: Option<f64>,
    pub(in crate::backend) angle_deg: Option<f64>,
}

/// The selected edges of an unequal chamfer, each with the face its distance
/// lies on and the face across it.
pub(in crate::backend) struct ChamferSides {
    pub(in crate::backend) sides: Vec<(Edge, Face, Face)>,
}

impl ChamferSides {
    /// Each edge's two faces, told apart by `legs.face`: exactly one of them
    /// must be the face it names, or the chamfer is refused in `what`'s words.
    pub(in crate::backend) fn resolve(
        doc: &Doc,
        solid: &BuiltShape,
        edges: &[Edge],
        legs: &ChamferLegs,
        what: &str,
    ) -> Result<Self> {
        let tags = match &legs.face {
            ChamferFace::Normal(_) => None,
            ChamferFace::Tagged { on } => {
                let (by_face, live) = solid.lineage.makers.face_tags_by_index(doc, &solid.shape);
                if !live.contains(on) {
                    let known: Vec<&str> = live.iter().map(String::as_str).collect();
                    bail!(
                        "{what}, and no face here carries the tag {on:?}. A tag names the faces of the node \
                         it is on; they survive booleans, fillets, chamfers, shells (outer faces) and rigid motions, \
                         not an offset. Tags with faces at this point: {}. Name one of them, or \
                         the face by its outward normal: face: \"-z\"",
                        if known.is_empty() { "none".to_owned() } else { known.join(", ") }
                    );
                }
                Some(by_face)
            }
        };
        let named = |side: &AdjacentFaceInfo| match &legs.face {
            ChamferFace::Normal(direction) => side.normal.dot(axis_direction_vector(*direction)) >= PARALLEL_TOLERANCE,
            ChamferFace::Tagged { on } => tags
                .as_ref()
                .and_then(|tags| tags.get(side.face))
                .is_some_and(|names| names.iter().any(|name| name == on)),
        };
        // Rounded first, so a normal along an axis reads 0.00 and never -0.00.
        let facing = |side: &AdjacentFaceInfo| {
            let n = ((side.normal * 100.0).round() + DVec3::ZERO) / 100.0;
            format!("({:.2}, {:.2}, {:.2})", n.x, n.y, n.z)
        };
        let face = legs.face.written();
        let by_edge = solid.shape.edge_face_map();
        let mut sides = Vec::with_capacity(edges.len());
        for edge in edges {
            let middle = edge.curve_info().map_or_else(|| edge.middle().0, |c| c.midpoint);
            let at = format!("({:.2}, {:.2}, {:.2})", middle.x, middle.y, middle.z);
            let between: Vec<AdjacentFaceInfo> = by_edge
                .adjacent_faces(edge)
                .into_iter()
                .map(AdjacentFaceInfo::from)
                .collect();
            let [a, b] = match between.as_slice() {
                [a, b] if a.face != b.face => [a, b],
                _ => bail!("{what}, and the edge at {at} does not lie between two faces, so it has no face for the distance to lie on. Select edges where two faces meet"),
            };
            let (on, across) = match (named(a), named(b)) {
                (true, false) => (a, b),
                (false, true) => (b, a),
                (false, false) => match &legs.face {
                    ChamferFace::Normal(_) => bail!(
                        "{what}, and the edge at {at} has no face facing {face}: its two faces face {} and {} there. \
                         `face` names the one of an edge's two faces the distance lies on, so every selected \
                         edge must have it. Select only that face's edges, .edges({{ adjacentTo: {{ faceNormal: {face} }} }}), \
                         or chamfer the other edges in a call of their own",
                        facing(a),
                        facing(b),
                    ),
                    ChamferFace::Tagged { on } => bail!(
                        "{what}, and neither face of the edge at {at} carries the tag {on:?}. `face` names the \
                         one of an edge's two faces the distance lies on, so every selected edge must have it. \
                         Select only that feature's edges, .edges({{ on: {on:?} }}), or name the face by its \
                         outward normal: face: \"-z\""
                    ),
                },
                (true, true) => bail!(
                    "{what}, and both faces of the edge at {at} are face: {face}, so the distance could \
                     lie on either. Name the one it lies on by its outward normal, face: \"-z\", or tag \
                     only the feature that face belongs to"
                ),
            };
            if let Some(angle) = legs.angle {
                let turn = on.normal.dot(across.normal).clamp(-1.0, 1.0).acos().to_degrees();
                if angle >= turn - LEG_TOLERANCE_DEG {
                    bail!(
                        "{what}, and the two faces of the edge at {at} turn {turn:.2}° from one another, so a \
                         bevel at {angle}° to the first never meets the second. Give an angle below {turn:.2}°, \
                         or the second leg as a distance: other: <mm>"
                    );
                }
            }
            sides.push((edge.clone(), by_edge.face(on.face), by_edge.face(across.face)));
        }
        Ok(Self { sides })
    }

    pub(in crate::backend) fn pairs(&self) -> Vec<(Edge, Face)> {
        self.sides.iter().map(|(edge, on, _)| (edge.clone(), on.clone())).collect()
    }

    /// Both legs of every edge's bevel, read off the result: the least
    /// distance from the edge to the rail the bevel shares with what each of
    /// its two faces became. The least, because past a reflex corner a rail
    /// runs on beyond the end of its edge. The angle is between the two
    /// faces as `result` holds them: a history hands a face back without
    /// the side the solid wears it on.
    pub(in crate::backend) fn measured(&self, treatment: &mut Treatment, result: &Shape) -> Vec<MeasuredLegs> {
        let placed: Vec<Face> = result.faces().collect();
        let as_placed: HashMap<Identity, &Face> = placed.iter().map(|face| (face.identity(), face)).collect();
        let outward = |face: &Face, at: DVec3| as_placed.get(&face.identity())?.normal_at(at).try_normalize();
        let bevels: Vec<Vec<Face>> = treatment
            .generated
            .iter()
            .map(|(_, made)| made.iter().flat_map(|shape| shape.faces()).collect())
            .collect();
        self.sides
            .iter()
            .zip(bevels)
            .map(|((edge, on, across), bevels)| {
                let line = Shape::from(edge.clone());
                let bevel_edges: Vec<Vec<Edge>> = bevels.iter().map(|b| b.edges().collect()).collect();
                let bevel_ids: Vec<HashSet<Identity<'_>>> = bevel_edges
                    .iter()
                    .map(|edges| edges.iter().map(Edge::identity).collect())
                    .collect();
                let mut leg = |face: &Face| {
                    let mut least: Option<(f64, DVec3, Face, usize)> = None;
                    for image in treatment.modified_face(face) {
                        for rail in image.edges() {
                            let Some(bevel) = bevel_ids.iter().position(|ids| ids.contains(&rail.identity())) else { continue };
                            for point in rail.approximation_segments().chain([rail.middle().0]) {
                                let Some((gap, _)) = line.distance_to_point(point) else { continue };
                                if least.as_ref().is_none_or(|(best, ..)| gap < *best) {
                                    least = Some((gap, point, image.clone(), bevel));
                                }
                            }
                        }
                    }
                    least
                };
                let on = leg(on);
                let across = leg(across).map(|(gap, ..)| gap);
                let angle_deg = on.as_ref().and_then(|(_, point, image, bevel)| {
                    let (flat, slope) = (outward(image, *point)?, outward(&bevels[*bevel], *point)?);
                    Some(flat.dot(slope).clamp(-1.0, 1.0).acos().to_degrees())
                });
                MeasuredLegs { at: edge.middle().0, on: on.map(|(gap, ..)| gap), across, angle_deg }
            })
            .collect()
    }
}

/// A fillet or a chamfer, with the words its refusals use.
#[derive(Clone, Copy)]
pub(in crate::backend) enum TreatmentKind<'a> {
    Fillet(f64, BlendContinuity),
    /// The distance, and for unequal legs the face it lies on and the second leg.
    Chamfer(f64, Option<&'a ChamferLegs>),
}

impl TreatmentKind<'_> {
    pub(in crate::backend) fn size(self) -> f64 {
        match self {
            Self::Fillet(r, _) | Self::Chamfer(r, _) => r,
        }
    }

    /// The size as a refusal quotes it: `1.2 mm`, or with unequal legs the
    /// options that give the second one too.
    pub(in crate::backend) fn amount(self) -> String {
        match self {
            Self::Chamfer(distance, Some(legs)) => format!("{distance} mm {}", legs.written()),
            _ => format!("{} mm", self.size()),
        }
    }

    /// The longer leg at an edge whose faces turn `angle_deg` from one another.
    pub(in crate::backend) fn longest_leg(self, angle_deg: f64) -> f64 {
        match self {
            Self::Chamfer(distance, Some(legs)) => distance.max(UnequalLegs::of(legs, distance).across(distance, angle_deg)),
            Self::Fillet(radius, BlendContinuity::Curvature { reach }) => radius * reach,
            _ => self.size(),
        }
    }

    /// What a refusal that names a size that builds tells the reader to write.
    pub(in crate::backend) fn reduce(self) -> String {
        match self {
            Self::Chamfer(_, Some(ChamferLegs { other: Some(_), .. })) => {
                "reduce the chamfer's distance to that, and `other` in the same proportion".to_owned()
            }
            Self::Chamfer(_, Some(_)) => "reduce the chamfer's distance to that".to_owned(),
            _ => format!("reduce the {} to that", self.thing()),
        }
    }

    /// How much wall a smooth takes, which is more than the radius it was given; nothing for the rest.
    fn room(self, shape: &Shape, edges: &[Edge]) -> String {
        let Self::Fillet(radius, BlendContinuity::Curvature { reach }) = self else {
            return String::new();
        };
        let Some(turn) = widest_turn(shape, edges) else {
            return String::new();
        };
        let start = radius * reach * (turn.to_radians() / 2.0).tan();
        format!(
            " A smooth eases in over more wall than a fillet: smooth({radius}) starts {start:.2} mm from a {inside:.0}° edge \
             on each of its flat faces, so each needs that much, and twice it where both its sides are smoothed.",
            inside = 180.0 - turn
        )
    }

    pub(in crate::backend) fn chamfer(self) -> bool {
        matches!(self, Self::Chamfer(..))
    }

    pub(in crate::backend) fn thing(self) -> &'static str {
        match self {
            Self::Chamfer(..) => "chamfer",
            Self::Fillet(_, BlendContinuity::Curvature { .. }) => "smooth",
            Self::Fillet(_, BlendContinuity::Tangent) => "fillet",
        }
    }

    pub(in crate::backend) fn verb(self) -> &'static str {
        match self {
            Self::Chamfer(..) => "chamfers",
            Self::Fillet(_, BlendContinuity::Curvature { .. }) => "smooths",
            Self::Fillet(_, BlendContinuity::Tangent) => "fillets",
        }
    }

    pub(in crate::backend) fn noun(self) -> &'static str {
        if self.chamfer() { "distance" } else { "radius" }
    }

    pub(in crate::backend) fn slip_reason(self) -> &'static str {
        if self.chamfer() {
            "A chamfer only cuts material away, so this result is wrong rather than merely \
             surprising. The distance is too large for the material along those edges — reduce \
             it, or select fewer edges."
        } else {
            "A fillet can only remove material at a convex edge or fill a concave one, so this \
             result is wrong rather than merely surprising. The radius is too large for the \
             material along those edges — reduce it, or select fewer edges."
        }
    }

    pub(in crate::backend) fn crossing_reason(self) -> &'static str {
        if self.chamfer() {
            "A chamfer this size cuts past the material behind the edge — through a wall or \
             floor thinner than the distance — or into a neighbouring face. Reduce it, or \
             select fewer edges."
        } else if matches!(self, Self::Fillet(_, BlendContinuity::Curvature { .. })) {
            "A smooth this size reaches past the material behind the edge — a wall or floor \
             thinner than where it starts, which is further out than its radius — or into a \
             neighbouring face or blend. Reduce the radius, or select fewer edges."
        } else {
            "A fillet this size reaches past the material behind the edge — a wall or floor \
             thinner than the radius — or into a neighbouring face or fillet. Reduce it, or \
             select fewer edges."
        }
    }
}

/// Treat `selected` on `solid`, held to the gates every treatment passes: it
/// builds, it stays inside the solid it started from, and no face it made
/// runs into another. The lineage follows the treatment and `tag` names the
/// result.
pub(in crate::backend) fn apply_treatment(
    doc: &Doc,
    tag: Option<&str>,
    id: NodeId,
    label: &str,
    kind: TreatmentKind<'_>,
    mut solid: BuiltShape,
    selected: &ResolvedEdgeTarget,
) -> Result<BuiltShape> {
    let count = selected.report.edges;
    let size = kind.size();
    let amount = kind.amount();
    let (thing, verb, noun) = (kind.thing(), kind.verb(), kind.noun());
    let before = bbox(&solid.shape);
    let stage = format!("{thing} at node {id}");
    // A cheap handle clone: probes on a failure need the pre-treatment
    // shape, and success replaces `solid.shape` in place.
    let input = solid.shape.clone();
    let unequal = match kind {
        TreatmentKind::Chamfer(distance, Some(legs)) => Some((
            ChamferSides::resolve(doc, &solid, &selected.edges, legs, &format!("node {id} ({label}) {verb} {count} edge(s) by {amount}"))?,
            UnequalLegs::of(legs, distance),
        )),
        _ => None,
    };
    let treat = match (kind, &unequal) {
        (_, Some((sides, legs))) => Treat::Unequal(sides, *legs),
        (TreatmentKind::Fillet(_, continuity), None) => Treat::Fillet(continuity),
        (TreatmentKind::Chamfer(..), None) => Treat::Chamfer,
    };
    let built = match treat {
        Treat::Unequal(sides, legs) => solid.shape.chamfer_edges_unequal_with_history(size, legs.at(size), &sides.pairs()),
        Treat::Chamfer => solid.shape.chamfer_edges_with_history(size, &selected.edges),
        Treat::Fillet(continuity) => solid.shape.fillet_edges_with_history(size, &selected.edges, continuity),
    };
    let mut treatment = match built {
        Ok(treatment) => treatment,
        Err(reason) => bail!(
            "node {id} ({label}) {verb} {count} edge(s) by {amount}, and \
             OpenCASCADE could not build it ({reason}).{room}{measured}{listing}\n\
             inspect_treatment_target with node: {id} lists every edge this {thing} \
             would act on, without rebuilding.",
            room = kind.room(&input, &selected.edges),
            measured = repair_sentence(
                &probe_below(&input, &selected.edges, size, treat, before, &stage),
                "these edges",
                noun,
                &format!("{}, or select fewer edges", kind.reduce()),
            ),
            listing = selection_listing(&input, &selected.edges),
        ),
    };

    let slip = growth_slip(before, bbox(&solid.shape));
    if slip > SLIP_TOLERANCE_MM {
        bail!(
            "node {id} ({label}) {verb} {count} edge(s) by {amount}, and the \
             kernel returned a shape reaching {slip:.2} mm outside the solid it \
             started from. {}{}{measured}",
            kind.slip_reason(),
            kind.room(&input, &selected.edges),
            measured = repair_sentence(
                &probe_below(&input, &selected.edges, size, treat, before, &stage),
                "these edges",
                noun,
                &kind.reduce(),
            ),
        );
    }
    if let Some(crossing) = self_crossing(&solid.shape, Some(&treatment.input())) {
        bail!(
            "node {id} ({label}) {verb} {count} edge(s) by {amount}, and {crossing}. {}{}{measured}",
            kind.crossing_reason(),
            kind.room(&input, &selected.edges),
            measured = repair_sentence(
                &probe_below(&input, &selected.edges, size, treat, before, &stage),
                "these edges",
                noun,
                &kind.reduce(),
            ),
        );
    }
    if let Some((sides, legs)) = &unequal {
        let measured = sides.measured(&mut treatment, &solid.shape);
        breadcrumb(&format!("chamfer node {id} ({label}): legs measured on the result, {measured:?}"));
        if let Some(fault) = legs.fault(size, &measured) {
            bail!(
"node {id} ({label}) {verb} {count} edge(s) by {amount}, and {fault}. The cause known: \
                 OpenCASCADE runs one bevel along a chain of edges that meet without a corner and gives \
                 the whole chain the legs of the first edge it was handed, so an edge whose named face \
                 lies on the other side of the chain comes out swapped. Select edges whose `face` is on \
                 one side of the chain, or chamfer the others in a call of their own."
            );
        }
    }
    if let TreatmentKind::Fillet(radius, BlendContinuity::Curvature { .. }) = kind {
        let join = treatment.join_continuity();
        breadcrumb(&format!(
            "smooth node {id} ({label}): {} rail(s), {:.2e}° between normals, curvature step {:.2e}/mm",
            join.rails, join.angle_deg, join.curvature_jump_per_mm
        ));
        if join.rails == 0 {
            bail!(
                "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and the kernel's \
                 history names no edge where a blend meets the face it was rolled on, so \
                 whether it is curvature-continuous cannot be measured. This is a kernel \
                 defect; fillet() these edges, and please report the script."
            );
        }
        if join.angle_deg > SMOOTH_TANGENT_TOLERANCE_DEG {
            bail!(
                "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and the blend \
                 built is not even tangent to the faces it joins: their normals differ by \
                 {:.3}° at worst along its {} rail(s). Reduce the radius, or select fewer edges.",
                join.angle_deg, join.rails
            );
        }
        let allowed = SMOOTH_CURVATURE_TOLERANCE / radius;
        if join.curvature_jump_per_mm > allowed {
            bail!(
                "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and the blend \
                 built is not curvature-continuous: its curvature steps by {:.3e}/mm where \
                 it meets the part, {:.1}% of the 1/R = {:.4}/mm a fillet would step by, \
                 measured along {} rail(s). A smooth() is held to {:.0e}/mm here. Reduce the \
                 radius, or fillet() these edges.",
                join.curvature_jump_per_mm,
                100.0 * join.curvature_jump_per_mm * radius,
                1.0 / radius,
                join.rails,
                allowed
            );
        }
        record(Measured {
            curvature_jump_per_mm: Some(join.curvature_jump_per_mm),
            ..Measured::default()
        });
    }
    let lineage = std::mem::take(&mut solid.lineage).through_treatment(doc, &input, &mut treatment, &solid.shape, tag);
    solid.features.add_generated(
        id,
        treatment
            .generated
            .into_iter()
            .flat_map(|(_, made)| made)
            .collect(),
    );
    Ok(BuiltShape {
        shape: solid.shape,
        lineage,
        features: solid.features,
        collisions: solid.collisions,
        frame: solid.frame,
        anchors: solid.anchors,
        group: None,
    })
}

/// The chain of plain cuts `child` is, outermost first, and the node they
/// started from; `None` when `child` is not a cut. A blended cut stops the
/// chain: its blend runs on the seam the cut makes, which a treatment made
/// before it would change.
pub(in crate::backend) fn cuts_under(doc: &Doc, child: NodeId) -> Option<(NodeId, Vec<NodeId>)> {
    let mut chain = Vec::new();
    let mut at = child;
    while let Ok(node) = doc.node(at) {
        match &node.op {
            Op::Difference { base, tools, blend } if !tools.is_empty() && *blend == 0.0 => {
                chain.push(at);
                at = *base;
            }
            _ => break,
        }
    }
    (!chain.is_empty()).then_some((at, chain))
}

/// How far from an edge a treatment of `size` can reach, along the faces
/// that meet there at the turn `angle_deg` between their normals: the
/// rolling ball's centre sits size / sin(φ/2) from the edge for the dihedral
/// φ, and nothing it makes is further than `size` from the centre. A
/// chamfer's face lies inside the same bound, and so does a smooth blend's
/// for the larger ball it rolls.
pub(in crate::backend) fn treatment_reach(size: f64, angle_deg: f64) -> f64 {
    let dihedral = (180.0 - angle_deg).clamp(0.5, 180.0).to_radians();
    size * (1.0 + 1.0 / (dihedral / 2.0).sin())
}

/// A treatment whose stripe would run over a hole cut before it, built before
/// that cut, with the cut made again through it: the hole stays through, as
/// it would in any CAD system, where the kernel alone would roll the ball
/// along the hole's rim and roof it, or fail (docs/DEV_GOTCHAS.md, "A fillet
/// that runs over a hole").
///
/// Trigger conditions & Core v2 invariants (audited Phase 4B):
/// 1. Fires only on `EdgeTarget::Edges` directly above a chain of plain
///    (`blend == 0`) `Op::Difference` nodes; `cuts_under` stops at any
///    `Op::DefineAnchor`, `Op::Place`, blended cut, or other op so anchors
///    declared on or above the cut are never bypassed.
/// 2. Re-evaluates the exact Phase 2 `SelectorExpr` on `origin` (before the
///    cuts) and requires strict 1-to-1 geometric equivalence: every selected
///    edge's start, midpoint, and end must lie on a pre-cut edge within
///    `EDGE_MATCH_MM`, and every pre-cut edge must carry at least one selected
///    piece. Selectors naming a cut/cutter tag (`on`/`between`/`generatedBy`)
///    or selecting hole rims (`faces().edges()`) safely return `Ok(None)`.
/// 3. Fires only when at least one cutter comes within `treatment_reach` of a
///    pre-cut edge; otherwise returns `Ok(None)` and treats in place.
/// 4. Preserves `origin`'s `frame` and `KernelAnchors`, extends `FaceMakers`
///    in exact graph order (`made_by_faults == []`), and tracks `node.tag`
///    only on the treatment's generated edges (for `generatedBy`) while keeping
///    `solids_by_source` free of the post-cut tag during replayed cuts so
///    `cut_collisions` never misattributes material.
#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn treat_before_cuts(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    child: NodeId,
    kind: TreatmentKind<'_>,
    target: &EdgeTarget,
    selected: &ResolvedEdgeTarget,
    offset: DVec3,
) -> Result<Option<BuiltShape>> {
    let EdgeTarget::Edges { selector, .. } = target else {
        return Ok(None);
    };
    let Some((origin, chain)) = cuts_under(doc, child) else {
        return Ok(None);
    };
    let mut base = build_node(doc, origin, offset)?;
    if surfaces::require_solid(doc, id, label, kind.verb(), origin, &base).is_err() {
        return Ok(None);
    }
    let Ok(found) = select_edges(doc, &base.shape, selector, &base.lineage, id, label) else {
        return Ok(None);
    };
    let asked_smooth = compat::lower_edge_selector(selector)
        .is_ok_and(|expr| expr.asks_smooth());
    let found: Vec<SelectableEdge> = found
        .into_iter()
        .filter(|edge| asked_smooth || edge.dihedral != Some(Dihedral::Smooth))
        .collect();
    let pieces: Vec<(&Edge, f64)> = found
        .iter()
        .flat_map(|edge| edge.edges.iter().map(move |piece| (piece, treatment_reach(kind.longest_leg(edge.angle_deg), edge.angle_deg))))
        .collect();
    if pieces.is_empty() {
        return Ok(None);
    }
    // The same edges, before and after the cuts: every selected piece's start,
    // midpoint, and end lie on a piece found before them (preventing false
    // matches on perpendicular edges crossing at a midpoint), and every piece
    // found carries at least one selected piece.
    let on = |piece: &Edge, point: DVec3| {
        Shape::from(piece.clone())
            .distance_to_point(point)
            .is_some_and(|(gap, _)| gap <= EDGE_MATCH_MM)
    };
    let lies_along = |piece: &Edge, edge: &Edge| {
        on(piece, edge.middle().0) && on(piece, edge.start_point()) && on(piece, edge.end_point())
    };
    let covered: Vec<Vec<bool>> = pieces
        .iter()
        .map(|(piece, _)| selected.edges.iter().map(|edge| lies_along(piece, edge)).collect())
        .collect();
    let every_selected_on_one = (0..selected.edges.len()).all(|k| covered.iter().any(|row| row[k]));
    let every_found_carries_one = covered.iter().all(|row| row.iter().any(|&hit| hit));
    if !every_selected_on_one || !every_found_carries_one {
        return Ok(None);
    }
    let mut cuts: Vec<(NodeId, Vec<BuiltShape>)> = Vec::new();
    for &cut in chain.iter().rev() {
        let Op::Difference { tools, .. } = &doc.node(cut)?.op else {
            return Ok(None);
        };
        let cutters = tools.iter().map(|&t| build_node(doc, t, offset)).collect::<Result<Vec<_>>>()?;
        cuts.push((cut, cutters));
    }
    let within_reach = cuts.iter().any(|(_, cutters)| {
        cutters.iter().any(|cutter| {
            pieces.iter().any(|(piece, reach)| {
                cutter
                    .shape
                    .least_distance_to(&Shape::from((*piece).clone()))
                    .is_some_and(|(gap, _, _)| gap <= *reach)
            })
        })
    });
    if !within_reach {
        return Ok(None);
    }
    let order: Vec<NodeId> = cuts.iter().map(|(cut, _)| *cut).collect();
    breadcrumb(&format!(
        "{} node {id} ({label}): its stripe runs over the cut at node(s) {order:?}; built before them, and the cuts made again through it",
        kind.thing()
    ));
    // A chain reads in the graph's order, where these cuts lie under the treatment built before them.
    base.lineage.makers = base.lineage.makers.extended(&order);
    base.features = std::mem::take(&mut base.features).extended(&order);
    for (k, (_, cutters)) in cuts.iter_mut().enumerate() {
        for cutter in cutters {
            cutter.lineage.makers = cutter.lineage.makers.extended(&order[k..]);
            cutter.features = std::mem::take(&mut cutter.features).extended(&order[k..]);
        }
    }
    let mut report = selected.report.clone();
    report.before_cuts = order;
    base.features.add_resolved(report);
    let on_origin = ResolvedEdgeTarget {
        edges: pieces.iter().map(|(piece, _)| (*piece).clone()).collect(),
        vertices: Vec::new(),
        report: selected.report.clone(),
    };
    let prior_solid = node
        .tag
        .as_deref()
        .and_then(|tag| base.lineage.solids_by_source.get(tag).cloned());
    let mut acc = apply_treatment(doc, node.tag.as_deref(), id, label, kind, base, &on_origin)?;
    // Keep the post-cut treatment tag out of `solids_by_source` while replaying
    // earlier cuts so `cut_collisions` never blames a cut for removing material
    // from a treatment written after it. `by_source[tag]` stays intact and
    // evolves only the treatment's generated edges through the replayed cuts.
    if let Some(tag) = node.tag.as_deref() {
        match prior_solid {
            Some(solid) => {
                acc.lineage.solids_by_source.insert(tag.to_owned(), solid);
            }
            None => {
                acc.lineage.solids_by_source.remove(tag);
            }
        }
    }
    acc.lineage.makers = acc.lineage.makers.completed_by(id, &acc.shape);
    for (cut, cutters) in cuts {
        let cut_node_ref = doc.node(cut)?;
        let Op::Difference { base: cut_base, tools, blend } = &cut_node_ref.op else {
            unreachable!("cuts_under keeps only cuts");
        };
        let cut_label = cut_node_ref.tag.as_deref().unwrap_or("untagged");
        acc = cut_node(doc, cut, cut_label, cut_node_ref.tag.as_deref(), *cut_base, tools, *blend, acc, cutters)?;
    }
    if let Some(tag) = node.tag.as_deref() {
        acc.lineage.solids_by_source.insert(tag.to_owned(), acc.shape.clone());
    }
    Ok(Some(acc))
}

/// How far a treated edge's midpoint may sit from the edge it lay on before
/// the cuts, for the two to count as the same edge.
pub(in crate::backend) const EDGE_MATCH_MM: f64 = 1.0e-4;

