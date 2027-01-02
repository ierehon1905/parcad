//! A hole helper's cutter that only scratched the face it was put on.
//! docs/DEV_GOTCHAS.md, "A hole cutter that runs out of the part still cuts".

use super::*;
use opencascade::primitives::PointState;
use parcad_core::graph::ThreadForm;
use parcad_core::section::SectionEntry;

/// How far off a face the points and the cutter of this check are taken, mm: nearer, a face
/// drawn to touch reads as met.
const OFF_FACE_MM: f64 = 1e-3;
/// Points round a ring.
const ROUND: usize = 12;
/// Rings along the hole that was meant.
const ALONG: usize = 8;
/// Scrapes one refusal spells out.
const LISTED: usize = 6;

/// A round tapering solid, from `bottom` to `top` along Z: what a helper's cutter is made of.
struct Taper {
    bottom: f64,
    top: f64,
    at_bottom: f64,
    at_top: f64,
    /// How far a thread's teeth reach past it.
    teeth: f64,
}

impl Taper {
    fn of(op: &Op) -> Option<Self> {
        match op {
            Op::Cylinder { r, h } => Some(Self { bottom: -h / 2.0, top: h / 2.0, at_bottom: *r, at_top: *r, teeth: 0.0 }),
            Op::Revolve { profile } => {
                let corners: Option<Vec<[f64; 2]>> =
                    profile.iter().map(|entry| if let SectionEntry::Point(p) = entry { Some(*p) } else { None }).collect();
                let corners = corners?;
                let bottom = corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
                let top = corners.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
                let widest_at = |z: f64| corners.iter().filter(|p| p[1] == z).map(|p| p[0]).fold(0.0, f64::max);
                // A corner between the two ends is a shape no helper draws.
                corners
                    .iter()
                    .all(|p| p[1] == bottom || p[1] == top)
                    .then(|| Self { bottom, top, at_bottom: widest_at(bottom), at_top: widest_at(top), teeth: 0.0 })
            }
            Op::Thread { diameter, pitch, from, to, hand, shift, .. } => {
                let form = ThreadForm { diameter: *diameter, pitch: *pitch, shift: *shift, hand: *hand };
                let (minor, major) = (form.minor_radius(), form.major_radius());
                Some(Self { bottom: *from, top: *to, at_bottom: minor, at_top: minor, teeth: major - minor })
            }
            _ => None,
        }
    }

    fn radius(&self, z: f64) -> f64 {
        self.at_bottom + (self.at_top - self.at_bottom) * (z - self.bottom) / (self.top - self.bottom)
    }
}

/// A helper's cutter where a cut holds it.
struct HoleCut<'a> {
    call: &'a str,
    solid: Taper,
    /// Where along its own Z the cutter meets the face it enters; above it is only overshoot.
    face: f64,
    /// The cutter's own axes, z out of the hole.
    frame: KernelAnchor,
}

impl HoleCut<'_> {
    fn point(&self, x: f64, y: f64, z: f64) -> DVec3 {
        self.frame.origin + self.frame.x * x + self.frame.y * y + self.frame.z * z
    }

    fn ring(&self, radius: f64, z: f64) -> impl Iterator<Item = DVec3> + '_ {
        (0..ROUND).map(move |i| {
            let (sin, cos) = (std::f64::consts::TAU * i as f64 / ROUND as f64).sin_cos();
            self.point(radius * cos, radius * sin, z)
        })
    }

    /// The rim of the overshoot's end, just inside the cutter and just past it.
    fn rim(&self) -> Vec<DVec3> {
        let radius = self.solid.at_top - OFF_FACE_MM;
        self.ring(radius, self.solid.top - OFF_FACE_MM).chain(self.ring(radius, self.solid.top + OFF_FACE_MM)).collect()
    }

    /// What the cutter takes below the face it enters, or a little more: a plain cylinder.
    fn below(&self) -> Shape {
        let scale = self.frame.z.length();
        let radius = self.solid.radius(self.face) + self.solid.teeth - OFF_FACE_MM;
        let length = self.face - self.solid.bottom - OFF_FACE_MM;
        let upright = AdHocShape::make_cylinder(DVec3::ZERO, radius * scale, length * scale).0;
        let turn = DMat3::from_quat(glam::DQuat::from_rotation_arc(DVec3::Z, self.frame.z / scale));
        apply_rigid(upright, turn, self.point(0.0, 0.0, self.solid.bottom))
    }

    /// Points of the hole this cutter makes once it is turned over on its face.
    fn turned_over(&self) -> Vec<DVec3> {
        let depth = self.face - self.solid.bottom;
        (0..ALONG)
            .flat_map(|i| {
                let down = depth * (i as f64 + 0.5) / ALONG as f64;
                let radius = (self.solid.radius(self.face - down) - OFF_FACE_MM).max(0.0);
                self.ring(radius, self.face + down)
            })
            .collect()
    }

    /// Only the overshoot met `material`, and it stopped inside it.
    fn only_scraped(&self, material: &Shape) -> bool {
        let rim = material.classify_points(&self.rim(), CLASSIFY_TOLERANCE_MM);
        rim.into_iter().all(|state| state == PointState::Inside) && clear_of_material(&self.below(), material)
    }

    /// `result` still holds material where the hole was meant, and none of `later` takes it.
    fn hole_is_missing(&self, result: &Shape, later: &[Shape]) -> bool {
        let mut left = self.turned_over();
        let states = result.classify_points(&left, CLASSIFY_TOLERANCE_MM);
        let mut held = states.into_iter().map(|state| state == PointState::Inside);
        left.retain(|_| held.next().unwrap_or(false));
        for tool in later {
            let states = tool.classify_points(&left, CLASSIFY_TOLERANCE_MM);
            let mut outside = states.into_iter().map(|state| state == PointState::Outside);
            left.retain(|_| outside.next().unwrap_or(false));
        }
        !left.is_empty()
    }

    fn cuts_towards(&self) -> String {
        let way = -self.frame.z.normalize();
        for (axis, name) in [(DVec3::X, "x"), (DVec3::Y, "y"), (DVec3::Z, "z")] {
            let along = way.dot(axis);
            if along.abs() > 1.0 - 1e-9 {
                return format!("{}{name}", if along > 0.0 { "+" } else { "-" });
            }
        }
        format!("[{:.2}, {:.2}, {:.2}]", way.x, way.y, way.z)
    }
}

fn moved<'a>(mut cuts: Vec<HoleCut<'a>>, place: impl Fn(KernelAnchor) -> KernelAnchor) -> Vec<HoleCut<'a>> {
    for cut in &mut cuts {
        cut.frame = place(cut.frame);
    }
    cuts
}

/// The helpers' cutters under `id`, placed in that node's own coordinates. One under an op that
/// reshapes what it holds is left out: where its face went is not known.
fn hole_cuts(doc: &Doc, id: NodeId) -> Result<Vec<HoleCut<'_>>> {
    let node = doc.node(id)?;
    if let Some(mark) = &node.hole_cutter {
        return Ok(Taper::of(&node.op)
            .map(|solid| HoleCut { call: &mark.call, face: solid.top - mark.overshoot, solid, frame: KernelAnchor::IDENTITY })
            .into_iter()
            .collect());
    }
    Ok(match &node.op {
        Op::Translate { child, by } => moved(hole_cuts(doc, *child)?, |frame| frame.translated(v(*by))),
        Op::Rotate { child, axis, degrees } => {
            let turn = DMat3::from_axis_angle(v(*axis).normalize(), degrees.to_radians());
            moved(hole_cuts(doc, *child)?, |frame| frame.transformed_rigid(turn, DVec3::ZERO))
        }
        Op::Mirror { child, normal } => moved(hole_cuts(doc, *child)?, |frame| frame.mirrored(v(*normal).normalize(), DVec3::ZERO)),
        // Stretched unevenly it is no longer round, which every measurement here takes it to be.
        Op::Scale { by, .. } if by.x != by.y || by.y != by.z => Vec::new(),
        Op::Scale { child, by } => moved(hole_cuts(doc, *child)?, |frame| frame.scaled(v(*by), DVec3::ZERO)),
        Op::Place { child, target, anchor } => {
            let cuts = hole_cuts(doc, *child)?;
            if cuts.is_empty() {
                return Ok(cuts);
            }
            let (turn, shift) = place_rigid_for_node(doc, id, *child, target, anchor)?;
            moved(cuts, |frame| frame.transformed_rigid(turn, shift))
        }
        Op::DefineAnchor { child, .. } => hole_cuts(doc, *child)?,
        Op::Union { children, blend } if *blend == 0.0 => {
            let mut cuts = Vec::new();
            for &child in children {
                cuts.extend(hole_cuts(doc, child)?);
            }
            cuts
        }
        _ => Vec::new(),
    })
}

thread_local! {
    /// Set while later cutters are built: one that leads back to this cut is then refused, not followed for ever.
    static LOOKING_LATER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The cutters taken from node `id`, built at `offset`, after it, each where `id`'s material stands,
/// and the cuts that take them. `None` where that cannot be told: a cut made once the part was
/// turned or reshaped.
fn cutters_after(doc: &Doc, id: NodeId, offset: DVec3) -> Option<(Vec<Shape>, Vec<NodeId>)> {
    if LOOKING_LATER.replace(true) {
        return Some(Default::default());
    }
    push_measured_frame();
    let found = without_reuse(|| collect_cutters_after(doc, id, offset));
    pop_measured_frame();
    LOOKING_LATER.set(false);
    found
}

fn collect_cutters_after(doc: &Doc, id: NodeId, offset: DVec3) -> Option<(Vec<Shape>, Vec<NodeId>)> {
    let mut shapes = Vec::new();
    let mut cuts = Vec::new();
    let mut reached = vec![(id, Some(offset))];
    let mut next = 0;
    while let Some(&(at, offset)) = reached.get(next) {
        next += 1;
        for parent in 0..doc.nodes.len() {
            if !doc.children_of(parent).ok()?.contains(&at) {
                continue;
            }
            let above = match &doc.node(parent).ok()?.op {
                Op::Difference { base, .. } if *base != at => continue,
                Op::Difference { tools, .. } => {
                    for &tool in tools {
                        shapes.push(build_node(doc, tool, offset?).ok()?.shape);
                    }
                    cuts.push(parent);
                    offset
                }
                Op::Bodies { .. } => continue,
                Op::Translate { by, .. } => offset.map(|offset| offset - v(*by)),
                Op::Union { .. } | Op::Intersection { .. } | Op::Fillet { .. } | Op::Chamfer { .. } | Op::DefineAnchor { .. } => offset,
                _ => None,
            };
            if !reached.contains(&(parent, above)) {
                reached.push((parent, above));
            }
        }
    }
    Some((shapes, cuts))
}

/// Note that cut `id` stands only because of the nodes `by`: see [`Reuse::excused_from_outside`].
fn excuse(id: NodeId, by: Vec<NodeId>) {
    REUSE.with(|slot| {
        if let Some(reuse) = slot.borrow_mut().as_mut() {
            reuse.excused.push((id, by));
        }
    });
}

/// Refuse a cut where a hole helper's cutter runs out of the part, so that the overshoot above
/// its own face is all that met `material` and the hole it is for is neither in `result` nor made by a later cut.
pub(in crate::backend) fn require_holes_cut(
    doc: &Doc,
    id: NodeId,
    which: &str,
    tools: &[NodeId],
    offset: DVec3,
    material: &Shape,
    result: &Shape,
) -> Result<()> {
    let mut cuts = Vec::new();
    for &tool in tools {
        cuts.extend(hole_cuts(doc, tool)?);
    }
    if cuts.is_empty() {
        return Ok(());
    }
    let cuts = moved(cuts, |frame| frame.translated(offset));
    // A cutter put on properly ends in the air, so one point of each settles nearly all of them.
    let ends: Vec<DVec3> = cuts.iter().map(|cut| cut.point(cut.solid.at_top - OFF_FACE_MM, 0.0, cut.solid.top + OFF_FACE_MM)).collect();
    let mut scraped: Vec<&HoleCut> = cuts
        .iter()
        .zip(material.classify_points(&ends, CLASSIFY_TOLERANCE_MM))
        .filter(|(cut, end)| *end == PointState::Inside && cut.only_scraped(material) && cut.hole_is_missing(result, &[]))
        .map(|(cut, _)| cut)
        .collect();
    if scraped.is_empty() {
        return Ok(());
    }
    let Some((later, by)) = cutters_after(doc, id, offset) else {
        excuse(id, vec![doc.root]);
        return Ok(());
    };
    scraped.retain(|cut| cut.hole_is_missing(result, &later));
    let Some(first) = scraped.first() else {
        excuse(id, by);
        return Ok(());
    };
    let mut places: Vec<String> = scraped
        .iter()
        .take(LISTED)
        .map(|cut| {
            let at = cut.point(0.0, 0.0, cut.face);
            format!("{} at [{:.2}, {:.2}, {:.2}]", cut.call, at.x, at.y, at.z)
        })
        .collect();
    if scraped.len() > LISTED {
        places.push(format!("{} more", scraped.len() - LISTED));
    }
    bail!(
        "{which}, and {} made a scrape where a hole was meant: from there the cutter runs towards {}, out of \
         the material, and only the {} mm it starts behind its own face met the part. A hole helper cuts towards \
         -z from z = 0, so on a face that looks the other way turn it over where it is made, before it is placed: \
         {}.rotate(\"x\", 180).at(...). If it was meant to come in from the opposite face, place it there; if this \
         body needs no hole there, leave it out of this cut",
        places.join(", "),
        first.cuts_towards(),
        ((first.solid.top - first.face) * first.frame.z.length() * 1e3).round() / 1e3,
        first.call,
    );
}
