//! The holes a script's hole helpers sized, measured on the built part.
//!
//! A helper (`holeFor`, `holeDiameter`, `clearance`, `tapDrill`,
//! `counterbore`, `countersink`, `holeCoupon`) records what a hole is and the
//! primitives drawn as it, which the script's runner hands over beside the
//! graph ([`SizedHole`]). A hole is a wall one of those primitives made and a
//! cut took from its tool side, read off the faces' own provenance
//! (`FaceSummary::made_by`); its diameter is the wall's radius, never the
//! number asked for.
//!
//! docs/DEV_GOTCHAS.md, "A number does not say which call returned it".

use parcad_core::graph::{Doc, NodeId, Op, V3};
use parcad_occt::protocol::FaceSummary;
use parcad_occt::EdgeCurve;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{is_zero, round_mm};

/// How much smaller than drawn desktop printers have made holes, on the
/// diameter, mm (Popescu et al., Appl. Sci. 13(1):41, 2023).
const PRINTERS_MEASURED_SMALLER_MM: (f64, f64) = (0.12, 0.5);

/// The most a tested diameter may sit over the standard's before the reply
/// questions it: what `holeCoupon` goes to, past every printer measured and
/// every pilot published (`COUPON_ABOVE_MM` in `app/src/dsl.ts`). Under the
/// standard is the user's tighter fit, which `holeFits`' own bounds hold.
const FAR_FROM_STANDARD_MM: f64 = 0.6;

/// Two walls of one hole agree on their radius to this, mm.
const SAME_RADIUS_MM: f64 = 1e-6;

/// A measured diameter agrees with a drawn one to this, mm: a rim is read off
/// the part's mesh, whose points are on the exact circle to a few nanometres.
const SAME_DIAMETER_MM: f64 = 1e-4;

/// A hole whose axis leans further than this from the way up prints across
/// its layers, as a sideways hole does: cos 45°.
const UPRIGHT_COS: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// One hole a helper sized, written by `app/src/dsl.ts` and handed over
/// beside the graph: an older host neither sees nor needs it, since the
/// graph's diameters are already the calibrated ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SizedHole {
    /// Its size and kind, "M2 self-tap", with " sideways" when asked for a
    /// hole whose axis lies on the bed; two joined by "or" where their sizes
    /// are equal and which was meant could not be traced.
    pub hole: String,
    /// The standard's diameter for it, mm, and where that is from.
    pub nominal_mm: f64,
    pub standard: String,
    /// The diameter the helper returned, mm.
    pub drawn_mm: f64,
    pub from: HoleFrom,
    /// How a tested or written diameter was found, in the user's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<String>,
    /// The brief gives this hole a tested diameter of its own for lying on its side.
    #[serde(default)]
    pub sideways_fit: bool,
    /// The primitives drawn as this hole.
    #[serde(default)]
    pub nodes: Vec<NodeId>,
    /// The primitives whose radius is `drawn_mm`: a diameter passed as a radius.
    #[serde(default)]
    pub radius_nodes: Vec<NodeId>,
    /// Where it was first asked for, "bodies/key.js:66", when the runner knew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// Where a sized hole's diameter came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoleFrom {
    /// A diameter the user tested, `brief: { holeFits }`.
    #[serde(rename = "holeFits")]
    HoleFits,
    /// The standard's plus `holesPrintSmallerByMm`, as `drawHolesLarger` asks.
    #[serde(rename = "holesPrintSmallerByMm")]
    PrintsSmaller,
    /// The standard's, with nothing added.
    #[serde(rename = "uncalibrated")]
    Uncalibrated,
    /// Written out for one hole, `holeFor(…, { diameter, because })`.
    #[serde(rename = "written")]
    Written,
    /// One of a coupon's trial holes.
    #[serde(rename = "coupon")]
    Coupon,
}

/// One kind of hole the script sized, as the built part has it.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct HoleReport {
    /// What it is, "M2 self-tap", "M3 counterbore".
    pub hole: String,
    /// How many holes of the built part a cut made as it, one per axis line.
    pub count: usize,
    /// Their diameter, read off their walls; for a countersink its rim's.
    /// Absent when none was cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_mm: Option<f64>,
    /// The diameter the helper returned.
    pub drawn_mm: f64,
    /// The standard's diameter for it, and the standard it is from.
    pub nominal_mm: f64,
    pub standard: String,
    /// What the printer's calibration added: drawn less nominal.
    #[serde(skip_serializing_if = "is_nothing")]
    pub printer_mm: f64,
    /// Where that came from: "holeFits: coupon, 2026-12-14",
    /// "holesPrintSmallerByMm", "uncalibrated".
    pub from: String,
    /// The bodies they are in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<String>,
    /// How many of them lie on their side as their body prints, axis along
    /// the bed: a hole prints another size on its side than upright.
    #[serde(skip_serializing_if = "is_zero")]
    pub sideways: usize,
    /// What is wrong with them, or the one thing to know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A coupon row: each trial's drawn diameter and the one measured on its
    /// wall, which is the number engraved under it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trials: Vec<Trial>,
}

fn is_nothing(mm: &f64) -> bool {
    *mm == 0.0
}

/// One trial hole of a coupon row.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Trial {
    pub drawn_mm: f64,
    /// Absent when no hole was cut at it, or its rim could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_mm: Option<f64>,
}

/// The built part the holes are measured on.
pub struct Built<'a> {
    pub doc: &'a Doc,
    pub faces: &'a [FaceSummary],
    pub edges: &'a [EdgeCurve],
}

/// Each hole the script sized and a cut made, measured, and the one or two
/// sentences about calibration the reply carries beside them. A number that
/// went into no hole is not listed: a hole's size also spaces ribs, and a
/// part of several configurations asks for holes it does not build.
pub fn hole_reports(sized: &[SizedHole], built: &Built) -> (Vec<HoleReport>, Option<String>) {
    let mut reports: Vec<HoleReport> = Vec::new();
    for asked in sized.iter().filter(|asked| !(asked.nodes.is_empty() && asked.radius_nodes.is_empty())) {
        if asked.from != HoleFrom::Coupon {
            reports.extend(report(built, asked));
            continue;
        }
        let Some(one) = report(built, asked).into_iter().next() else { continue };
        let trial = Trial { drawn_mm: one.drawn_mm, measured_mm: one.measured_mm };
        let off = one.count == 0 || trial.measured_mm.is_some_and(|m| (m - trial.drawn_mm).abs() > SAME_DIAMETER_MM);
        let note = off.then(|| COUPON_OFF.to_string());
        match reports.last_mut().filter(|row| row.hole == one.hole && !row.trials.is_empty()) {
            Some(row) => {
                row.count += one.count;
                row.sideways += one.sideways;
                row.trials.push(trial);
                row.note = row.note.take().or(note);
            }
            None => reports.push(HoleReport { measured_mm: None, printer_mm: 0.0, note, trials: vec![trial], ..one }),
        }
    }
    let note = calibration_note(sized, &reports, built.doc);
    (reports, note)
}

/// A coupon trial whose wall is not the number engraved under it.
const COUPON_OFF: &str = "a trial is not cut at its drawn diameter, so its engraved number would mislead: the coupon is wrong, do not print it";

/// The diameter a cylinder node was drawn at; none for a cone, which has several.
fn cylinder_mm(doc: &Doc, node: NodeId) -> Option<f64> {
    match doc.nodes.get(node).map(|n| &n.op) {
        Some(Op::Cylinder { r, .. }) => Some(r * 2.0),
        _ => None,
    }
}

/// What a hole reads as: one entry for the ones drawn at the helper's size,
/// and one for each other size the script made of its number.
fn report(built: &Built, asked: &SizedHole) -> Vec<HoleReport> {
    let mut whole = Vec::new();
    let mut changed: BTreeMap<i64, Vec<NodeId>> = BTreeMap::new();
    for &node in &asked.nodes {
        match cylinder_mm(built.doc, node).filter(|d| (d - asked.drawn_mm).abs() > SAME_DIAMETER_MM) {
            Some(d) => changed.entry((d * 1e4).round() as i64).or_default().push(node),
            None => whole.push(node),
        }
    }
    let mut out = Vec::new();
    if !whole.is_empty() || changed.is_empty() {
        out.push(as_drawn(built, asked, &whole));
    }
    for (d, nodes) in changed {
        let by = round_mm(d as f64 / 1e4 - asked.drawn_mm);
        let mut one = as_drawn(built, asked, &nodes);
        let (verb, size) = if by > 0.0 { ("adds", by) } else { ("takes", -by) };
        let printer = if by > 0.0 && by <= FAR_FROM_STANDARD_MM {
            " If that is for the printer, state it once as `brief: { holeFits }` and draw the helper's own number."
        } else {
            ""
        };
        if one.count > 0 {
            one.note = Some(format!("the script {verb} {size} mm {} the helper's Ø{}.{printer}", if by > 0.0 { "to" } else { "off" }, asked.drawn_mm));
            out.push(one);
        }
    }
    out
}

fn as_drawn(built: &Built, asked: &SizedHole, nodes: &[NodeId]) -> HoleReport {
    let (doc, faces) = (built.doc, built.faces);
    let walls = walls_of(doc, faces, nodes);
    let holes = holes_of(faces, &walls, "cylinder");
    let cones = if holes.is_empty() { holes_of(faces, &walls, "cone") } else { Vec::new() };
    let mut measured: BTreeMap<i64, usize> = BTreeMap::new();
    for hole in &holes {
        *measured.entry((hole.diameter * 1e4).round() as i64).or_default() += 1;
    }
    let most = measured.iter().max_by_key(|(_, n)| **n).map(|(d, _)| *d as f64 / 1e4);
    let rims: Vec<f64> = cones.iter().filter_map(|cone| cone.rim_nearest(asked.drawn_mm, built.edges)).collect();
    let rim = rims.iter().copied().max_by(|a, b| (a - asked.drawn_mm).abs().total_cmp(&(b - asked.drawn_mm).abs()));
    let cut: Vec<&Hole> = holes.iter().chain(&cones).collect();
    let ups = ups(doc);
    let sideways = cut
        .iter()
        .filter(|hole| {
            let up = hole.body.as_deref().and_then(|b| ups.get(b)).copied().unwrap_or(V3::new(0.0, 0.0, 1.0));
            let axis = V3::new(hole.axis[0], hole.axis[1], hole.axis[2]);
            (axis.x * up.x + axis.y * up.y + axis.z * up.z).abs() < UPRIGHT_COS * axis.length() * up.length()
        })
        .count();
    let bodies: BTreeSet<String> = cut.iter().filter_map(|h| h.body.clone()).collect();
    let printer_mm = round_mm(asked.drawn_mm - asked.nominal_mm);
    let note = if cut.is_empty() {
        Some(not_cut(built, asked))
    } else if measured.len() > 1 {
        let all: Vec<String> = measured.iter().map(|(d, n)| format!("Ø{} ×{n}", *d as f64 / 1e4)).collect();
        Some(format!("drawn at Ø{}, measured {}: a cutter was scaled or offset after it was sized", asked.drawn_mm, all.join(", ")))
    } else if let Some(d) = most.filter(|d| nodes.iter().all(|&n| cylinder_mm(doc, n).is_some_and(|drawn| (d - drawn).abs() > SAME_DIAMETER_MM))) {
        Some(format!("drawn at Ø{}, measured Ø{d}: the cutter was scaled or offset after it was sized", asked.drawn_mm))
    } else if let Some(why) = misnamed_way(asked, cut.len(), sideways) {
        Some(why)
    } else if asked.from == HoleFrom::HoleFits && printer_mm > FAR_FROM_STANDARD_MM {
        Some(format!(
            "the tested Ø{} is {printer_mm} mm over the standard's Ø{}, more than any printer was measured to need: check the holeFits entry",
            asked.drawn_mm, asked.nominal_mm
        ))
    } else {
        None
    };
    HoleReport {
        hole: asked.hole.clone(),
        count: cut.len(),
        measured_mm: most.or(rim.map(round_diameter)),
        drawn_mm: asked.drawn_mm,
        nominal_mm: asked.nominal_mm,
        standard: asked.standard.clone(),
        printer_mm,
        from: from_words(asked),
        bodies: bodies.into_iter().collect(),
        sideways,
        note,
        trials: Vec::new(),
    }
}

fn round_diameter(mm: f64) -> f64 {
    (mm * 1e4).round() / 1e4
}

/// What to say when a hole's name and the way it lies on the printer part:
/// sized as sideways and standing upright, or lying on its side while
/// the brief has a tested diameter for it that way.
fn misnamed_way(asked: &SizedHole, holes: usize, sideways: usize) -> Option<String> {
    if asked.from == HoleFrom::Coupon {
        return None;
    }
    let named_sideways = asked.hole.ends_with(" sideways");
    let upright = asked.hole.trim_end_matches(" sideways");
    if named_sideways && sideways < holes {
        return Some(format!(
            "sized as sideways, and {} of {holes} stand upright as their body prints: ask for those without {{ sideways: true }}",
            holes - sideways
        ));
    }
    if !named_sideways && sideways > 0 && asked.sideways_fit {
        return Some(format!(
            "{sideways} of {holes} lie on their side as their body prints, and holeFits has \"{upright} sideways\" for them: ask for those with {{ sideways: true }}"
        ));
    }
    if named_sideways && !asked.sideways_fit && asked.from == HoleFrom::HoleFits {
        return Some(format!(
            "drawn at the upright \"{upright}\" entry: a hole prints another size on its side, and holeCoupon()'s sideways row measures it for \"{upright} sideways\""
        ));
    }
    None
}

/// Why a hole the part draws has no wall on it, in words that name the fix.
fn not_cut(built: &Built, asked: &SizedHole) -> String {
    let at = asked.at.as_deref().map(|at| format!(" (asked at {at})")).unwrap_or_default();
    let as_radius = holes_of(built.faces, &walls_of(built.doc, built.faces, &asked.radius_nodes), "cylinder");
    if as_radius.is_empty() {
        return format!("drawn{at} and cuts no wall of the part: a cutter that misses it, or is added to it");
    }
    format!(
        "no hole is cut at Ø{}{at}, and {} at Ø{}: its diameter was passed as a radius; halve it, cylinder(d / 2, h)",
        asked.drawn_mm,
        as_radius.len(),
        round_mm(asked.drawn_mm * 2.0)
    )
}

fn from_words(asked: &SizedHole) -> String {
    let because = asked.because.as_deref().unwrap_or_default();
    match asked.from {
        HoleFrom::HoleFits => format!("holeFits: {because}"),
        HoleFrom::PrintsSmaller => "holesPrintSmallerByMm".to_string(),
        HoleFrom::Uncalibrated => "uncalibrated".to_string(),
        HoleFrom::Written => format!("written: {because}"),
        HoleFrom::Coupon => "coupon trial".to_string(),
    }
}

/// What the reply says beside `holes`: what to ask when a printed body's hole
/// is at the standard's size, when a calibration stops holding, and what a
/// coupon is for. A part is not known to be printed unless it says it is
/// made another way, so the ask is conditional and short.
fn calibration_note(sized: &[SizedHole], reports: &[HoleReport], doc: &Doc) -> Option<String> {
    let unprinted: BTreeSet<&str> = doc.bodies().map(|all| all.iter().filter(|b| !b.printed()).map(|b| b.name.as_str()).collect()).unwrap_or_default();
    let printed = |r: &&HoleReport| r.bodies.is_empty() || r.bodies.iter().any(|b| !unprinted.contains(b.as_str()));
    let of = |from: &str| reports.iter().filter(printed).filter(|r| r.from.starts_with(from)).collect::<Vec<_>>();
    if sized.iter().any(|h| h.from == HoleFrom::Coupon) {
        return Some(
            "Have the user print this with their parts' profile, try the real screw in each row and name the number that worked, \
             for `brief: { holeFits: { \"M2 self-tap\": { diameter, because } } }`; the row on its side is \"M2 self-tap sideways\"."
                .to_string(),
        );
    }
    let (lo, hi) = PRINTERS_MEASURED_SMALLER_MM;
    let mut out = Vec::new();
    // A part whose holes are all outlines (an extruded circle) has none to measure, and is told the same.
    let unmeasured = reports.is_empty() && sized.iter().any(|h| h.from == HoleFrom::Uncalibrated);
    let uncalibrated = of("uncalibrated");
    if !uncalibrated.is_empty() || unmeasured {
        match doc.brief.as_ref().and_then(|b| b.holes_print_smaller_by_mm) {
            Some(mm) => out.push(format!(
                "holesPrintSmallerByMm: {mm} is stated and the hole helpers do not add it: drawHolesLarger: true beside it makes them, once any {mm} the script adds by hand is out."
            )),
            None => {
                let some = !of("holeFits").is_empty() || !of("holesPrintSmallerByMm").is_empty();
                let which = if some { uncalibrated.iter().map(|r| r.hole.as_str()).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ") } else { "Holes".to_string() };
                let be = if which.contains(',') || !some { "are" } else { "is" };
                let pilot = if uncalibrated.iter().any(|r| r.hole.contains("self-tap")) { " The self-tap pilot is a rule for ABS." } else { "" };
                out.push(format!(
                    "{which} {be} at the standard's size. If this is printed they come out {lo}–{hi} mm small: ask the user by how much, or offer holeCoupon(); never guess.{pilot}"
                ));
            }
        }
    }
    if !of("holeFits").is_empty() || !of("holesPrintSmallerByMm").is_empty() {
        out.push("The calibration holds for the slicer settings it was measured with: if hole compensation changes there, print holeCoupon() again.".to_string());
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// Each body's way up, by name.
fn ups(doc: &Doc) -> HashMap<&str, V3> {
    doc.bodies().map(|bodies| bodies.iter().map(|b| (b.name.as_str(), b.up())).collect()).unwrap_or_default()
}

/// Faces made first by one of `nodes` that a cut took from its tool side.
pub(crate) fn walls_of(doc: &Doc, faces: &[FaceSummary], nodes: &[NodeId]) -> BTreeSet<usize> {
    if nodes.is_empty() {
        return BTreeSet::new();
    }
    faces
        .iter()
        .enumerate()
        .filter(|(_, face)| {
            face.made_by.iter().any(|chain| {
                chain.first().is_some_and(|first| nodes.contains(&(*first as usize))) && cut_by(doc, chain)
            })
        })
        .map(|(i, _)| i)
        .collect()
}

/// Whether a face's chain of makers passes into a cut from its tool side.
fn cut_by(doc: &Doc, chain: &[u32]) -> bool {
    chain.windows(2).any(|step| match doc.nodes.get(step[1] as usize).map(|n| &n.op) {
        Some(Op::Difference { tools, .. }) => tools.contains(&(step[0] as usize)),
        _ => false,
    })
}

/// How far a rim's points, read in single precision, may sit off one circle, mm.
const RIM_MM: f64 = 5e-5;

/// One hole: walls of one surface kind and radius on one axis line.
struct Hole {
    diameter: f64,
    axis: [f64; 3],
    body: Option<String>,
    /// The middle of its wall, weighted by area: on the axis for a whole
    /// cylinder, and within its radius for any stretch of one.
    middle: [f64; 3],
    area: f64,
}

impl Hole {
    /// The diameter nearest `mm` of the circles this cone's wall ends on: an
    /// edge whose every point is as far from the axis, all at one height.
    /// The part's edges are drawn through points on the exact curve.
    fn rim_nearest(&self, mm: f64, edges: &[EdgeCurve]) -> Option<f64> {
        let (a, m) = (self.axis, self.middle);
        let around = |p: &[f32; 3]| {
            let off = [0, 1, 2].map(|i| f64::from(p[i]) - m[i]);
            let run = off[0] * a[0] + off[1] * a[1] + off[2] * a[2];
            let aside = [0, 1, 2].map(|i| off[i] - a[i] * run);
            ((aside[0] * aside[0] + aside[1] * aside[1] + aside[2] * aside[2]).sqrt(), run)
        };
        edges
            .iter()
            .filter(|edge| edge.body == self.body && edge.points.len() > 2)
            .filter_map(|edge| {
                let (radius, run) = around(&edge.points[0]);
                let circle = edge.points.iter().map(around).all(|(r, h)| (r - radius).abs() < RIM_MM && (h - run).abs() < RIM_MM);
                (circle && radius > RIM_MM).then_some(radius * 2.0)
            })
            .min_by(|x, y| (x - mm).abs().total_cmp(&(y - mm).abs()))
    }

    /// Another stretch of the same bore, cut off by a slot or a gap between
    /// two ears: one hole, as the `holes` check counts it. Two holes of one
    /// size side by side are at least a diameter apart.
    fn runs_on_into(&self, other: &Hole) -> bool {
        let (a, b) = (self.axis, other.axis);
        let along = |v: [f64; 3]| v[0] * a[0] + v[1] * a[1] + v[2] * a[2];
        let off = [0, 1, 2].map(|i| other.middle[i] - self.middle[i]);
        let run = along(off);
        let aside = [0, 1, 2].map(|i| off[i] - a[i] * run);
        self.body == other.body
            && (self.diameter - other.diameter).abs() <= 2.0 * SAME_RADIUS_MM
            && along(b).abs() >= 1.0 - 1e-9
            && (aside[0] * aside[0] + aside[1] * aside[1] + aside[2] * aside[2]).sqrt() < self.diameter / 2.0
    }
}

/// `walls` of `kind` gathered into holes: faces of one radius and axis
/// direction that share an edge are one stretch of wall, split by a seam,
/// and stretches on one axis line are one hole.
fn holes_of(faces: &[FaceSummary], walls: &BTreeSet<usize>, kind: &str) -> Vec<Hole> {
    let of_kind: BTreeSet<usize> = walls.iter().copied().filter(|&i| faces[i].surface.kind == kind).collect();
    let mut seen = BTreeSet::new();
    let mut holes: Vec<Hole> = Vec::new();
    for &start in &of_kind {
        if !seen.insert(start) {
            continue;
        }
        let first = &faces[start];
        let mut stack = vec![start];
        let (mut moment, mut area) = ([0.0; 3], 0.0);
        while let Some(i) = stack.pop() {
            area += faces[i].area_mm2;
            for (m, c) in moment.iter_mut().zip(faces[i].centroid) {
                *m += c * faces[i].area_mm2;
            }
            for &next in &faces[i].adjacent {
                let next = next as usize;
                if of_kind.contains(&next) && !seen.contains(&next) && alike(first, &faces[next]) {
                    seen.insert(next);
                    stack.push(next);
                }
            }
        }
        let stretch = Hole {
            diameter: first.surface.radius.unwrap_or(0.0) * 2.0,
            axis: first.surface.direction.unwrap_or([0.0, 0.0, 1.0]),
            body: first.body.clone(),
            middle: moment.map(|m| if area > 0.0 { m / area } else { 0.0 }),
            area,
        };
        match holes.iter_mut().find(|hole| hole.runs_on_into(&stretch)) {
            Some(hole) => {
                let whole = hole.area + stretch.area;
                for (m, s) in hole.middle.iter_mut().zip(stretch.middle) {
                    *m = (*m * hole.area + s * stretch.area) / whole;
                }
                hole.area = whole;
            }
            None => holes.push(stretch),
        }
    }
    holes
}

fn alike(a: &FaceSummary, b: &FaceSummary) -> bool {
    let radius = match (a.surface.radius, b.surface.radius) {
        (Some(x), Some(y)) => (x - y).abs() <= SAME_RADIUS_MM,
        (None, None) => true,
        _ => false,
    };
    let parallel = match (a.surface.direction, b.surface.direction) {
        (Some(x), Some(y)) => (x[0] * y[0] + x[1] * y[1] + x[2] * y[2]).abs() >= 1.0 - 1e-9,
        _ => true,
    };
    radius && parallel && a.body == b.body
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A plate cut by a cylinder (node 1) moved into it (node 2): node 3 is
    /// the cut, node 4 a peg of the same radius unioned on.
    fn plate() -> Doc {
        serde_json::from_value(json!({
            "units": "mm", "root": 5,
            "nodes": [
                { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 5 } },
                { "op": "cylinder", "r": 0.875, "h": 6 },
                { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 0 } },
                { "op": "difference", "base": 0, "tools": [2], "blend": 0 },
                { "op": "cylinder", "r": 0.875, "h": 6 },
                { "op": "union", "children": [3, 4], "blend": 0 }
            ]
        }))
        .unwrap()
    }

    fn pilot() -> SizedHole {
        serde_json::from_value(json!({
            "hole": "M2 self-tap", "nominal_mm": 1.6, "standard": "EJOT PT for ABS, 0.8 × d", "drawn_mm": 1.75,
            "from": "holeFits", "because": "coupon", "nodes": [1, 4], "at": "part.js:3"
        }))
        .unwrap()
    }

    fn measure(sized: &[SizedHole], doc: &Doc, faces: &[FaceSummary]) -> (Vec<HoleReport>, Option<String>) {
        hole_reports(sized, &Built { doc, faces, edges: &[] })
    }

    fn face(kind: &str, radius: f64, made_by: &[&[u32]], adjacent: &[u32]) -> FaceSummary {
        face_at([0.0, 0.0, 0.0], kind, radius, made_by, adjacent)
    }

    fn face_at(centroid: [f64; 3], kind: &str, radius: f64, made_by: &[&[u32]], adjacent: &[u32]) -> FaceSummary {
        serde_json::from_value(json!({
            "area_mm2": 1.0, "centroid": centroid, "adjacent": adjacent,
            "surface": { "kind": kind, "radius": radius, "direction": [0.0, 0.0, 1.0] }, "made_by": made_by
        }))
        .unwrap()
    }

    /// A hole is a wall a cut took from its cutter, gathered across a seam;
    /// a peg of the same radius is no hole, and the diameter is the wall's.
    #[test]
    fn a_hole_is_a_wall_its_cutter_made_and_a_peg_is_not() {
        let faces = vec![
            face("cylinder", 0.875, &[&[1, 2, 3, 5]], &[1]),
            face("cylinder", 0.875, &[&[1, 2, 3, 5]], &[0]),
            face("cylinder", 0.875, &[&[4, 5]], &[]),
            face("plane", 0.0, &[&[0, 3, 5]], &[]),
        ];
        let (reports, note) = measure(&[pilot()], &plate(), &faces);
        let r = &reports[0];
        assert_eq!((r.count, r.measured_mm, r.printer_mm), (1, Some(1.75), 0.15));
        assert_eq!(r.from, "holeFits: coupon");
        assert!(r.note.is_none(), "{:?}", r.note);
        assert!(note.unwrap().contains("slicer settings it was measured with"));
    }

    /// A bore a slot cuts in two is one hole, and the hole beside it another.
    #[test]
    fn stretches_on_one_axis_line_are_one_hole() {
        let wall = |x: f64, z: f64| face_at([x, 0.0, z], "cylinder", 0.875, &[&[1, 2, 3, 5]], &[]);
        let faces = vec![wall(0.0, -2.0), wall(0.3, 2.0), wall(1.8, 0.0)];
        assert_eq!(measure(&[pilot()], &plate(), &faces).0[0].count, 2);
    }

    /// A diameter passed to a cylinder as its radius cuts a hole twice as
    /// wide, and the reply says so instead of counting it.
    #[test]
    fn a_diameter_passed_as_a_radius_is_named() {
        let mut asked = pilot();
        asked.radius_nodes = std::mem::take(&mut asked.nodes);
        asked.from = HoleFrom::Uncalibrated;
        let faces = vec![face("cylinder", 1.75, &[&[1, 2, 3, 5]], &[])];
        let (reports, note) = measure(&[asked], &plate(), &faces);
        assert_eq!(reports[0].count, 0);
        assert!(reports[0].note.as_deref().unwrap().contains("passed as a radius; halve it"), "{:?}", reports[0].note);
        assert!(note.unwrap().contains("never guess"));
    }

    /// A wall measured at another diameter than its cutter was drawn is named.
    #[test]
    fn a_cutter_scaled_after_it_was_sized_is_named() {
        let faces = vec![face("cylinder", 0.9, &[&[1, 2, 3, 5]], &[])];
        let (reports, _) = measure(&[pilot()], &plate(), &faces);
        assert_eq!(reports[0].measured_mm, Some(1.8));
        assert!(reports[0].note.as_deref().unwrap().contains("measured Ø1.8"));
    }

    /// A script that adds the printer's 0.1 to the helper's number by hand is
    /// told where to state it, and the hole keeps its name.
    #[test]
    fn a_number_the_script_added_to_is_named_with_what_it_added() {
        let mut asked = pilot();
        (asked.hole, asked.drawn_mm, asked.nominal_mm, asked.from) = ("M2 tap".into(), 1.65, 1.65, HoleFrom::Uncalibrated);
        let faces = vec![face("cylinder", 0.875, &[&[1, 2, 3, 5]], &[])];
        let (reports, _) = measure(&[asked], &plate(), &faces);
        assert_eq!((reports.len(), reports[0].count, reports[0].measured_mm), (1, 1, Some(1.75)));
        let note = reports[0].note.as_deref().unwrap();
        assert!(note.contains("the script adds 0.1 mm to the helper's Ø1.65") && note.contains("holeFits"), "{note}");
    }

    /// Where the brief calibrates some holes, the note names the ones it does not.
    #[test]
    fn the_note_names_the_holes_a_brief_leaves_out() {
        let mut other = pilot();
        (other.hole, other.from) = ("M3 normal".into(), HoleFrom::Uncalibrated);
        let faces = vec![face("cylinder", 0.875, &[&[1, 2, 3, 5]], &[])];
        let note = measure(&[pilot(), other], &plate(), &faces).1.unwrap();
        assert!(note.starts_with("M3 normal is at the standard's size.") && note.contains("slicer settings"), "{note}");
    }

    /// A number that went into no hole of this build is not listed.
    #[test]
    fn a_number_that_became_no_hole_is_not_listed() {
        let mut asked = pilot();
        asked.nodes.clear();
        assert!(measure(&[asked], &plate(), &[]).0.is_empty());
    }

    /// A hole in a body that is bought, or cut from a sheet, is no printer's
    /// business; the same hole in a printed body asks, briefly.
    #[test]
    fn only_a_printed_body_is_asked_about_its_printer() {
        let mut asked = pilot();
        asked.from = HoleFrom::Uncalibrated;
        let part = |mark: serde_json::Value| -> Doc {
            let mut doc = serde_json::to_value(plate()).unwrap();
            let mut body = json!({ "name": "plate", "child": 5 });
            body.as_object_mut().unwrap().extend(mark.as_object().unwrap().clone());
            doc["nodes"].as_array_mut().unwrap().push(json!({ "op": "bodies", "bodies": [body] }));
            doc["root"] = json!(6);
            serde_json::from_value(doc).unwrap()
        };
        let mut wall = face("cylinder", 0.875, &[&[1, 2, 3, 5, 6]], &[]);
        wall.body = Some("plate".into());
        let note = measure(&[asked.clone()], &part(json!({})), &[wall.clone()]).1.expect("a printed body asks");
        assert!(note.len() < 220, "{} characters: {note}", note.len());
        for mark in [json!({ "bought": "bracket" }), json!({ "made": { "kind": "sheet", "thickness_mm": 5.0 } })] {
            assert_eq!(measure(&[asked.clone()], &part(mark.clone()), &[wall.clone()]).1, None, "{mark}");
        }
    }

    /// A countersink's wall is a cone: its size is the rim it ends on.
    #[test]
    fn a_countersink_is_measured_by_its_rim() {
        let circle = |r: f32, z: f32| -> EdgeCurve {
            let points: Vec<[f32; 3]> = (0..=24).map(|i| (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos()).map(|(y, x)| [r * x, r * y, z]).collect();
            serde_json::from_value(json!({ "id": "edge@0", "points": points, "center": [0.0, 0.0, z], "direction": null, "length_mm": 1.0 })).unwrap()
        };
        let mut asked = pilot();
        (asked.hole, asked.drawn_mm, asked.from, asked.nodes) = ("M2 countersink".into(), 4.1, HoleFrom::Coupon, vec![1]);
        let doc = {
            let mut doc = plate();
            doc.nodes[1].op = Op::Sphere { r: 2.0 };
            doc
        };
        let faces = vec![face_at([0.0, 0.0, 4.4], "cone", 0.0, &[&[1, 2, 3, 5]], &[])];
        let read = |rim: f32| hole_reports(&[asked.clone()], &Built { doc: &doc, faces: &faces, edges: &[circle(1.2, 4.0), circle(rim, 5.0)] }).0.remove(0);
        let right = read(2.05);
        assert_eq!((right.trials[0].measured_mm, &right.note), (Some(4.1), &None));
        assert!(read(2.2).note.expect("a rim off its number").contains("do not print it"));
    }
}
