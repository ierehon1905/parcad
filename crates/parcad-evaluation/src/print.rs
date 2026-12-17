//! The print check: what stands between a built part and a file, judged on
//! every build whether or not anyone asked.
//!
//! Two parts shipped as STLs with defects the thickness sweep finds at once —
//! a 0.013 mm sliver, a grille 0.319 mm into a screw boss — because the sweep
//! was a tool a model had to remember to call (docs/NEXT.md, item 1). So it
//! runs on the route every model already takes: `service::evaluate` judges
//! this beside the author's own `checks`, the snapshot carries it second, the
//! door (`service::Door`) refuses a file over a `failed` verdict, and a
//! `flagged` one passes with its flags named. Every number here is measured
//! on the exact solid; the thresholds are the only opinion, and they are in
//! the reply.

use crate::{round_mm, round_point, ChecksReport, Collision, EvaluationSnapshot};
use parcad_core::mesh::Tessellation;
use parcad_core::brief::OverhangAngle;
use parcad_core::graph::{js_string, Doc, Op};
use parcad_occt::protocol::{DrawnCorner, FaceSummary, Overhang, ThicknessResult, ThicknessSample, ThinKind, ThreadReading};
use serde::ser::{SerializeMap, Serializer};
use serde::Serialize;

/// Below this nothing prints: a 0.4 mm nozzle lays no wall under it, and a
/// feather is always under it. A `failed` verdict, which the door refuses.
pub const FLOOR_MM: f64 = 0.3;
/// The process minimum: two lines of a 0.4 mm nozzle. A wall between the
/// floor and this is `flagged`: a nozzle lays it, and the reply says where it is.
pub const MINIMUM_MM: f64 = 0.8;
/// The most of a drawn corner's point a slicer may leave off for the corner
/// to be flagged rather than failed: past it the point lost is a feature.
pub const CORNER_MAX_TIP_MM: f64 = 1.0;
/// How far from the way up a drawn corner's edge may lean and still put the
/// same point in every layer.
const CORNER_UP_DEG: f64 = 1.0;
/// The sweep the check runs at. Every feather and every wall between two
/// faces that do not meet is found whatever the count; a thin pin across one
/// curved face is found only where it is wider than the sample spacing, and
/// `measure_wall_thickness` at 6000 is the finer look.
pub const SAMPLES: usize = 2000;

/// A saw tilts to 45°, so an edge of a sheet body enclosing at least this
/// much material is a bevel or a mitre a saw cuts, not a feather.
pub const SAW_WEDGE_DEG: f64 = 45.0;

/// How near the bed a seam is, and how near half its wedge the material rises
/// from it, for one of its two faces to be the face the body stands on.
const ON_BED_MM: f64 = 0.01;
const ON_BED_DEG: f64 = 1.0;

/// How many findings of each kind the reply lists; the rest are counted.
const LISTED: usize = 6;
/// How many of a body's pieces the reply lists, largest first.
const PIECES_LISTED: usize = 12;

/// The verdict on whether the part prints, judged on the build it is about.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct PrintCheck {
    /// `passed` (nothing found in pieces, walls or overhang), `flagged`
    /// (places that may not print as drawn, the likeliest first) or `failed`
    /// (nothing prints there; export_part, save_project and a saving
    /// edit_part refuse it unless `allow_failing` gives a reason).
    pub verdict: &'static str,
    /// What fails: the one shape a script returns, in several pieces; a
    /// piece that starts above its body's bed; then material under
    /// `floor_mm`, worst first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<PrintFinding>,
    /// What is flagged: a named body in several pieces, a ceiling no bridge
    /// carries whole, walls between `floor_mm` and `minimum_mm`, every cut
    /// into a feature it was not for, and any other overhang.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flagged: Vec<PrintFinding>,
    /// Print tricks in the script, whatever the verdict: each op that
    /// changed the drawn shape so it prints, kind `trick`, with the faces it
    /// left on the part. The user's choice; absent when the script has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tricks: Vec<PrintFinding>,
    /// Findings past the `LISTED` each list carries.
    #[serde(skip_serializing_if = "is_zero")]
    pub unlisted: usize,
    /// The thinnest wall anywhere in the part that is not a sharp edge's own
    /// reading, with the two features it lies between. Absent when the sweep
    /// found nothing under `minimum_mm` and nothing else to report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinnest: Option<PrintFinding>,
    /// Each body as it prints — up its declared `.printedUp()` axis, or +z as
    /// drawn — with its bed contact and overhang in that orientation. A
    /// reference body is never printed and is not here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<BodyPrint>,
    /// The bodies that are not printed (`.made()`, `.bought()`) and what
    /// they are held to instead; absent when every body prints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_printed: Option<String>,
    pub floor_mm: f64,
    pub minimum_mm: f64,
    /// Faces under this angle from the bed are overhang, a plane on it is
    /// not: 0 is a flat ceiling, 90 a vertical wall.
    pub overhang_deg: f64,
    /// Where `overhang_deg` came from: the default, or the brief's
    /// `overhangFromBedDeg`, the user's word on their printer.
    pub overhang_deg_from: &'static str,
    /// Surface points the sweep measured from.
    pub samples: usize,
    /// What was measured and what the thresholds mean.
    pub note: &'static str,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// The call a print trick is written as, and what it does to the shape.
fn trick_of(op: &Op) -> Option<(String, String)> {
    let (deed, on) = match op {
        Op::TeardropHoles { flat: true, on, .. } if on.is_empty() => ("ending the roof of each round hole lying on its side on two 45° sides and a flat", on),
        Op::TeardropHoles { flat: true, on, .. } => ("ending on two 45° sides and a flat the roof of each round hole lying on its side{on}", on),
        Op::TeardropHoles { on, .. } => ("pointing the roof of each round hole lying on its side{on}", on),
        Op::BridgeHoles { on, .. } => ("stepping the roof over each hole in a ceiling{on}", on),
        _ => return None,
    };
    let quoted: Vec<String> = on.iter().map(|tag| js_string(tag)).collect();
    let named = if quoted.is_empty() { String::new() } else { format!(" that {} names", quoted.join(" or ")) };
    Some((op.print_trick_call()?, deed.replace("{on}", &named)))
}

/// Every print trick of `doc` that left faces on the built part, by body and
/// call. A face is a trick's when the trick is its first maker
/// (`FaceSummary::made_by`): it was cut by the op, not carried from the drawing.
pub fn tricks(doc: &Doc, faces: &[FaceSummary]) -> Vec<PrintFinding> {
    let mut made: std::collections::BTreeMap<(Option<&str>, String), (String, Vec<u32>, f64)> = std::collections::BTreeMap::new();
    // A reference is a body drawn for a fit, and a bought or cut one is not printed: no trick of theirs is the print's.
    let unprinted: Vec<&str> = doc.bodies().unwrap_or_default().iter().filter(|b| !b.printed()).map(|b| b.name.as_str()).collect();
    for (number, face) in faces.iter().enumerate().filter(|(_, face)| !face.body.as_deref().is_some_and(|b| unprinted.contains(&b))) {
        let makers = face.made_by.iter().filter_map(|chain| doc.nodes.get(*chain.first()? as usize)).filter_map(|node| trick_of(&node.op));
        // A face two tricks made is each one's, once.
        let mut seen: Vec<String> = Vec::new();
        for (call, deed) in makers {
            if seen.contains(&call) {
                continue;
            }
            seen.push(call.clone());
            let entry = made.entry((face.body.as_deref(), call)).or_insert((deed, Vec::new(), 0.0));
            entry.1.push(number as u32);
            entry.2 += face.area_mm2;
        }
    }
    made.into_iter()
        .map(|((body, call), (deed, faces, area))| PrintFinding {
            kind: "trick",
            what: format!(
                "{} carries a print trick: {call} made {} face{}, {} mm² of surface, that the part as drawn does not have, {deed}",
                body.map_or_else(|| "the part".to_string(), |b| format!("body `{b}`")),
                faces.len(),
                if faces.len() == 1 { "" } else { "s" },
                round_tenth(area),
            ),
            fix: "a print trick changes the shape to suit the printer and is the user's choice, like a turn, a split or a \
                  redraw. If you added it, the part is not fixed yet: tell the user what it changed and what each other \
                  way leaves facing down, measured, and keep it on their yes"
                .to_string(),
            body: body.map(str::to_string),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces,
        })
        .collect()
}

/// One body as it prints.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct BodyPrint {
    /// The body's name; `part` for a part in one solid.
    pub body: String,
    /// The axis that points up on the printer: `+z`, `-z`, `+x`, ... or a
    /// direction, and whether the script declared it or it is as drawn.
    pub up: String,
    pub declared: bool,
    /// What rests on the bed in this orientation, mm², and that over the
    /// footprint: one slab near 1, a part on stubs near 0.
    pub bed_mm2: f64,
    pub footprint_fraction: f64,
    /// Area facing down under `overhang_deg`, not on the bed, mm²,
    /// and how many faces carry it. 0 is a part that prints without support.
    pub unsupported_mm2: f64,
    pub overhanging_faces: usize,
    /// The largest of them: its angle to the bed (0° a ceiling, exact on a
    /// plane, else the steepest sampled part of a curved face), area, centre,
    /// widest span across the bed and height above it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overhangs: Vec<OverhangFaceReport>,
    /// Ceilings crossed through the middle from wall to wall: the shortest
    /// such line, with the drop beneath it. `hanging_mm2` is what of the
    /// ceiling a hole, a slot or an open edge keeps every straight strand
    /// from carrying wall to wall, laid the best way: absent on a ceiling
    /// that bridges whole.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bridges: Vec<BridgeReport>,
    /// The axis that leaves the least facing down, when another does better
    /// than this one: what the overhang flag's `fix` says, and nowhere else.
    #[serde(skip)]
    #[schemars(skip)]
    turned: Option<TurnedReport>,
    /// The bodies the largest ceiling's plane cuts this one into: the `fix`
    /// says it, and nowhere else.
    #[serde(skip)]
    #[schemars(skip)]
    split: Option<SplitReport>,
    /// The body with its round holes on their side pointed: the `fix` says
    /// it, and nowhere else.
    #[serde(skip)]
    #[schemars(skip)]
    teardrop: Option<TeardropReport>,
    /// Every overhanging face by its number in the part, largest first: the
    /// flag's `faces`.
    #[serde(skip)]
    #[schemars(skip)]
    down_faces: Vec<u32>,
    /// What a support prism under every overhanging face down to the bed
    /// would hold, mm³, exact on planes; absent when nothing overhangs, too
    /// many faces do, or a curved face is among them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_mm3: Option<f64>,
    /// True when a curved face is among the overhangs: its angle and area
    /// are read off the mesh, to its deflection, and the worst sample is
    /// what is reported.
    pub sampled: bool,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct OverhangFaceReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub surface: String,
    pub angle_deg: f64,
    pub exact: bool,
    pub area_mm2: f64,
    pub at: [f64; 3],
    pub span_mm: f64,
    pub height_mm: f64,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct BridgeReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub span_mm: f64,
    pub drop_mm: f64,
    pub at: [f64; 3],
    /// The least area that strands laid one way leave short of a wall, mm²,
    /// and the longest of those strands.
    #[serde(skip_serializing_if = "is_nothing")]
    pub hanging_mm2: f64,
    #[serde(skip_serializing_if = "is_nothing")]
    pub hanging_reach_mm: f64,
    /// What `.bridgeHoles()` would leave hanging of it, mm²: present when the
    /// ceiling has a hole that can be stepped over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stepped_mm2: Option<f64>,
}

/// The body printed up another axis: `.printedUp(up)` and what it leaves.
#[derive(Debug, Clone)]
struct TurnedReport {
    up: String,
    unsupported_mm2: f64,
    bed_mm2: f64,
}

/// The body cut at its largest ceiling's plane: where, into how many solids
/// each side, what they leave facing down and what the cut costs.
#[derive(Debug, Clone)]
struct SplitReport {
    unsupported_mm2: f64,
    level_mm: f64,
    under: usize,
    over: usize,
    joint_mm2: f64,
    smallest_mm: [f64; 3],
    /// Where the cut leaves a knife edge, and the skin it leaves with where: what the built pieces would be failed or flagged for.
    knife_at: Option<[f64; 3]>,
    skin: Option<(f64, [f64; 3])>,
}

/// The body with `.teardropHoles()` applied, and what it leaves facing down;
/// the same with `{ on }` naming each tag, and the holes no tag names.
#[derive(Debug, Clone)]
struct TeardropReport {
    holes: usize,
    unsupported_mm2: f64,
    on: Vec<(String, usize, f64)>,
    more_tags: usize,
    untagged: usize,
}

impl TeardropReport {
    /// The teardrop as a way to offer, each variant that leaves less than
    /// `now` facing down: every hole, or the holes of one tag when they are
    /// not all of them.
    fn offer(&self, now: f64) -> Option<String> {
        let leaves = |mm2: f64| if mm2 > 0.0 { format!("{mm2} mm²") } else { "nothing".to_string() };
        let one_tag = matches!(self.on.as_slice(), [(_, holes, _)] if *holes == self.holes) && self.untagged == 0;
        if self.on.is_empty() || one_tag {
            if self.unsupported_mm2 >= now {
                return None;
            }
            let call = match self.on.first().filter(|_| one_tag) {
                Some((tag, _, _)) => format!(".teardropHoles({{ on: {} }})", js_string(tag)),
                None => ".teardropHoles()".to_string(),
            };
            let untagged = if self.untagged > 1 { " (they have no tag: tag a hole's cutter to point that hole alone)" } else { "" };
            return Some(format!(
                "point the roof of the {} round hole{} lying on {} side: {call} leaves {} facing down{untagged}",
                self.holes,
                if self.holes == 1 { "" } else { "s" },
                if self.holes == 1 { "its" } else { "their" },
                leaves(self.unsupported_mm2),
            ));
        }
        let mut variants: Vec<String> = self
            .on
            .iter()
            .filter(|(_, _, left)| *left < now)
            .map(|(tag, holes, left)| format!(".teardropHoles({{ on: {} }}) points {holes} and leaves {}", js_string(tag), leaves(*left)))
            .collect();
        if self.unsupported_mm2 < now {
            variants.push(format!(".teardropHoles() points all {} and leaves {}", self.holes, leaves(self.unsupported_mm2)));
        }
        let last = variants.pop()?;
        let listed = if variants.is_empty() { last } else { format!("{}, and {last}", variants.join(", ")) };
        let more = if self.more_tags > 0 { format!("; {} more tag{} not measured", self.more_tags, if self.more_tags == 1 { "" } else { "s" }) } else { String::new() };
        let untagged = match self.untagged {
            0 => String::new(),
            1 => "; 1 has no tag: tag its cutter to point it alone".to_string(),
            n => format!("; {n} have no tag: tag a hole's cutter to point that hole alone"),
        };
        Some(format!("point the roofs of the round holes lying on their side, by the tags on their cutters: {listed} facing down{more}{untagged}"))
    }
}

fn round_tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn is_nothing(n: &f64) -> bool {
    *n <= 0.0
}

/// A face at or under this angle to the bed is a ceiling: `overhang.rs`'s own.
const CEILING_DEG: f64 = 1.0;

/// The tag that says most about a face: of those it carries, the one on the
/// fewest faces of the part, the nearest of equals. A tag on a whole body is
/// on every face of it and tells none apart.
fn telling<'a>(tags: &'a [String], snapshot: &EvaluationSnapshot) -> Option<&'a String> {
    tags.iter().min_by_key(|tag| snapshot.tag_extents.iter().find(|e| &e.tag == *tag).map_or(usize::MAX, |e| e.faces))
}

/// `+z`, `-x`, or the direction, for the reply.
pub fn up_name(up: [f64; 3]) -> String {
    for (i, axis) in ["x", "y", "z"].iter().enumerate() {
        if (up[i].abs() - 1.0).abs() < 1e-9 {
            return format!("{}{axis}", if up[i] > 0.0 { "+" } else { "-" });
        }
    }
    let r = round_point(up);
    format!("[{}, {}, {}]", r[0], r[1], r[2])
}

impl BodyPrint {
    fn of(o: &Overhang, snapshot: &EvaluationSnapshot) -> Self {
        let name = |tag: &Option<String>, tags: &[String]| telling(tags, snapshot).or(tag.as_ref()).cloned();
        Self {
            body: o.body.clone().unwrap_or_else(|| "part".to_string()),
            up: up_name(o.up),
            declared: o.declared,
            bed_mm2: round_mm(o.bed_mm2),
            footprint_fraction: (o.footprint_fraction * 1000.0).round() / 1000.0,
            unsupported_mm2: round_mm(o.unsupported_mm2),
            overhanging_faces: o.face_count,
            overhangs: o
                .faces
                .iter()
                .map(|f| OverhangFaceReport {
                    tag: name(&f.tag, &f.tags),
                    surface: f.surface.clone(),
                    angle_deg: (f.angle_deg * 10.0).round() / 10.0,
                    exact: f.exact,
                    area_mm2: round_mm(f.area_mm2),
                    at: round_point(f.at),
                    span_mm: round_mm(f.span_mm),
                    height_mm: round_mm(f.height_mm),
                })
                .collect(),
            bridges: o
                .bridges
                .iter()
                .map(|b| BridgeReport {
                    tag: name(&b.tag, &b.tags),
                    span_mm: round_mm(b.span_mm),
                    drop_mm: round_mm(b.drop_mm),
                    at: round_point(b.at),
                    hanging_mm2: round_tenth(b.hanging_mm2),
                    hanging_reach_mm: round_tenth(b.hanging_reach_mm),
                    stepped_mm2: b.stepped_mm2.map(round_tenth),
                })
                .collect(),
            turned: o.least.as_ref().map(|t| TurnedReport { up: up_name(t.up), unsupported_mm2: round_mm(t.unsupported_mm2), bed_mm2: round_mm(t.bed_mm2) }),
            split: o.split.as_ref().map(|split| SplitReport {
                unsupported_mm2: round_tenth(split.unsupported_mm2),
                level_mm: round_mm(split.level_mm),
                under: split.under,
                over: split.over,
                joint_mm2: round_tenth(split.joint_mm2),
                smallest_mm: split.smallest_mm.map(round_tenth),
                knife_at: split.knife.as_ref().map(|knife| knife.at.map(round_mm)),
                skin: split.skin.as_ref().map(|skin| (round_mm(skin.thickness_mm), skin.at.map(round_mm))),
            }),
            teardrop: o.teardrop.as_ref().map(|t| TeardropReport {
                holes: t.holes,
                unsupported_mm2: round_tenth(t.unsupported_mm2),
                on: t.on.iter().map(|on| (on.tag.clone(), on.holes, round_tenth(on.unsupported_mm2))).collect(),
                more_tags: t.more_tags,
                untagged: t.untagged,
            }),
            down_faces: o.down_faces.clone(),
            support_mm3: o.support_mm3.map(round_mm),
            sampled: o.sampled,
        }
    }

    /// The largest overhanging face, when it is a ceiling that no bridge
    /// carries whole: material laid on air, which nothing but support holds.
    fn open_ceiling(&self) -> Option<&OverhangFaceReport> {
        let worst = self.overhangs.first().filter(|f| f.exact && f.angle_deg <= CEILING_DEG)?;
        self.bridge_of(worst).is_none_or(|b| b.hanging_mm2 > 0.0).then_some(worst)
    }

    fn bridge_of(&self, face: &OverhangFaceReport) -> Option<&BridgeReport> {
        self.bridges.iter().find(|b| b.at == face.at)
    }

    /// The flag, when anything overhangs.
    fn finding(&self, angle: OverhangAngle) -> Option<PrintFinding> {
        if self.unsupported_mm2 <= 0.0 {
            return None;
        }
        let worst = self.overhangs.first();
        let on = |tag: &Option<String>, surface: &str| tag.as_deref().map(|t| format!("`{t}`")).unwrap_or_else(|| format!("a {surface}"));
        let hangs = |b: &BridgeReport| {
            format!(
                "laid the best way {} mm² of it still hangs, on strands up to {} mm long that end at a hole, a slot or an open edge",
                b.hanging_mm2, b.hanging_reach_mm
            )
        };
        let lead = worst
            .map(|f| {
                let name = on(&f.tag, &f.surface);
                // A curved face is never a ceiling: overhang.rs looks for bridges on planes only.
                if f.angle_deg > CEILING_DEG || !f.exact {
                    let sampled = if f.exact { "" } else { ", sampled" };
                    return format!("{name} leans {}° from the bed over {} mm², {} mm up{sampled}; ", f.angle_deg, f.area_mm2, f.height_mm);
                }
                let ceiling = format!("a {} mm² ceiling on {name}, {} mm over the bed,", f.area_mm2, f.height_mm);
                match self.bridge_of(f) {
                    Some(b) if b.hanging_mm2 > 0.0 => format!("{ceiling} is cut through where it would bridge {} mm: {}; ", b.span_mm, hangs(b)),
                    Some(b) => format!("{ceiling} bridges {} mm from wall to wall; ", b.span_mm),
                    None => format!("{ceiling} is {} mm across with no two walls to bridge between; ", f.span_mm),
                }
            })
            .unwrap_or_default();
        let others: Vec<String> = self
            .bridges
            .iter()
            .filter(|b| worst.is_none_or(|f| b.at != f.at))
            .map(|b| {
                format!(
                    "{} mm{} over a {} mm drop{}",
                    b.span_mm,
                    b.tag.as_deref().map(|t| format!(" on `{t}`")).unwrap_or_default(),
                    b.drop_mm,
                    if b.hanging_mm2 > 0.0 { format!(" ({} mm² hanging)", b.hanging_mm2) } else { String::new() }
                )
            })
            .collect();
        let bridges = if others.is_empty() { String::new() } else { format!("; other bridges: {}", others.join(", ")) };
        let support = self.support_mm3.map(|v| format!("; a support prism would hold {v} mm³")).unwrap_or_default();
        let turn = self.turned.as_ref().map(|t| {
            if t.unsupported_mm2 <= 0.0 {
                format!("turn it: .printedUp(\"{}\") leaves nothing facing down, on a {} mm² bed", t.up, t.bed_mm2)
            } else {
                format!("turn it: .printedUp(\"{}\") leaves {} mm² facing down on a {} mm² bed", t.up, t.unsupported_mm2, t.bed_mm2)
            }
        });
        // Measured where every solid the cut leaves stands and none is thinner than prints: nothing is said of a split that does not.
        let split = match self.split.as_ref().filter(|cut| self.open_ceiling().is_some() && cut.smallest_mm[2] >= MINIMUM_MM) {
            Some(cut) => {
                let leaves = if cut.unsupported_mm2 > 0.0 { format!("{} mm²", cut.unsupported_mm2) } else { "nothing".to_string() };
                let bodies = cut.under + cut.over;
                let sides: Vec<String> = [("under", cut.under), ("over", cut.over)].iter().filter(|(_, solids)| *solids > 1).map(|(side, solids)| format!("{side}.pieces({solids})")).collect();
                let calls = match sides.as_slice() {
                    [] => " makes".to_string(),
                    [one] => format!(" and {one} make"),
                    more => format!(", {} make", more.join(" and ")),
                };
                let smallest = if bodies > 2 { format!(", the smallest {} × {} × {} mm", cut.smallest_mm[0], cut.smallest_mm[1], cut.smallest_mm[2]) } else { String::new() };
                // What the pieces would be failed or flagged for once built, so it is not found one build later.
                let place = |at: [f64; 3]| format!("[{}, {}, {}]", at[0], at[1], at[2]);
                let thin = match (cut.knife_at, cut.skin.filter(|(mm, _)| *mm < MINIMUM_MM)) {
                    (Some(knife), Some((mm, skin))) => {
                        format!("; the cut leaves a knife edge at {} and a {mm} mm skin at {}, to blunt and to open or thicken", place(knife), place(skin))
                    }
                    (Some(knife), None) => format!("; the cut leaves a knife edge at {}, to blunt", place(knife)),
                    (None, Some((mm, skin))) => format!("; the cut leaves a {mm} mm skin at {}, to open or thicken", place(skin)),
                    (None, None) => String::new(),
                };
                // The plane is square to the way this body prints, which the call names unless that is +z.
                let up = match self.up.as_str() {
                    "+z" => String::new(),
                    axis if axis.starts_with('[') => format!(", {{ up: {axis} }}"),
                    axis => format!(", {{ up: \"{axis}\" }}"),
                };
                format!(
                    "split it at that ceiling: [under, over] = shape.splitAt({}{up}){calls} {bodies} bodies that leave {leaves} facing down, with {} mm² to join{smallest}{thin}",
                    cut.level_mm, cut.joint_mm2
                )
            }
            None => "split it where it overhangs".to_string(),
        };
        // Measured, like the turn: the same ceiling with its holes stepped over.
        let step = self
            .open_ceiling()
            .and_then(|f| self.bridge_of(f))
            .and_then(|b| b.stepped_mm2.filter(|left| *left < b.hanging_mm2))
            .map(|left| {
                // The square over a round hole leaves its corners on air, which this figure does not count.
                let leaves = if left > 0.0 { format!("{left} mm²") } else { "only the steps' corners".to_string() };
                format!("step the roof over its holes: .bridgeHoles() leaves {leaves} of that ceiling hanging")
            });
        // Measured on the solid .teardropHoles() builds, like the turn.
        let teardrop = self.teardrop.as_ref().and_then(|t| t.offer(self.unsupported_mm2));
        // A turn that leaves nothing changes no geometry, so it is read before a trick that does.
        let free_turn = self.turned.as_ref().is_some_and(|t| t.unsupported_mm2 <= 0.0);
        let measured = if free_turn { [turn, step, teardrop] } else { [step, teardrop, turn] };
        let ways: Vec<String> = measured
            .into_iter()
            .flatten()
            .chain([split, "redraw it so nothing hangs there".to_string(), "plan support there".to_string()])
            .collect();
        let no_axis = if self.turned.is_none() { " No axis it can stand on leaves less facing down." } else { "" };
        // Facing down is not hanging: a roof stepped over its holes faces down on every step and bridges on each.
        let all_bridged = self.overhanging_faces == self.overhangs.len() && self.overhangs.iter().all(|f| f.angle_deg <= CEILING_DEG && self.bridge_of(f).is_some());
        let carried = match round_tenth(self.bridges.iter().map(|b| b.hanging_mm2).sum()) {
            _ if !all_bridged => String::new(),
            hanging if hanging > 0.0 => format!(", all of it ceilings bridged from wall to wall but for {hanging} mm² that hangs"),
            _ => ", all of it ceilings bridged from wall to wall".to_string(),
        };
        Some(PrintFinding {
            kind: "overhang",
            what: format!(
                "{lead}body `{}` printed up {}{} has {} mm² facing down under {}° from the bed on {} face{}{carried}{}{}",
                self.body,
                self.up,
                if self.declared { "" } else { " (as drawn)" },
                self.unsupported_mm2,
                angle.deg,
                self.overhanging_faces,
                if self.overhanging_faces == 1 { "" } else { "s" },
                bridges,
                support
            ),
            fix: format!(
                "before changing the part, offer the user the choice of these with your pick, each one built and measured, not guessed: {}.{no_axis} {}",
                ways.join("; or "),
                measured_at(angle)
            ),
            body: Some(self.body.clone()),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: Some(self.unsupported_mm2),
            at: worst.map(|f| f.at),
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces: self.down_faces.clone(),
        })
    }
}

/// The overhang fix's last sentence: the angle measured at, and whose word it is.
fn measured_at(angle: OverhangAngle) -> String {
    if angle.stated {
        return format!("This is the geometry at {}° from the bed, the angle the brief states for the user's printer, not a verdict on the printer", angle.deg);
    }
    format!(
        "This is the geometry at the default {}° from the bed, not a verdict on the printer. If the user says what angle from the bed \
         their printer prints without support, brief({{ overhangFromBedDeg }}) measures at that; it is their word, never an angle chosen to clear this flag",
        angle.deg
    )
}

/// Where the print check's angle came from, as the reply says it.
fn angle_from(angle: OverhangAngle) -> &'static str {
    if angle.stated {
        "the brief's overhangFromBedDeg, the user's word on their printer"
    } else {
        "the default, the slicers' usual"
    }
}

/// One place the print check has something to say about.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct PrintFinding {
    /// `pieces` (a body in several), `floating` (pieces that start above
    /// the bed), `thin` (a wall or a feather), `collision` (a cut into a
    /// feature it was not for) or `overhang`; in `tricks`, `trick`.
    pub kind: &'static str,
    /// The finding in one sentence, with its measurement and where.
    pub what: String,
    /// What to change, in a sentence.
    pub fix: String,
    /// The named body it is in, for a part in several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// For `thin`: the wall's thickness, and `feather`, `wall`, `edge`, `corner` (a point an outline drew, which a slicer leaves off) or `thread` (a screw thread's own crest).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thin_kind: Option<&'static str>,
    /// For `collision`: the mm³ the cut took from the feature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed_mm3: Option<f64>,
    /// For `overhang`: the unsupported area in the body's print orientation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_mm2: Option<f64>,
    /// Where: a point on the surface, and for a wall the point opposite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opposite: Option<[f64; 3]>,
    /// The two features the material lies between, or the cut and the
    /// feature it took from: tags where there are tags, else the geometry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub between: Option<[String; 2]>,
    /// For `pieces`: each piece, largest first, the first `PIECES_LISTED`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<PieceReport>,
    /// For `overhang`: the faces it is about by their number in the part,
    /// the one `what` opens with first; for `trick`, the faces it made. For
    /// a window to light; a tool reply drops it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(skip)]
    pub faces: Vec<u32>,
}

/// One free-standing piece of a printed body, off the mesh, to its
/// `resolution_mm`.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct PieceReport {
    pub size: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub volume_mm3: f64,
    /// How far its lowest point sits above the body's bed, along the axis
    /// the body prints up: 0 on the bed.
    pub above_bed_mm: f64,
}

/// A printed body that is more than one piece, as it prints.
#[derive(Debug, Clone)]
pub struct BodyPieces {
    /// `None` for a part in one returned shape.
    pub body: Option<String>,
    pub up: [f64; 3],
    pub declared: bool,
    /// Every piece, largest first.
    pub pieces: Vec<PieceReport>,
    /// Within this of the bed is on it: the mesh's own resolution.
    pub tolerance_mm: f64,
}

impl BodyPieces {
    fn named(&self) -> String {
        self.body.as_deref().map_or_else(|| "the part".to_string(), |b| format!("body `{b}`"))
    }

    fn floating(&self) -> impl Iterator<Item = &PieceReport> {
        self.pieces.iter().filter(|p| p.above_bed_mm > self.tolerance_mm)
    }
}

/// Every printed body that is more than one piece, each piece measured off
/// the mesh in the orientation its body prints: the one `overhang` reports.
/// The counts already in the snapshot say which bodies to walk, so a part in
/// one piece costs nothing here.
pub fn pieces(snapshot: &EvaluationSnapshot, s: &parcad_occt::Success, overhang: &[Overhang]) -> Vec<BodyPieces> {
    let split = |o: &Overhang| match &o.body {
        None => snapshot.bodies > 1,
        Some(name) => snapshot.named_bodies.iter().any(|b| &b.name == name && b.pieces > 1),
    };
    let printed: Vec<&Overhang> = overhang.iter().filter(|o| split(o) && Holding::of(snapshot, o.body.as_deref()).is_none()).collect();
    if printed.is_empty() {
        return Vec::new();
    }
    let named = if s.bodies.is_empty() { Vec::new() } else { parcad_occt::body_meshes(s) };
    printed
        .into_iter()
        .filter_map(|o| {
            let whole;
            let mesh = match &o.body {
                None => {
                    let (vertices, triangles) = s.part_mesh();
                    whole = Tessellation { vertices, triangles, resolution_mm: s.deflection_mm }.weld(1e-3);
                    &whole
                }
                Some(name) => &named.iter().find(|(n, _)| n == name)?.1,
            };
            Some(BodyPieces {
                body: o.body.clone(),
                up: o.up,
                declared: o.declared,
                pieces: measure_pieces(mesh, o.up),
                tolerance_mm: s.deflection_mm.max(1e-3),
            })
        })
        .filter(|b| b.pieces.len() > 1)
        .collect()
}

fn measure_pieces(mesh: &Tessellation, up: [f64; 3]) -> Vec<PieceReport> {
    let point = |i: usize| mesh.vertices[i].map(f64::from);
    let height = |p: [f64; 3]| p[0] * up[0] + p[1] * up[1] + p[2] * up[2];
    let pieces = mesh.pieces();
    let lowest: Vec<f64> = pieces
        .iter()
        .map(|p| p.vertices.iter().map(|&i| height(point(i))).fold(f64::INFINITY, f64::min))
        .collect();
    let bed = lowest.iter().copied().fold(f64::INFINITY, f64::min);
    pieces
        .iter()
        .zip(lowest)
        .map(|(piece, low)| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for &i in &piece.vertices {
                let p = point(i);
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            PieceReport {
                size: round_point([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]),
                bounds_min: round_point(lo),
                bounds_max: round_point(hi),
                volume_mm3: round_mm(piece.volume_mm3),
                above_bed_mm: round_mm(low - bed),
            }
        })
        .collect()
}

/// ` Each spans the whole part in y (240 mm), side by side along x and z.` when
/// every piece spans the body on some axes: what parts them runs right through.
fn side_by_side(body: &BodyPieces) -> String {
    const AXES: [&str; 3] = ["x", "y", "z"];
    let near = |a: f64, b: f64| (a - b).abs() <= body.tolerance_mm + 0.01;
    let spanned: Vec<usize> = (0..3)
        .filter(|&k| {
            let lo = body.pieces.iter().map(|p| p.bounds_min[k]).fold(f64::INFINITY, f64::min);
            let hi = body.pieces.iter().map(|p| p.bounds_max[k]).fold(f64::NEG_INFINITY, f64::max);
            body.pieces.iter().all(|p| near(p.bounds_min[k], lo) && near(p.bounds_max[k], hi))
        })
        .collect();
    if spanned.is_empty() || spanned.len() == 3 {
        return String::new();
    }
    let axes: Vec<&str> = spanned.iter().map(|&k| AXES[k]).collect();
    let sizes: Vec<String> = spanned.iter().map(|&k| body.pieces[0].size[k].to_string()).collect();
    let along: Vec<&str> = (0..3).filter(|k| !spanned.contains(k)).map(|k| AXES[k]).collect();
    format!(
        " Each spans the whole {} in {} ({} mm), side by side along {}.",
        if body.body.is_none() { "part" } else { "body" },
        axes.join(" and "),
        sizes.join(" and "),
        along.join(" and ")
    )
}

/// `14 x 240 x 6 mm from [-120, -120, 0] to [-106, 120, 6]`.
fn placed(p: &PieceReport) -> String {
    let [a, b, c] = p.size;
    let [x0, y0, z0] = p.bounds_min;
    let [x1, y1, z1] = p.bounds_max;
    format!("{a} x {b} x {c} mm from [{x0}, {y0}, {z0}] to [{x1}, {y1}, {z1}]")
}

impl PrintFinding {
    /// A body in several pieces: a slicer prints each apart. Failed for the
    /// one shape a script returns unnamed; flagged for a named body, since
    /// naming is how a script says it means several.
    fn pieces(body: &BodyPieces) -> Self {
        let n = body.pieces.len();
        let floating = body.floating().count();
        let next = body.pieces.get(1).map(|p| format!("; next {}", placed(p))).unwrap_or_default();
        let listed = if n > PIECES_LISTED { format!("the largest {PIECES_LISTED} are") } else { "each is".to_string() };
        let off_bed = match floating {
            0 => String::new(),
            1 => ", and 1 starts above the bed".to_string(),
            k => format!(", and {k} start above the bed"),
        };
        let (said, fix) = match body.body {
            None => (
                "not one: nothing joins them, so it prints as",
                "join each piece to what it belongs on: overlap a placed shape into the one that carries it, and stop a cut before it runs through the part; pieces meant to print apart go in a named body, return { clips } or { a, b }",
            ),
            Some(_) => (
                "which print as",
                "nothing to change if they are meant apart; if not, join each piece to what it belongs on: overlap a placed shape into the one that carries it, and stop a cut before it runs through the part",
            ),
        };
        Self {
            kind: "pieces",
            what: format!(
                "{} is {n} separate pieces, {said} {n} parts{off_bed}.{} Largest {}{next}; {listed} in `pieces`",
                body.named(),
                side_by_side(body),
                placed(&body.pieces[0]),
            ),
            fix: fix.into(),
            body: body.body.clone(),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: body.pieces.iter().take(PIECES_LISTED).cloned().collect(),
            faces: Vec::new(),
        }
    }

    /// Pieces that start above the bed: nothing is under them to print on.
    fn floating(body: &BodyPieces) -> Option<Self> {
        let floating: Vec<&PieceReport> = body.floating().collect();
        let largest = *floating.first()?;
        let low = floating.iter().map(|p| p.above_bed_mm).fold(f64::INFINITY, f64::min);
        let high = floating.iter().map(|p| p.above_bed_mm).fold(f64::NEG_INFINITY, f64::max);
        let heights = if low == high { format!("{low} mm") } else { format!("{low} to {high} mm") };
        let (starts, them, which) = if floating.len() == 1 { ("starts", "it", "it is") } else { ("start", "them", "the largest is") };
        Some(Self {
            kind: "floating",
            what: format!(
                "{} of the {} pieces of {} {starts} {heights} above the bed printed up {}{}, with nothing under {them} to print on: {which} {}",
                floating.len(),
                body.pieces.len(),
                body.named(),
                up_name(body.up),
                if body.declared { "" } else { " (as drawn)" },
                placed(largest),
            ),
            fix: "move each down into what should carry it, overlapping it a little; a piece meant to print apart is a named body, which prints on its own bed".into(),
            body: body.body.clone(),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces: Vec::new(),
        })
    }

    fn thin(sample: &ThicknessSample, snapshot: &EvaluationSnapshot) -> Self {
        let name = |tags: &[String], surface: &Option<String>| {
            telling(tags, snapshot)
                .map(|t| format!("`{t}`"))
                .or_else(|| surface.clone())
                .unwrap_or_else(|| "a face".to_string())
        };
        let a = name(&sample.tags, &sample.surface);
        let b = name(&sample.opposite_tags, &sample.opposite_surface);
        let at = round_point(sample.at);
        let body = sample.body.as_deref().map(|b| format!(" in body `{b}`")).unwrap_or_default();
        let cut_square = (sample.thread == Some(ThreadReading::End)).then_some(THREAD_END_FIX);
        let (thin_kind, what, fix) = match sample.kind {
            ThinKind::Feather => (
                "feather",
                format!(
                    "material thins to 0 mm where {a} meets {b} at {}°{body}, at [{}, {}, {}]{}",
                    sample.wedge_deg.map(|d| format!("{:.1}", d)).unwrap_or_else(|| "a shallow angle".into()),
                    at[0], at[1], at[2],
                    extent(sample)
                ),
                "a cut grazed a feature: move or shrink one so the two faces no longer meet, or leave the sliver out; a knife edge that is meant needs allow_failing with the reason",
            ),
            ThinKind::Wall => (
                "wall",
                format!(
                    "a {} mm wall between {a} and {b}{body}, at [{}, {}, {}]{}",
                    round_mm(sample.thickness_mm), at[0], at[1], at[2], extent(sample)
                ),
                "thicken the material between these two faces, or move the feature that thinned it",
            ),
            ThinKind::Edge => (
                "edge",
                format!("{} mm beside a sharp edge between {a} and {b}{body}", round_mm(sample.thickness_mm)),
                "every sharp edge reads thin beside itself; nothing to change",
            ),
        };
        Self {
            kind: "thin",
            what,
            fix: cut_square.unwrap_or(fix).into(),
            body: sample.body.clone(),
            thickness_mm: Some(round_mm(sample.thickness_mm)),
            thin_kind: Some(thin_kind),
            removed_mm3: None,
            unsupported_mm2: None,
            at: Some(at),
            opposite: Some(round_point(sample.opposite)),
            between: Some([a, b]),
            pieces: Vec::new(),
            faces: Vec::new(),
        }
    }

    /// A body's drawn corners in plan, as one line: how many, how much of a
    /// point the slicer leaves off at most, and the sharpest of them.
    fn corners(list: &[(&ThicknessSample, DrawnCorner)], snapshot: &EvaluationSnapshot) -> Self {
        let (sharpest, _) = list.iter().min_by(|a, b| a.0.wedge_deg.unwrap_or(0.0).total_cmp(&b.0.wedge_deg.unwrap_or(0.0))).expect("one corner at least");
        let most = list.iter().map(|(_, c)| c.tip_mm).fold(0.0, f64::max);
        let mut finding = Self::thin(sharpest, snapshot);
        let [a, b] = finding.between.clone().unwrap_or_default();
        let at = finding.at.unwrap_or_default();
        let body = sharpest.body.as_deref().map(|b| format!(" of body `{b}`")).unwrap_or_default();
        let count = if list.len() == 1 { "a corner".to_string() } else { format!("{} corners", list.len()) };
        finding.what = format!(
            "{count}{body} drawn sharper than a nozzle lays: in every layer the slicer stops up to {} mm short of the point, the sharpest {}° where {a} meets {b} at [{}, {}, {}]",
            round_mm(most),
            sharpest.wedge_deg.map(|d| format!("{d:.1}")).unwrap_or_else(|| "?".into()),
            at[0], at[1], at[2],
        );
        finding.fix = "nothing to change unless a point matters; round it in the outline to print it whole".into();
        finding.thin_kind = Some("corner");
        finding
    }

    /// A screw thread's own tooth, whose crest is narrower than a nozzle lays.
    fn tooth(sample: &ThicknessSample, crest: ToothCrest, snapshot: &EvaluationSnapshot) -> Self {
        let mut finding = Self::thin(sample, snapshot);
        let at = finding.at.unwrap_or_default();
        let body = sample.body.as_deref().map(|b| format!(" in body `{b}`")).unwrap_or_default();
        finding.what = format!(
            "a screw thread's crest{body} is {} mm wide, under the {FLOOR_MM} mm a nozzle lays: up to {} of its tooth's {} mm is left off, at [{}, {}, {}]",
            round_mm(crest.width_mm),
            round_mm(crest.lost_mm),
            round_mm(crest.depth_mm),
            at[0], at[1], at[2],
        );
        finding.fix = if crest.holds() {
            "nothing to change: over half the tooth prints; a coarser pitch keeps more of it"
        } else {
            "under half the tooth prints, too little to hold: use a coarser pitch (M4 x 0.7 is the finest standard size that keeps half), or a bought screw in holeFor(size, depth, { fit: \"self-tap\" })"
        }
        .into();
        finding.thin_kind = Some("thread");
        finding
    }

    /// A body that is not printed, in several pieces: one sheet part or one
    /// bought part is one solid, so a split is a cut that ran through it.
    fn split_unprinted(body: &crate::BodyReport) -> Self {
        let what = body.made.as_deref().or(body.bought.as_deref()).unwrap_or("not printed");
        Self {
            kind: "pieces",
            what: format!("body `{}` ({what}) is {} separate pieces", body.name, body.pieces),
            fix: "a cut ran through it, or two parts share one body: stop the cut short, or give each part its own body".into(),
            body: Some(body.name.clone()),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces: Vec::new(),
        }
    }

    fn collision(c: &Collision) -> Self {
        let body = c.body.as_deref().map(|b| format!(" in body `{b}`")).unwrap_or_default();
        Self {
            kind: "collision",
            what: format!(
                "`{}` cuts `{}` by {} mm³ at [{}, {}, {}]{body}, besides `{}`, which it is for",
                c.cut, c.feature, c.removed_mm3, c.at[0], c.at[1], c.at[2], c.target
            ),
            fix: "move or shorten the cut so it stops at its target, or accept the nick with a reason".into(),
            body: c.body.clone(),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: Some(c.removed_mm3),
            unsupported_mm2: None,
            at: Some(c.at),
            opposite: None,
            between: Some([c.cut.clone(), c.feature.clone()]),
            pieces: Vec::new(),
            faces: Vec::new(),
        }
    }
}

/// How far a grouped reading runs, when it groups more than one sample.
fn extent(sample: &ThicknessSample) -> String {
    match sample.extent_mm {
        Some(e) if sample.samples > 1 => {
            let e = round_point(e);
            format!(", over {} x {} x {} mm", e[0], e[1], e[2])
        }
        _ => String::new(),
    }
}

/// What a body that is not printed is held to instead of a printer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Holding {
    /// Cut from a sheet (`.made(sheet(t))`): a wall under the floor fails,
    /// as does an edge sharper than a saw bevels; nothing else about
    /// printing applies.
    Sheet,
    /// Bought (`.bought()`): its shape stands in for a catalogue part, so
    /// none of it is judged.
    Bought,
}

impl Holding {
    /// `None` for a body that prints, and for the one shape a script returns.
    fn of(snapshot: &EvaluationSnapshot, body: Option<&str>) -> Option<Self> {
        let report = snapshot.named_bodies.iter().find(|b| Some(b.name.as_str()) == body)?;
        if report.made.is_some() {
            Some(Holding::Sheet)
        } else if report.bought.is_some() {
            Some(Holding::Bought)
        } else {
            None
        }
    }

    fn fails(self, sample: &ThicknessSample) -> bool {
        match self {
            Holding::Bought => false,
            Holding::Sheet => match sample.kind {
                ThinKind::Wall => sample.thickness_mm < FLOOR_MM,
                ThinKind::Feather => sample.wedge_deg.is_none_or(|w| w < SAW_WEDGE_DEG - 0.5),
                ThinKind::Edge => false,
            },
        }
    }
}

/// The reply's line on bodies the check does not hold to a printer.
fn not_printed(snapshot: &EvaluationSnapshot) -> Option<String> {
    let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
    for b in &snapshot.named_bodies {
        let label = match (&b.made, &b.bought) {
            (Some(made), _) => format!("made as {made}"),
            (None, Some(_)) => "bought".to_string(),
            _ => continue,
        };
        match groups.iter_mut().find(|(l, _)| *l == label) {
            Some((_, names)) => names.push(&b.name),
            None => groups.push((label, vec![&b.name])),
        }
    }
    if groups.is_empty() {
        return None;
    }
    let named = |names: &[&str]| match names {
        [one] => format!("`{one}`"),
        [first, .., last] => format!("{} bodies, `{first}` to `{last}`", names.len()),
        [] => String::new(),
    };
    let listed: Vec<String> = groups.iter().map(|(label, names)| format!("{} {label}", named(names))).collect();
    Some(format!(
        "{}: not judged as prints. A body cut from a sheet fails only for a wall under floor_mm or \
         an edge sharper than a saw's {SAW_WEDGE_DEG}° bevel; a bought body is not judged; both are \
         still in named_bodies and between_bodies",
        listed.join("; ")
    ))
}

/// A feather, or a sliver at the point of a wedge, that is a corner one
/// outline drew, standing the way the part prints, whose point a slicer
/// leaves off by at most [`CORNER_MAX_TIP_MM`]:
/// every layer has the same point and stops that far short of it, nothing
/// comes loose and no two spaces join. A cut that grazed a feature joins
/// faces of two makers and is never one (`DrawnCorner`).
fn corner_in_plan(sample: &ThicknessSample, overhang: &[Overhang]) -> Option<DrawnCorner> {
    let corner = sample.corner.filter(|c| sample.kind != ThinKind::Edge && c.tip_mm <= CORNER_MAX_TIP_MM)?;
    let up = overhang.iter().find(|o| o.body == sample.body)?.up;
    let along: f64 = (0..3).map(|i| corner.along[i] * up[i]).sum();
    (along.abs() >= CORNER_UP_DEG.to_radians().cos()).then_some(corner)
}

/// What a thread's square end is told: the ends that are not.
const THREAD_END_FIX: &str = "the thread is cut square here, so its tooth runs out to a knife edge: chamfer that end in the call that made it, threadedRod(size, length, { chamfer: \"top\" }), \"bottom\", or true for both; threadedHole(size, depth, { chamfer: true }) opens the mouth the same way. Where a later cut took the end off, finish the thread short of that cut";

/// A thread's crest against the nozzle: how much of the tooth it leaves off.
#[derive(Debug, Clone, Copy)]
struct ToothCrest {
    width_mm: f64,
    lost_mm: f64,
    depth_mm: f64,
}

impl ToothCrest {
    /// `None` for a reading that is not a tooth's. The flanks lean 30°, so the
    /// tooth is [`FLOOR_MM`] wide `(floor - crest) / (2 tan 30°)` below its crest.
    fn of(sample: &ThicknessSample) -> Option<Self> {
        let Some(ThreadReading::Tooth { depth_mm }) = sample.thread else { return None };
        let width_mm = sample.thickness_mm / 3f64.sqrt();
        let lost_mm = ((FLOOR_MM - width_mm) * 3f64.sqrt() / 2.0).clamp(0.0, depth_mm);
        Some(Self { width_mm, lost_mm, depth_mm })
    }

    /// Whether at least half the tooth's depth is laid.
    fn holds(&self) -> bool {
        self.lost_mm <= self.depth_mm / 2.0
    }
}

/// Whether a feather is the outline of the first layer: its seam is on the
/// bed where it is sharpest and one of its faces lies on the bed there, as
/// under a cone standing on its base. The nozzle lays that line whole and the
/// material widens above it.
fn outlines_first_layer(sample: &ThicknessSample, overhang: &[Overhang]) -> bool {
    let (ThinKind::Feather, Some(wedge)) = (sample.kind, sample.wedge_deg) else {
        return false;
    };
    let Some(stands) = overhang.iter().find(|o| o.body == sample.body) else {
        return false;
    };
    let up = stands.up;
    let along = |p: [f64; 3]| p[0] * up[0] + p[1] * up[1] + p[2] * up[2];
    let rise = along(sample.inward).clamp(-1.0, 1.0).asin().to_degrees();
    (along(sample.at) - stands.bed_level_mm).abs() <= ON_BED_MM && (rise - wedge / 2.0).abs() <= ON_BED_DEG
}

/// Judge the part. `pieces` is [`pieces`] of the same build. `sweep` runs the
/// thickness sweep at the threshold given and is called once; `None` for a
/// surface, which has no material to be thick and nothing to print.
pub fn judge(
    snapshot: &EvaluationSnapshot,
    angle: OverhangAngle,
    overhang: &[Overhang],
    pieces: &[BodyPieces],
    sweep: &mut dyn FnMut(f64, usize) -> Result<ThicknessResult, String>,
) -> Result<Option<PrintCheck>, String> {
    if snapshot.kind == "surface" {
        return Ok(None);
    }
    let result = sweep(MINIMUM_MM, SAMPLES)?;
    let mut failed = Vec::new();
    let mut flagged = Vec::new();
    let mut seen: Vec<[f64; 3]> = Vec::new();
    let judged = |sample: &ThicknessSample| match Holding::of(snapshot, sample.body.as_deref()) {
        None => !outlines_first_layer(sample, overhang),
        Some(holding) => holding.fails(sample),
    };
    let mut corners: Vec<(&ThicknessSample, DrawnCorner)> = Vec::new();
    let mut teeth: Vec<PrintFinding> = Vec::new();
    for sample in result.thin_spots.iter().chain(result.min.iter()) {
        if sample.kind == ThinKind::Edge || sample.thickness_mm >= MINIMUM_MM || seen.contains(&sample.at) || !judged(sample) {
            continue;
        }
        seen.push(sample.at);
        if let Some(corner) = corner_in_plan(sample, overhang).filter(|_| Holding::of(snapshot, sample.body.as_deref()).is_none()) {
            corners.push((sample, corner));
            continue;
        }
        if let Some(crest) = ToothCrest::of(sample).filter(|_| Holding::of(snapshot, sample.body.as_deref()).is_none()) {
            if crest.lost_mm > 0.0 {
                let finding = PrintFinding::tooth(sample, crest, snapshot);
                if crest.holds() { teeth.push(finding) } else { failed.push(finding) }
            }
            continue;
        }
        let finding = PrintFinding::thin(sample, snapshot);
        if sample.thickness_mm < FLOOR_MM {
            failed.push(finding);
        } else {
            flagged.push(finding);
        }
    }
    failed.sort_by(|a, b| a.thickness_mm.partial_cmp(&b.thickness_mm).unwrap_or(std::cmp::Ordering::Equal));
    flagged.sort_by(|a, b| a.thickness_mm.partial_cmp(&b.thickness_mm).unwrap_or(std::cmp::Ordering::Equal));
    let thinnest = failed.first().or(flagged.first()).cloned().or_else(|| {
        result
            .min
            .as_ref()
            .filter(|m| {
                m.kind != ThinKind::Edge && Holding::of(snapshot, m.body.as_deref()).is_none() && !outlines_first_layer(m, overhang) && corner_in_plan(m, overhang).is_none() && ToothCrest::of(m).is_none()
            })
            .map(|m| PrintFinding::thin(m, snapshot))
    });
    // Every drawn corner of a body as one line, after the walls a nozzle lays thin.
    let mut by_body: Vec<(Option<&str>, Vec<(&ThicknessSample, DrawnCorner)>)> = Vec::new();
    for (sample, corner) in corners {
        match by_body.iter_mut().find(|(b, _)| *b == sample.body.as_deref()) {
            Some((_, list)) => list.push((sample, corner)),
            None => by_body.push((sample.body.as_deref(), vec![(sample, corner)])),
        }
    }
    let corner_lines: Vec<PrintFinding> = by_body.iter().map(|(_, list)| PrintFinding::corners(list, snapshot)).collect();
    // The thinnest is a wall when there is one, and the corners when they are all there is.
    let thinnest = thinnest.or_else(|| corner_lines.first().or(teeth.first()).cloned());
    flagged.extend(corner_lines);
    flagged.extend(teeth);
    // A part in pieces is read before anything about its walls: first in
    // each list.
    let mut split = Vec::new();
    let mut named = Vec::new();
    for body in pieces {
        if body.body.is_none() {
            split.push(PrintFinding::pieces(body));
        } else {
            named.push(PrintFinding::pieces(body));
        }
        split.extend(PrintFinding::floating(body));
    }
    // A body made another way is still one piece or a defect; it has no bed
    // for a piece to float above.
    named.extend(
        snapshot
            .named_bodies
            .iter()
            .filter(|b| b.pieces > 1 && Holding::of(snapshot, Some(&b.name)).is_some())
            .map(PrintFinding::split_unprinted),
    );
    failed.splice(0..0, split);
    let named_count = named.len();
    flagged.splice(0..0, named);
    flagged.extend(snapshot.collisions.iter().map(PrintFinding::collision));
    let bodies: Vec<BodyPrint> =
        overhang.iter().filter(|o| Holding::of(snapshot, o.body.as_deref()).is_none()).map(|o| BodyPrint::of(o, snapshot)).collect();
    debug_assert!(overhang.iter().all(|o| o.threshold_deg == angle.deg), "the worker measured at another angle than the doc states");
    // A ceiling on air is read before any wall: a thin wall is laid, and this is not.
    let (open, leaning): (Vec<&BodyPrint>, Vec<&BodyPrint>) = bodies.iter().partition(|b| b.open_ceiling().is_some());
    flagged.splice(named_count..named_count, open.iter().filter_map(|b| b.finding(angle)));
    flagged.extend(leaning.iter().filter_map(|b| b.finding(angle)));
    let unlisted = failed.len().saturating_sub(LISTED) + flagged.len().saturating_sub(LISTED);
    failed.truncate(LISTED);
    flagged.truncate(LISTED);
    Ok(Some(PrintCheck {
        verdict: if !failed.is_empty() {
            "failed"
        } else if !flagged.is_empty() {
            "flagged"
        } else {
            "passed"
        },
        failed,
        flagged,
        tricks: Vec::new(),
        unlisted,
        thinnest,
        bodies,
        not_printed: not_printed(snapshot),
        floor_mm: FLOOR_MM,
        minimum_mm: MINIMUM_MM,
        overhang_deg: angle.deg,
        overhang_deg_from: angle_from(angle),
        samples: result.samples,
        note: "`failed` is material under floor_mm, a returned shape in several pieces or a piece \
               above its bed: export_part, save_project and a saving edit_part refuse it unless \
               allow_failing gives the reason. `flagged` may not print as drawn, the likeliest to fail \
               first: a named body in pieces, a ceiling on air, a wall under minimum_mm, a cut into \
               another feature, overhang under overhang_deg. `passed` found none of these and \
               measured nothing else. `tricks` are ops in the script that changed the shape so it prints, \
               listed under any verdict: the user's choice, not a fix. A part is done when this is \
               `passed` or the user has been told each flag left, and has been told of a trick you \
               added: say the first and its fix once, and change the part on their yes",
    }))
}

/// The two verdicts a build carries, in the order a reader should meet
/// them: the author's `checks` first, and `print_check` first only when it
/// alone fails — the failing verdict is the first thing in the reply, and
/// when both fail both are named at the top.
#[derive(Debug, Clone, Default, schemars::JsonSchema)]
pub struct Verdicts {
    /// The part's own checks, judged on this build; absent when the script
    /// carries none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<ChecksReport>,
    /// What the part is for, judged on this build — or, with no `brief()` in
    /// the script, the one line saying its size is measured against nothing.
    /// Absent only for a surface, which has neither size nor volume to judge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<crate::BriefReport>,
    /// Whether the part prints; absent for a surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_check: Option<PrintCheck>,
    /// The second task, for a part none of whose edges is finished. Written
    /// only when no verdict above fails: a part that does not yet do its job
    /// is not asked how it looks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<crate::FormReport>,
    /// Alike holes that stand unmirrored: flagged until the brief says they
    /// are meant. Absent for a part with none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symmetry: Option<crate::SymmetryReport>,
    /// A pin pressed into a printed bore past what the filament allows.
    /// Written, like `form`, only when no verdict above fails.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub press_fit: Option<crate::PressFitReport>,
}

impl Verdicts {
    /// These for a reader with no part in front of it: each finding without
    /// the faces a window lights.
    pub fn unlit(mut self) -> Self {
        if let Some(print) = &mut self.print_check {
            for finding in print.failed.iter_mut().chain(&mut print.flagged).chain(&mut print.tricks) {
                finding.faces.clear();
            }
        }
        for pair in self.symmetry.iter_mut().flat_map(|symmetry| &mut symmetry.unmirrored) {
            pair.faces.clear();
        }
        self
    }

    /// Every verdict that fails, as one sentence each: the check and its
    /// measurement, or the print finding and where.
    pub fn failing(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .checks
            .iter()
            .flat_map(|report| report.failed.iter().map(|f| f.sentence()))
            .collect();
        out.extend(self.brief.iter().filter(|b| b.failing()).map(|b| b.verdict.clone()));
        out.extend(self.print_check.iter().flat_map(|p| p.failed.iter().map(|f| f.what.clone())));
        out
    }

    pub fn brief_failing(&self) -> bool {
        self.brief.as_ref().is_some_and(crate::BriefReport::failing)
    }

    pub fn checks_failing(&self) -> bool {
        self.checks.as_ref().is_some_and(ChecksReport::failing)
    }

    pub fn print_failing(&self) -> bool {
        self.print_check.as_ref().is_some_and(|p| !p.failed.is_empty())
    }
}

/// A failing verdict is the first thing in the reply, and among those that
/// fail — or those that do not — the order is the one a reader wants: what
/// the author asked of the part, what the part is for, then whether it
/// prints.
impl Serialize for Verdicts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let present: [(&str, bool, bool); 3] = [
            ("checks", self.checks.is_some(), self.checks_failing()),
            ("brief", self.brief.is_some(), self.brief_failing()),
            ("print_check", self.print_check.is_some(), self.print_failing()),
        ];
        let form = self.form.as_ref().filter(|_| self.failing().is_empty());
        let press_fit = self.press_fit.as_ref().filter(|_| self.failing().is_empty());
        let written = present.iter().filter(|(_, here, _)| *here).count()
            + usize::from(self.symmetry.is_some())
            + usize::from(form.is_some())
            + usize::from(press_fit.is_some());
        let mut map = serializer.serialize_map(Some(written))?;
        for failing in [true, false] {
            for (key, here, fails) in present.iter().filter(|(_, here, fails)| *here && *fails == failing) {
                let _ = (here, fails);
                match *key {
                    "checks" => map.serialize_entry(key, self.checks.as_ref().expect("checks"))?,
                    "brief" => map.serialize_entry(key, self.brief.as_ref().expect("brief"))?,
                    _ => map.serialize_entry(key, self.print_check.as_ref().expect("print_check"))?,
                }
            }
        }
        if let Some(symmetry) = &self.symmetry {
            map.serialize_entry("symmetry", symmetry)?;
        }
        if let Some(form) = form {
            map.serialize_entry("form", form)?;
        }
        if let Some(press_fit) = press_fit {
            map.serialize_entry("press_fit", press_fit)?;
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FailedCheck;

    fn sample(kind: ThinKind, thickness_mm: f64, tags: (&str, &str), body: Option<&str>) -> ThicknessSample {
        ThicknessSample {
            thickness_mm,
            at: [thickness_mm, 2.0, 3.0],
            opposite: [thickness_mm, 2.0, 3.0 + thickness_mm],
            inward: [0.0, 0.0, 1.0],
            tags: vec![tags.0.to_string()],
            opposite_tags: vec![tags.1.to_string()],
            body: body.map(str::to_owned),
            kind,
            wedge_deg: (kind == ThinKind::Feather).then_some(15.0),
            surface: None,
            opposite_surface: None,
            faces: (0, 1),
            samples: 1,
            extent_mm: None,
            span: None,
            corner: None,
            thread: None,
        }
    }

    fn sweep_of(spots: Vec<ThicknessSample>) -> impl FnMut(f64, usize) -> Result<ThicknessResult, String> {
        move |threshold, samples| {
            assert_eq!((threshold, samples), (MINIMUM_MM, SAMPLES));
            Ok(ThicknessResult {
                samples: 1234,
                discarded: 0,
                min: spots.first().cloned(),
                below_threshold: spots.len(),
                below_threshold_at_edges: 0,
                thin_spots: spots.clone(),
                spacing_mm: 0.5,
                edges_checked: 3,
                face_pairs_checked: 2,
                surfaces_skipped: Vec::new(),
            })
        }
    }

    fn snapshot() -> EvaluationSnapshot {
        let mut s = crate::checks::tests::snapshot(Vec::new());
        s.collisions = vec![Collision {
            cut: "grille".into(),
            target: "top".into(),
            feature: "boss".into(),
            removed_mm3: 2.274,
            at: [4.0, 0.0, 6.75],
            extent_mm: [2.8, 2.5, 1.5],
            body: None,
        }];
        s
    }

    /// M8's crest is P/8 = 0.156 mm wide and most of the tooth under it
    /// prints; under M3's 0.0625 mm crest most of it does not; M40 x 3's is
    /// wider than a nozzle's line and says nothing. A real wall still fails.
    #[test]
    fn a_threads_tooth_is_judged_by_how_much_of_it_is_laid() {
        let tooth = |pitch: f64| ThicknessSample {
            wedge_deg: Some(59.9),
            thread: Some(ThreadReading::Tooth { depth_mm: 0.541266 * pitch }),
            ..sample(ThinKind::Wall, 3f64.sqrt() * pitch / 8.0, ("bolt", "bolt"), None)
        };
        let judged = |s: ThicknessSample| {
            let mut snapshot = snapshot();
            snapshot.collisions.clear();
            judge(&snapshot, OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(vec![s])).unwrap().unwrap()
        };
        let m8 = judged(tooth(1.25));
        assert_eq!((m8.verdict, m8.flagged.len(), m8.flagged[0].thin_kind), ("flagged", 1, Some("thread")));
        assert!(m8.flagged[0].what.contains("0.156 mm wide") && m8.flagged[0].what.contains("up to 0.124 of its tooth's 0.677 mm"), "{}", m8.flagged[0].what);
        let m4 = judged(tooth(0.7));
        assert_eq!(m4.verdict, "flagged");
        let m3 = judged(tooth(0.5));
        assert_eq!(m3.verdict, "failed");
        assert!(m3.failed[0].fix.contains("M4 x 0.7"), "{}", m3.failed[0].fix);
        let jar = judged(tooth(3.0));
        assert_eq!((jar.verdict, jar.thinnest.is_none()), ("passed", true));
        let wall = judged(ThicknessSample { thread: None, ..tooth(1.25) });
        assert_eq!((wall.verdict, wall.failed[0].thin_kind), ("failed", Some("wall")));
    }

    #[test]
    fn a_thread_cut_square_is_told_to_chamfer_the_end() {
        let end = ThicknessSample { wedge_deg: Some(30.1), thread: Some(ThreadReading::End), ..sample(ThinKind::Feather, 0.0, ("rod", "rod"), None) };
        let check = judge(&snapshot(), OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(vec![end])).unwrap().unwrap();
        assert_eq!(check.verdict, "failed");
        assert!(check.failed[0].fix.contains("{ chamfer: \"top\" }") && check.failed[0].fix.contains("threadedHole"), "{}", check.failed[0].fix);
    }

    /// A cone standing on its base: the rim of the base encloses 51° of
    /// material and is the first layer's outline. The same rim a millimetre
    /// up, or with neither face on the bed, is still a feather.
    #[test]
    fn the_outline_of_the_first_layer_is_not_a_feather() {
        let rim = |z: f64, rise_deg: f64| ThicknessSample {
            wedge_deg: Some(51.3),
            inward: [rise_deg.to_radians().cos(), 0.0, rise_deg.to_radians().sin()],
            at: [10.0, 0.0, z],
            ..sample(ThinKind::Feather, 0.0, ("base", "wall"), None)
        };
        let stands = Overhang { bed_level_mm: -5.0, ..as_drawn() };
        let failed = |spot: ThicknessSample| {
            let check = judge(&snapshot(), OverhangAngle::DEFAULT, std::slice::from_ref(&stands), &[], &mut sweep_of(vec![spot])).unwrap().unwrap();
            (check.failed.len(), check.thinnest.is_some())
        };
        assert_eq!(failed(rim(-5.0, 25.65)), (0, false));
        assert_eq!(failed(rim(-4.0, 25.65)), (1, true));
        assert_eq!(failed(rim(-5.0, 90.0)), (1, true));
    }

    /// A corner one outline drew, standing the way the part prints, whose
    /// point the slicer leaves off by under a millimetre, is one flagged line
    /// for all such corners of the body. Lying across the layers, losing more
    /// than a millimetre, or carrying no drawn corner at all, it still fails.
    #[test]
    fn a_drawn_corner_in_plan_is_flagged_and_anything_else_sharp_still_fails() {
        let point = |x: f64, along: [f64; 3], tip_mm: f64| ThicknessSample {
            wedge_deg: Some(36.0),
            at: [x, 0.0, 1.5],
            corner: Some(DrawnCorner { along, tip_mm }),
            ..sample(ThinKind::Feather, 0.0, ("star", "star"), None)
        };
        let judged = |spots: Vec<ThicknessSample>| judge(&snapshot(), OverhangAngle::DEFAULT, &[as_drawn()], &[], &mut sweep_of(spots)).unwrap().unwrap();
        let star = judged(vec![point(0.0, [0.0, 0.0, 1.0], 0.46), point(10.0, [0.0, 0.0, -1.0], 0.46), point(20.0, [0.0, 0.0, 1.0], 0.3)]);
        // The snapshot's own collision flags beside it.
        let corners: Vec<&PrintFinding> = star.flagged.iter().filter(|f| f.thin_kind == Some("corner")).collect();
        assert_eq!((star.verdict, star.failed.len(), corners.len()), ("flagged", 0, 1));
        assert!(corners[0].what.starts_with("3 corners drawn sharper than a nozzle lays"), "{}", corners[0].what);
        assert!(corners[0].what.contains("up to 0.46 mm short of the point"), "{}", corners[0].what);
        assert!(star.thinnest.as_ref().is_some_and(|t| t.thin_kind == Some("corner")));
        for wrong in [point(0.0, [1.0, 0.0, 0.0], 0.46), point(0.0, [0.0, 0.0, 1.0], 1.2), ThicknessSample { corner: None, ..point(0.0, [0.0, 0.0, 1.0], 0.46) }] {
            let check = judged(vec![wrong]);
            assert_eq!((check.verdict, check.failed[0].thin_kind), ("failed", Some("feather")));
        }
        assert_eq!(parcad_occt::protocol::CORNER_TIP_WIDTH_MM, FLOOR_MM, "a drawn corner's point is measured at the floor");
    }

    /// The desk stand's two defects: a feather fails, a collision flags, and
    /// each names its two features and where.
    #[test]
    fn a_feather_fails_and_a_collision_flags_each_naming_two_features() {
        let spots = vec![
            sample(ThinKind::Feather, 0.0, ("cable", "slot"), Some("stand")),
            sample(ThinKind::Wall, 0.5, ("lip", "floor"), Some("stand")),
            sample(ThinKind::Edge, 0.2, ("slab", "slab"), Some("stand")),
        ];
        let check = judge(&snapshot(), OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(spots)).unwrap().unwrap();
        assert_eq!(check.verdict, "failed");
        assert_eq!(check.failed.len(), 1);
        assert_eq!(check.failed[0].between, Some(["`cable`".into(), "`slot`".into()]));
        assert_eq!(check.failed[0].thin_kind, Some("feather"));
        assert!(check.failed[0].what.starts_with("material thins to 0 mm where `cable` meets `slot` at 15.0° in body `stand`, at [0, 2, 3]"), "{}", check.failed[0].what);
        let kinds: Vec<&str> = check.flagged.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, ["thin", "collision"]);
        assert_eq!(check.flagged[0].thickness_mm, Some(0.5));
        assert_eq!(check.flagged[1].between, Some(["grille".into(), "boss".into()]));
        assert_eq!(check.flagged[1].what, "`grille` cuts `boss` by 2.274 mm³ at [4, 0, 6.75], besides `top`, which it is for");
        assert_eq!(check.thinnest.as_ref().unwrap().thickness_mm, Some(0.0));
        assert_eq!(check.samples, 1234);
        // An edge reading is never a finding.
        assert!(check.failed.iter().chain(&check.flagged).all(|f| f.thin_kind != Some("edge")));
    }

    #[test]
    fn a_clean_part_passes_and_a_collision_alone_flags() {
        let mut clean = snapshot();
        clean.collisions.clear();
        let check = judge(&clean, OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(vec![sample(ThinKind::Edge, 0.2, ("a", "b"), None)])).unwrap().unwrap();
        assert_eq!((check.verdict, check.failed.len(), check.flagged.len()), ("passed", 0, 0));
        assert!(check.thinnest.is_none(), "an edge is not a wall");
        let check = judge(&snapshot(), OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(Vec::new())).unwrap().unwrap();
        assert_eq!((check.verdict, check.flagged.len()), ("flagged", 1));
        let mut surface = snapshot();
        surface.kind = "surface";
        assert!(judge(&surface, OverhangAngle::DEFAULT, &[], &[], &mut |_, _| panic!("a surface is not swept")).unwrap().is_none());
    }

    /// An overhanging body flags, named with its orientation, the worst face
    /// and its bridges; a clean one in its declared orientation does not.
    #[test]
    fn an_overhanging_body_flags_in_its_own_orientation() {
        use parcad_occt::protocol::{Bridge, OverhangFace};
        let the_lid = || Overhang {
            body: Some("lid".into()),
            up: [0.0, 0.0, -1.0],
            declared: true,
            threshold_deg: 45.0,
            bed_mm2: 1600.0,
            footprint_fraction: 1.0,
            bed_level_mm: 0.0,
            unsupported_mm2: 214.3,
            face_count: 9,
            faces: vec![OverhangFace {
                tag: Some("lip".into()),
                tags: Vec::new(),
                surface: "plane".into(),
                angle_deg: 0.0,
                exact: true,
                area_mm2: 186.2,
                at: [-47.2, -19.1, 4.9],
                span_mm: 1.5,
                height_mm: 12.0,
            }],
            down_faces: vec![7, 3],
            bridges: vec![Bridge { tag: Some("slot".into()), span_mm: 12.4, drop_mm: 7.4, at: [2.5, -29.9, 7.4], sides: 2, tags: Vec::new(), hanging_mm2: 0.0, hanging_reach_mm: 0.0, stepped_mm2: None }],
            support_mm3: Some(61.0),
            sampled: false,
            least: None,
            split: None,
            teardrop: None,
        };
        let lid = the_lid();
        let base = Overhang { body: Some("base".into()), up: [0.0, 0.0, 1.0], declared: false, unsupported_mm2: 0.0, face_count: 0, faces: Vec::new(), bridges: Vec::new(), support_mm3: None, ..lid.clone() };
        let mut clean = snapshot();
        clean.collisions.clear();
        let check = judge(&clean, OverhangAngle::DEFAULT, &[lid, base], &[], &mut sweep_of(Vec::new())).unwrap().unwrap();
        assert_eq!(check.verdict, "flagged");
        assert_eq!(check.flagged.len(), 1);
        let f = &check.flagged[0];
        assert_eq!((f.kind, f.body.as_deref(), f.unsupported_mm2), ("overhang", Some("lid"), Some(214.3)));
        assert_eq!(f.faces, [7, 3], "the faces a window lights, the one it opens with first");
        assert!(Verdicts { print_check: Some(check.clone()), ..Verdicts::default() }.unlit().print_check.unwrap().flagged[0].faces.is_empty());
        assert_eq!(f.what, "a 186.2 mm² ceiling on `lip`, 12 mm over the bed, is 1.5 mm across with no two walls to bridge between; body `lid` printed up -z has 214.3 mm² facing down under 45° from the bed on 9 faces; other bridges: 12.4 mm on `slot` over a 7.4 mm drop; a support prism would hold 61 mm³");
        assert_eq!(f.fix, "before changing the part, offer the user the choice of these with your pick, each one built and measured, not guessed: split it where it overhangs; or redraw it so nothing hangs there; or plan support there. No axis it can stand on leaves less facing down. This is the geometry at the default 45° from the bed, not a verdict on the printer. If the user says what angle from the bed their printer prints without support, brief({ overhangFromBedDeg }) measures at that; it is their word, never an angle chosen to clear this flag");
        assert_eq!((check.overhang_deg, check.overhang_deg_from), (45.0, "the default, the slicers' usual"));
        let names: Vec<(&str, &str, bool)> = check.bodies.iter().map(|b| (b.body.as_str(), b.up.as_str(), b.declared)).collect();
        assert_eq!(names, [("lid", "-z", true), ("base", "+z", false)]);
        assert_eq!(up_name([0.0, 0.6, 0.8]), "[0, 0.6, 0.8]");

        // Measured at the brief's angle, the reply says so and offers no other.
        let stated = OverhangAngle { deg: 30.0, stated: true };
        let at_30 = Overhang { threshold_deg: 30.0, ..the_lid() };
        let check = judge(&clean, stated, &[at_30], &[], &mut sweep_of(Vec::new())).unwrap().unwrap();
        assert_eq!((check.overhang_deg, check.overhang_deg_from), (30.0, "the brief's overhangFromBedDeg, the user's word on their printer"));
        let f = &check.flagged[0];
        assert!(f.what.contains("facing down under 30° from the bed on 9 faces"), "{}", f.what);
        assert!(f.fix.ends_with("This is the geometry at 30° from the bed, the angle the brief states for the user's printer, not a verdict on the printer"), "{}", f.fix);
        assert!(!f.fix.contains("overhangFromBedDeg"), "a stated angle is not offered again: {}", f.fix);
    }

    /// The failing verdict is the first thing in the reply: `checks` keeps
    /// its place, and `print_check` moves ahead of it only when it alone
    /// fails. When both fail, both are at the top, the author's first.
    #[test]
    fn print_check_is_first_when_it_alone_fails() {
        let passed = ChecksReport { verdict: "passed", passed: 2, failed: Vec::new(), motions: Vec::new(), mechanism: Vec::new() };
        let failing = ChecksReport {
            verdict: "failed",
            passed: 1,
            failed: vec![FailedCheck {
                check: "wall min 1".into(),
                measured_mm: Some(0.5),
                measured_mm3: None,
                measured_mm2: None,
                measured: None,
                mismatch: None,
                at: None,
                surface_of: None,
                opposite_surface_of: None,
                why: None,
            }],
            motions: Vec::new(),
            mechanism: Vec::new(),
        };
        let print = |verdict: &'static str| PrintCheck {
            verdict,
            failed: if verdict == "failed" { vec![PrintFinding::collision(&snapshot().collisions[0])] } else { Vec::new() },
            flagged: Vec::new(),
            tricks: Vec::new(),
            unlisted: 0,
            thinnest: None,
            bodies: Vec::new(),
            not_printed: None,
            floor_mm: FLOOR_MM,
            minimum_mm: MINIMUM_MM,
            overhang_deg: 45.0,
            overhang_deg_from: "the default, the slicers' usual",
            samples: 1,
            note: "",
        };
        let keys = |v: &Verdicts| -> Vec<String> {
            let value = serde_json::to_value(v).unwrap();
            value.as_object().unwrap().keys().cloned().collect()
        };
        assert_eq!(keys(&Verdicts { checks: Some(passed.clone()), brief: None, print_check: Some(print("passed")), form: None, symmetry: None, press_fit: None }), ["checks", "print_check"]);
        assert_eq!(keys(&Verdicts { checks: Some(passed.clone()), brief: None, print_check: Some(print("failed")), form: None, symmetry: None, press_fit: None }), ["print_check", "checks"]);
        assert_eq!(keys(&Verdicts { checks: Some(failing.clone()), brief: None, print_check: Some(print("failed")), form: None, symmetry: None, press_fit: None }), ["checks", "print_check"]);
        assert_eq!(keys(&Verdicts { checks: Some(failing.clone()), brief: None, print_check: Some(print("passed")), form: None, symmetry: None, press_fit: None }), ["checks", "print_check"]);
        assert_eq!(keys(&Verdicts { checks: None, brief: None, print_check: Some(print("failed")), form: None, symmetry: None, press_fit: None }), ["print_check"]);
        // The second task is the last of them, and only when nothing above fails.
        let plain = crate::FormReport::of(parcad_occt::protocol::EdgeFinish { sharp_outside: 12, finished: 0 });
        assert_eq!(
            keys(&Verdicts { checks: Some(passed.clone()), brief: None, print_check: Some(print("passed")), form: plain.clone(), symmetry: None, press_fit: None }),
            ["checks", "print_check", "form"]
        );
        assert_eq!(
            keys(&Verdicts { checks: Some(failing.clone()), brief: None, print_check: Some(print("passed")), form: plain.clone(), symmetry: None, press_fit: None }),
            ["checks", "print_check"]
        );
        // An unmirrored pair is a question for the user whatever else fails, and stands before the second task.
        let pair = parcad_occt::protocol::Unmirrored {
            body: None,
            diameters_mm: vec![3.4],
            axis: [0.0, 0.0, 1.0],
            alike: 4,
            about: 0,
            at_mm: 0.0,
            mirrored_pairs: 2,
            places: [[-28.8, 18.0, 0.0], [31.0, 2.0, 0.0]],
            holes: true,
            faces: vec![7, 9],
        };
        let flagged = crate::SymmetryReport::of(&[pair], None);
        assert_eq!(
            keys(&Verdicts { checks: Some(passed.clone()), brief: None, print_check: Some(print("passed")), form: plain.clone(), symmetry: flagged.clone(), press_fit: None }),
            ["checks", "print_check", "symmetry", "form"]
        );
        let failed = Verdicts { checks: Some(failing.clone()), brief: None, print_check: Some(print("passed")), form: plain.clone(), symmetry: flagged, press_fit: None };
        assert_eq!(keys(&failed), ["checks", "print_check", "symmetry"]);
        assert!(failed.unlit().symmetry.unwrap().unmirrored[0].faces.is_empty(), "face numbers are a window's");
        assert_eq!(keys(&Verdicts { checks: None, brief: None, print_check: Some(print("failed")), form: plain, symmetry: None, press_fit: None }), ["print_check"]);
        let both = Verdicts { checks: Some(failing), brief: None, print_check: Some(print("failed")), form: None, symmetry: None, press_fit: None };
        assert_eq!(both.failing().len(), 2, "one reason opens both");
        // Flattened into the snapshot, the verdicts are its first keys.
        let mut with = snapshot();
        with.verdicts = Verdicts { checks: Some(passed), brief: None, print_check: Some(print("failed")), form: None, symmetry: None, press_fit: None };
        let text = serde_json::to_string(&with).unwrap();
        assert!(text.starts_with("{\"print_check\":{\"verdict\":\"failed\",\"failed\":[{\"kind\":\"collision\""), "{text}");
    }

    /// Cubes as one reply's mesh, each `(min corner, edge)`, wound outward.
    fn cubes(cubes: &[([f32; 3], f32)]) -> parcad_occt::Success {
        let mut positions: Vec<f32> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        for &(lo, edge) in cubes {
            let base = (positions.len() / 3) as u32;
            for i in 0..8u32 {
                positions.extend([
                    lo[0] + edge * (i & 1) as f32,
                    lo[1] + edge * ((i >> 1) & 1) as f32,
                    lo[2] + edge * ((i >> 2) & 1) as f32,
                ]);
            }
            let outward = [0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5];
            indices.extend(outward.map(|k| base + k));
        }
        serde_json::from_value(serde_json::json!({
            "positions": positions,
            "normals": [],
            "indices": indices,
            "deflection_mm": 0.01,
            "edges": [],
            "topology": { "faces": 6 * cubes.len(), "edges": 12 * cubes.len() },
            "timings": serde_json::to_value(parcad_occt::protocol::Timings::default()).unwrap(),
            "step_path": null,
            "stl_path": null,
        }))
        .unwrap()
    }

    fn as_drawn() -> Overhang {
        Overhang {
            body: None,
            up: [0.0, 0.0, 1.0],
            declared: false,
            threshold_deg: 45.0,
            bed_mm2: 100.0,
            footprint_fraction: 1.0,
            bed_level_mm: 0.0,
            unsupported_mm2: 0.0,
            face_count: 0,
            faces: Vec::new(),
            down_faces: Vec::new(),
            bridges: Vec::new(),
            support_mm3: None,
            sampled: false,
            least: None,
            split: None,
            teardrop: None,
        }
    }

    /// A stem's pocket ceiling, bridged wall to wall but for a bore and a wire
    /// channel cut up through it: it is named by the pocket, not by the tag
    /// the whole body wears, said to be cut through, and read before the thin
    /// wall beside it. No axis does better, so the fix is to split it there.
    /// A clean bridge keeps its place after the walls, and one that another
    /// axis clears is told to turn.
    #[test]
    fn a_ceiling_cut_through_is_read_first_and_named_by_its_own_feature() {
        use parcad_occt::protocol::{Bridge, CutThin, OverhangFace, Split, Turned};
        let extent = |tag: &str, faces: usize| crate::TagExtent { tag: tag.into(), bounds_min: [0.0; 3], bounds_max: [0.0; 3], size: [0.0; 3], center: [0.0; 3], faces, nodes: 1 };
        let mut part = snapshot();
        part.collisions.clear();
        part.tag_extents = vec![extent("stem", 78), extent("module_pocket", 6), extent("bore", 2)];
        let tags = vec!["stem".to_string(), "module_pocket".to_string()];
        let at = [0.3, 5.3, 3.0];
        let ceiling = OverhangFace { tag: Some("stem".into()), tags: tags.clone(), surface: "plane".into(), angle_deg: 0.0, exact: true, area_mm2: 226.0, at, span_mm: 18.1, height_mm: 3.0 };
        let bridge = |hanging_mm2: f64, hanging_reach_mm: f64| Bridge { tag: Some("stem".into()), span_mm: 14.8, drop_mm: 3.0, at, sides: 5, tags: tags.clone(), hanging_mm2, hanging_reach_mm, stepped_mm2: None };
        let stem = |bridge: Bridge, least: Option<Turned>| Overhang { unsupported_mm2: 337.4, face_count: 11, faces: vec![ceiling.clone()], bridges: vec![bridge], least, ..as_drawn() };
        let wall = || sweep_of(vec![ThicknessSample { tags: vec!["stem".into(), "bore".into()], ..sample(ThinKind::Wall, 0.6, ("stem", "stem"), None) }]);

        let check = judge(&part, OverhangAngle::DEFAULT, &[stem(bridge(96.04, 7.31), None)], &[], &mut wall()).unwrap().unwrap();
        let kinds: Vec<&str> = check.flagged.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, ["overhang", "thin"], "the ceiling on air before the wall a nozzle lays");
        let f = &check.flagged[0];
        assert_eq!(
            f.what,
            "a 226 mm² ceiling on `module_pocket`, 3 mm over the bed, is cut through where it would bridge 14.8 mm: laid the best way 96 mm² of it \
             still hangs, on strands up to 7.3 mm long that end at a hole, a slot or an open edge; body `part` printed up +z (as drawn) has 337.4 mm² \
             facing down under 45° from the bed on 11 faces"
        );
        assert!(f.fix.contains("not guessed: split it where it overhangs;") && f.fix.contains(". No axis it can stand on leaves less facing down. "), "{}", f.fix);
        assert_eq!(check.flagged[1].between.as_ref().unwrap()[0], "`bore`", "the wall is named by the feature, too");
        let body = serde_json::to_value(&check.bodies[0]).unwrap();
        assert_eq!((&body["bridges"][0]["tag"], &body["bridges"][0]["hanging_mm2"], &body["bridges"][0]["hanging_reach_mm"]), (&serde_json::json!("module_pocket"), &serde_json::json!(96.0), &serde_json::json!(7.3)));

        let stepped = || Bridge { stepped_mm2: Some(15.23), ..bridge(96.04, 7.31) };
        let cut = Split { unsupported_mm2: 3.665, bed_mm2: 500.0, level_mm: 3.0, under: 1, over: 1, joint_mm2: 475.3, smallest_mm: [32.0, 30.4, 3.0], knife: None, skin: None };
        let fix = |least: Option<Turned>| judge(&part, OverhangAngle::DEFAULT, &[Overhang { split: Some(cut.clone()), ..stem(stepped(), least) }], &[], &mut wall()).unwrap().unwrap().flagged[0].fix.clone();
        assert!(
            fix(None).contains("not guessed: step the roof over its holes: .bridgeHoles() leaves 15.2 mm² of that ceiling hanging; or split it at that ceiling: [under, over] = shape.splitAt(3) makes 2 bodies that leave 3.7 mm² facing down, with 475.3 mm² to join; or redraw"),
            "{}",
            fix(None)
        );
        let fix_of = |cut: Split| judge(&part, OverhangAngle::DEFAULT, &[Overhang { split: Some(cut), ..stem(stepped(), None) }], &[], &mut wall()).unwrap().unwrap().flagged[0].fix.clone();
        let rails = fix_of(Split { unsupported_mm2: 0.0, under: 2, joint_mm2: 271.7, smallest_mm: [20.2, 12.04, 3.0], ..cut.clone() });
        assert!(rails.contains("[under, over] = shape.splitAt(3) and under.pieces(2) make 3 bodies that leave nothing facing down, with 271.7 mm² to join, the smallest 20.2 × 12 × 3 mm; or"), "{rails}");
        let both = fix_of(Split { under: 2, over: 3, ..cut.clone() });
        assert!(both.contains("shape.splitAt(3), under.pieces(2) and over.pieces(3) make 5 bodies that"), "{both}");
        let thin = |thickness_mm: f64, wedge_deg: Option<f64>| Some(CutThin { thickness_mm, wedge_deg, at: [1.5081, -10.1, 3.0] });
        let grazed = fix_of(Split { knife: thin(0.0, Some(45.0)), skin: thin(0.1, None), ..cut.clone() });
        assert!(grazed.contains("475.3 mm² to join; the cut leaves a knife edge at [1.508, -10.1, 3] and a 0.1 mm skin at [1.508, -10.1, 3], to blunt and to open or thicken; or"), "{grazed}");
        let thick = fix_of(Split { skin: thin(0.9, None), ..cut.clone() });
        assert!(thick.contains("475.3 mm² to join; or"), "a skin the wall minimum passes is not named: {thick}");
        let sliver = fix_of(Split { under: 2, smallest_mm: [20.0, 20.0, 0.5], ..cut.clone() });
        assert!(sliver.contains("hanging; or split it where it overhangs; or redraw"), "a piece under the 0.8 mm that prints is not offered: {sliver}");
        let flat = Turned { up: [0.0, 0.0, -1.0], unsupported_mm2: 0.0, bed_mm2: 615.0 };
        assert!(fix(Some(flat)).contains("not guessed: turn it: .printedUp(\"-z\") leaves nothing facing down, on a 615 mm² bed; or step the roof"), "a turn that costs nothing is read first");
        let less = Turned { up: [1.0, 0.0, 0.0], unsupported_mm2: 40.0, bed_mm2: 90.0 };
        let turned = fix(Some(less));
        assert!(turned.contains("hanging; or turn it: .printedUp(\"+x\") leaves 40 mm² facing down on a 90 mm² bed; or split it at that ceiling: [under,"), "{turned}");

        // Stepped, every face that faces down is a bridge, and the flag says so beside the area.
        let what = |bridge: Bridge| {
            let only = Overhang { unsupported_mm2: 226.0, face_count: 1, ..stem(bridge, None) };
            judge(&part, OverhangAngle::DEFAULT, &[only], &[], &mut wall()).unwrap().unwrap().flagged.iter().find(|f| f.kind == "overhang").unwrap().what.clone()
        };
        assert!(what(bridge(0.0, 0.0)).ends_with("has 226 mm² facing down under 45° from the bed on 1 face, all of it ceilings bridged from wall to wall"), "{}", what(bridge(0.0, 0.0)));
        assert!(what(bridge(0.46, 0.4)).ends_with("on 1 face, all of it ceilings bridged from wall to wall but for 0.5 mm² that hangs"), "{}", what(bridge(0.46, 0.4)));

        let turn = Turned { up: [0.0, 0.0, -1.0], unsupported_mm2: 0.0, bed_mm2: 615.0 };
        let check = judge(&part, OverhangAngle::DEFAULT, &[stem(bridge(0.0, 0.0), Some(turn))], &[], &mut wall()).unwrap().unwrap();
        let kinds: Vec<&str> = check.flagged.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, ["thin", "overhang"], "a ceiling that bridges whole waits its turn");
        let f = &check.flagged[1];
        assert!(f.what.starts_with("a 226 mm² ceiling on `module_pocket`, 3 mm over the bed, bridges 14.8 mm from wall to wall; "), "{}", f.what);
        assert!(f.fix.contains("not guessed: turn it: .printedUp(\"-z\") leaves nothing facing down, on a 615 mm² bed; or split it where it overhangs;"), "{}", f.fix);
        let body = serde_json::to_value(&check.bodies[0]).unwrap();
        assert!(body["bridges"][0].get("hanging_mm2").is_none(), "{body}");
        assert!(check.note.contains("`flagged` may not print as drawn") && !check.note.contains("prints and"), "{}", check.note);
    }

    /// A trick is named by what it cut: the faces it made first, per body, and
    /// none of the faces it only carried from the drawing.
    #[test]
    fn a_print_trick_is_named_with_the_faces_it_cut() {
        let doc: Doc = serde_json::from_str(
            r#"{"units":"mm","root":3,"nodes":[
                {"op":"cuboid","size":{"x":20,"y":12,"z":16}},
                {"op":"teardrop_holes","child":0},
                {"op":"bridge_holes","child":1,"layer":0.2},
                {"op":"translate","child":2,"by":{"x":0,"y":0,"z":8}}]}"#,
        )
        .unwrap();
        let face = |area: f64, body: Option<&str>, made_by: &[&[u32]]| -> FaceSummary {
            serde_json::from_value(serde_json::json!({
                "area_mm2": area, "centroid": [0.0, 0.0, 0.0], "adjacent": [], "surface": { "kind": "plane" },
                "body": body, "made_by": made_by,
            }))
            .unwrap()
        };
        let drawn = face(240.0, Some("ear"), &[&[0, 1, 2, 3]]);
        assert!(tricks(&doc, &[drawn.clone()]).is_empty(), "a face the trick carried is the drawing's");
        let found = tricks(
            &doc,
            &[drawn, face(19.8, Some("ear"), &[&[1, 2, 3]]), face(19.84, Some("ear"), &[&[1, 2, 3], &[0, 1, 2, 3]]), face(4.0, None, &[&[2, 3]])],
        );
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(
            found[0].what,
            "the part carries a print trick: .bridgeHoles() made 1 face, 4 mm² of surface, that the part as drawn does not have, stepping the roof over each hole in a ceiling"
        );
        assert_eq!((found[1].kind, found[1].body.as_deref(), found[1].faces.as_slice()), ("trick", Some("ear"), &[1, 2][..]));
        assert!(found[1].what.starts_with("body `ear` carries a print trick: .teardropHoles() made 2 faces, 39.6 mm² of surface,"), "{}", found[1].what);
        assert!(found[1].fix.contains("the user's choice") && found[1].fix.contains("If you added it, the part is not fixed yet"), "{}", found[1].fix);
    }

    /// A pin hole's roof on its side is offered the teardrop with what it
    /// leaves facing down, and a teardrop that leaves no less is not offered.
    #[test]
    fn a_hole_on_its_side_is_offered_the_teardrop_with_what_it_leaves() {
        use parcad_occt::protocol::{OverhangFace, Teardrop};
        let mut part = snapshot();
        part.collisions.clear();
        let roof = OverhangFace { tag: Some("pin".into()), tags: vec!["pin".into()], surface: "cylinder".into(), angle_deg: 0.4, exact: false, area_mm2: 70.7, at: [0.0, 0.0, 10.2], span_mm: 20.0, height_mm: 9.6 };
        let pin = |teardrop: Option<Teardrop>| Overhang { unsupported_mm2: 70.7, face_count: 1, faces: vec![roof.clone()], teardrop, sampled: true, ..as_drawn() };
        let flag = |o: Overhang| judge(&part, OverhangAngle::DEFAULT, &[o], &[], &mut sweep_of(Vec::new())).unwrap().unwrap().flagged[0].clone();

        let offered = flag(pin(Some(Teardrop { holes: 1, unsupported_mm2: 0.0, ..Default::default() })));
        assert!(offered.what.starts_with("`pin` leans 0.4° from the bed over 70.7 mm², 9.6 mm up, sampled; "), "{}", offered.what);
        assert!(
            offered.fix.contains("not guessed: point the roof of the 1 round hole lying on its side: .teardropHoles() leaves nothing facing down; or split it where it overhangs"),
            "{}",
            offered.fix
        );
        let some = flag(pin(Some(Teardrop { holes: 2, unsupported_mm2: 60.0, ..Default::default() })));
        assert!(some.fix.contains("point the roof of the 2 round holes lying on their side: .teardropHoles() leaves 60 mm² facing down; or"), "{}", some.fix);
        let worse = flag(pin(Some(Teardrop { holes: 1, unsupported_mm2: 72.0, ..Default::default() })));
        assert!(!worse.fix.contains("teardropHoles"), "leaves more than the 70.7 now: {}", worse.fix);
    }

    /// Holes with tags are offered one tag at a time, each measured, beside
    /// every hole; one tag on every hole is that tag's call alone, and holes
    /// with no tag are told how to get one.
    #[test]
    fn the_teardrop_is_offered_by_the_tags_on_the_holes() {
        use parcad_occt::protocol::{OverhangFace, Teardrop, TeardropOn};
        let mut part = snapshot();
        part.collisions.clear();
        let roof = OverhangFace { tag: Some("seat".into()), tags: vec!["seat".into()], surface: "cylinder".into(), angle_deg: 0.0, exact: false, area_mm2: 46.1, at: [0.0, 8.0, 5.9], span_mm: 14.0, height_mm: 5.5 };
        let keel = |teardrop: Teardrop| Overhang { unsupported_mm2: 141.7, face_count: 3, faces: vec![roof.clone()], teardrop: Some(teardrop), sampled: true, ..as_drawn() };
        let flag = |o: Overhang| judge(&part, OverhangAngle::DEFAULT, &[o], &[], &mut sweep_of(Vec::new())).unwrap().unwrap().flagged[0].clone();
        let on = |tag: &str, holes: usize, unsupported_mm2: f64| TeardropOn { tag: tag.into(), holes, unsupported_mm2 };

        let by_tag = flag(keel(Teardrop { holes: 3, unsupported_mm2: 0.0, on: vec![on("axle_bore", 1, 92.29), on("seat", 2, 49.44)], ..Default::default() }));
        assert!(
            by_tag.fix.contains(
                r#"point the roofs of the round holes lying on their side, by the tags on their cutters: .teardropHoles({ on: "axle_bore" }) points 1 and leaves 92.3 mm², .teardropHoles({ on: "seat" }) points 2 and leaves 49.4 mm², and .teardropHoles() points all 3 and leaves nothing facing down; or"#
            ),
            "{}",
            by_tag.fix
        );
        let one_tag = flag(keel(Teardrop { holes: 2, unsupported_mm2: 0.0, on: vec![on("seat", 2, 0.0)], ..Default::default() }));
        assert!(one_tag.fix.contains(r#"point the roof of the 2 round holes lying on their side: .teardropHoles({ on: "seat" }) leaves nothing facing down; or"#), "{}", one_tag.fix);
        let bare = flag(keel(Teardrop { holes: 2, unsupported_mm2: 0.0, untagged: 2, ..Default::default() }));
        assert!(bare.fix.contains(".teardropHoles() leaves nothing facing down (they have no tag: tag a hole's cutter to point that hole alone); or"), "{}", bare.fix);
        let some_bare = flag(keel(Teardrop { holes: 3, unsupported_mm2: 0.0, on: vec![on("axle_bore", 1, 92.29)], untagged: 2, more_tags: 0 }));
        assert!(some_bare.fix.contains(r#"points 1 and leaves 92.3 mm², and .teardropHoles() points all 3 and leaves nothing facing down; 2 have no tag: tag a hole's cutter to point that hole alone; or"#), "{}", some_bare.fix);
    }

    /// A trick with `on` is named as it is written, and so is what it does;
    /// two steps by different layers are two calls.
    #[test]
    fn a_print_trick_with_on_is_named_as_written() {
        let doc: Doc = serde_json::from_str(
            r#"{"units":"mm","root":4,"nodes":[
                {"op":"cuboid","size":{"x":20,"y":12,"z":16}},
                {"op":"teardrop_holes","child":0,"on":["axle_bore"]},
                {"op":"teardrop_holes","child":1,"flat":true,"on":["pin"]},
                {"op":"bridge_holes","child":2,"layer":0.2},
                {"op":"bridge_holes","child":3,"layer":0.1}]}"#,
        )
        .unwrap();
        let face = |made_by: u32| -> FaceSummary {
            serde_json::from_value(serde_json::json!({
                "area_mm2": 31.5, "centroid": [0.0, 0.0, 0.0], "adjacent": [], "surface": { "kind": "plane" }, "made_by": [[made_by]],
            }))
            .unwrap()
        };
        let found: Vec<String> = tricks(&doc, &[face(1), face(1), face(2), face(3), face(4)]).into_iter().map(|trick| trick.what).collect();
        assert!(
            found.contains(&r#"the part carries a print trick: .teardropHoles({ on: "axle_bore" }) made 2 faces, 63 mm² of surface, that the part as drawn does not have, pointing the roof of each round hole lying on its side that "axle_bore" names"#.to_string()),
            "{found:?}"
        );
        assert!(found.iter().any(|what| what.ends_with(r#"ending on two 45° sides and a flat the roof of each round hole lying on its side that "pin" names"#)), "{found:?}");
        assert!(found.iter().any(|what| what.contains(".bridgeHoles() made 1 face")) && found.iter().any(|what| what.contains(".bridgeHoles({ layer: 0.1 }) made 1 face")), "{found:?}");
    }

    /// Plywood is not a print. A board cut from a sheet keeps its 45° bevel
    /// and its 40° mitre (a 50° wedge), its 0.5 mm reading and its overhang
    /// without a word, and a bought magnet is not judged at all; what no
    /// saw makes still fails — a grazing cut's 15° feather, a 0.2 mm wall —
    /// and a printed bracket beside them is judged exactly as before.
    #[test]
    fn a_sheet_body_is_held_to_a_saw_and_a_bought_body_is_not_judged() {
        let mut success = cubes(&[([0.0, 0.0, 0.0], 18.0), ([40.0, 0.0, 0.0], 4.0), ([60.0, 0.0, 0.0], 10.0)]);
        success.bodies = ["board", "magnet", "bracket"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                serde_json::from_value(serde_json::json!({
                    "name": name, "faces": 6, "edges": 12, "triangle_start": 12 * i, "triangle_count": 12,
                }))
                .unwrap()
            })
            .collect();
        let mut snap = snapshot();
        snap.collisions.clear();
        snap.named_bodies = parcad_occt::measure_bodies(&success).iter().map(|b| crate::BodyReport::of(b, None)).collect();
        snap.named_bodies[0].made = Some("sheet, 18 mm birch plywood".into());
        snap.named_bodies[1].bought = Some("10 x 3 mm magnet".into());
        let wedge = |deg: f64, body: &str| ThicknessSample { wedge_deg: Some(deg), ..sample(ThinKind::Feather, 0.0, ("face", "mitre"), Some(body)) };

        let fine = vec![
            wedge(45.0, "board"),
            wedge(50.0, "board"),
            sample(ThinKind::Wall, 0.5, ("lip", "floor"), Some("board")),
            wedge(5.0, "magnet"),
            sample(ThinKind::Wall, 0.1, ("ring", "bore"), Some("magnet")),
        ];
        let hanging = |body: &str| Overhang { body: Some(body.into()), unsupported_mm2: 300.0, face_count: 1, ..as_drawn() };
        let check = judge(&snap, OverhangAngle::DEFAULT, &[hanging("board"), hanging("magnet")], &[], &mut sweep_of(fine)).unwrap().unwrap();
        assert_eq!((check.verdict, check.failed.len(), check.flagged.len()), ("passed", 0, 0), "{:?}", check.flagged);
        assert!(check.bodies.is_empty(), "neither body prints, so neither has an orientation");
        assert!(check.thinnest.is_none(), "{:?}", check.thinnest);
        assert_eq!(
            check.not_printed.as_deref(),
            Some(
                "`board` made as sheet, 18 mm birch plywood; `magnet` bought: not judged as prints. A body cut from a sheet \
                 fails only for a wall under floor_mm or an edge sharper than a saw's 45° bevel; a bought body is not judged; \
                 both are still in named_bodies and between_bodies"
            )
        );

        let defects = vec![
            wedge(15.0, "board"),
            sample(ThinKind::Wall, 0.2, ("lip", "floor"), Some("board")),
            sample(ThinKind::Wall, 0.5, ("rib", "web"), Some("bracket")),
        ];
        let check = judge(&snap, OverhangAngle::DEFAULT, &[hanging("bracket")], &[], &mut sweep_of(defects)).unwrap().unwrap();
        assert_eq!(check.verdict, "failed");
        let failed: Vec<(Option<&str>, Option<&str>)> = check.failed.iter().map(|f| (f.body.as_deref(), f.thin_kind)).collect();
        assert_eq!(failed, [(Some("board"), Some("feather")), (Some("board"), Some("wall"))]);
        let flagged: Vec<(&str, Option<&str>)> = check.flagged.iter().map(|f| (f.kind, f.body.as_deref())).collect();
        assert_eq!(flagged, [("thin", Some("bracket")), ("overhang", Some("bracket"))], "the printed body is judged as before");

        snap.named_bodies[0].pieces = 2;
        let check = judge(&snap, OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(Vec::new())).unwrap().unwrap();
        assert_eq!(check.flagged[0].what, "body `board` (sheet, 18 mm birch plywood) is 2 separate pieces");
    }

    /// The plate stand's two defects in miniature: a 10 mm cube on the bed
    /// and a 2 mm cube 15 mm above it, returned as one shape. The split
    /// fails, the piece in mid-air fails on its own, and both come before any
    /// wall, naming each piece's size and place.
    #[test]
    fn one_shape_in_two_pieces_fails_and_a_piece_off_the_bed_fails_on_its_own() {
        let mut clean = snapshot();
        clean.collisions.clear();
        let success = cubes(&[([0.0, 0.0, 0.0], 10.0), ([4.0, 4.0, 15.0], 2.0)]);
        let found = pieces(&clean, &success, &[as_drawn()]);
        assert_eq!(found.len(), 1);
        let listed: Vec<(f64, f64)> = found[0].pieces.iter().map(|p| (p.volume_mm3, p.above_bed_mm)).collect();
        assert_eq!(listed, [(1000.0, 0.0), (8.0, 15.0)]);
        assert_eq!((found[0].pieces[1].bounds_min, found[0].pieces[1].bounds_max), ([4.0, 4.0, 15.0], [6.0, 6.0, 17.0]));

        let thin = vec![sample(ThinKind::Feather, 0.0, ("cable", "slot"), None)];
        let check = judge(&clean, OverhangAngle::DEFAULT, &[as_drawn()], &found, &mut sweep_of(thin)).unwrap().unwrap();
        assert_eq!(check.verdict, "failed");
        let kinds: Vec<&str> = check.failed.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, ["pieces", "floating", "thin"]);
        assert_eq!(
            check.failed[0].what,
            "the part is 2 separate pieces, not one: nothing joins them, so it prints as 2 parts, and 1 starts above the bed. \
             Largest 10 x 10 x 10 mm from [0, 0, 0] to [10, 10, 10]; next 2 x 2 x 2 mm from [4, 4, 15] to [6, 6, 17]; each is in `pieces`"
        );
        assert_eq!(check.failed[0].pieces.len(), 2);
        assert_eq!(
            check.failed[1].what,
            "1 of the 2 pieces of the part starts 15 mm above the bed printed up +z (as drawn), with nothing under it to print on: \
             it is 2 x 2 x 2 mm from [4, 4, 15] to [6, 6, 17]"
        );
        assert_eq!(check.thinnest.as_ref().unwrap().kind, "thin", "the thinnest is a wall, never a piece");
        assert_eq!(Verdicts { checks: None, brief: None, print_check: Some(check), form: None, symmetry: None, press_fit: None }.failing().len(), 3);
    }

    /// Two pieces side by side on the bed still fail, with no floating
    /// finding; a part in one piece, or one with a cavity, walks no mesh.
    #[test]
    fn pieces_side_by_side_fail_without_floating_and_one_piece_is_not_walked() {
        let mut clean = snapshot();
        clean.collisions.clear();
        let side_by_side = cubes(&[([0.0, 0.0, 0.0], 10.0), ([20.0, 0.0, 0.0], 10.0)]);
        let found = pieces(&clean, &side_by_side, &[as_drawn()]);
        let check = judge(&clean, OverhangAngle::DEFAULT, &[as_drawn()], &found, &mut sweep_of(Vec::new())).unwrap().unwrap();
        let kinds: Vec<&str> = check.failed.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, ["pieces"]);
        assert!(
            check.failed[0].what.starts_with(
                "the part is 2 separate pieces, not one: nothing joins them, so it prints as 2 parts. \
                 Each spans the whole part in y and z (10 and 10 mm), side by side along x. Largest"
            ),
            "{}",
            check.failed[0].what
        );

        clean.bodies = 1;
        assert!(pieces(&clean, &side_by_side, &[as_drawn()]).is_empty(), "the snapshot's count decides whether the mesh is walked");
    }

    /// A named body is how a script means several pieces: the control
    /// box's seven caps, drawn seated, are a flag. A piece above that body's
    /// own bed still fails, named or not.
    #[test]
    fn a_named_body_in_pieces_flags_and_its_piece_off_the_bed_still_fails() {
        let check_of = |cubes_drawn: &[([f32; 3], f32)]| {
            let mut success = cubes(cubes_drawn);
            success.bodies = vec![serde_json::from_value(serde_json::json!({
                "name": "caps",
                "faces": 6 * cubes_drawn.len(),
                "edges": 12 * cubes_drawn.len(),
                "triangle_start": 0,
                "triangle_count": 12 * cubes_drawn.len(),
            }))
            .unwrap()];
            let mut snap = snapshot();
            snap.collisions.clear();
            snap.named_bodies = parcad_occt::measure_bodies(&success).iter().map(|b| crate::BodyReport::of(b, None)).collect();
            let up = Overhang { body: Some("caps".into()), ..as_drawn() };
            let found = pieces(&snap, &success, std::slice::from_ref(&up));
            judge(&snap, OverhangAngle::DEFAULT, &[up], &found, &mut sweep_of(Vec::new())).unwrap().unwrap()
        };
        let seated = check_of(&[([0.0, 0.0, 30.0], 4.0), ([10.0, 0.0, 30.0], 4.0)]);
        assert_eq!((seated.verdict, seated.failed.len()), ("flagged", 0));
        assert_eq!(seated.flagged[0].kind, "pieces");
        assert!(
            seated.flagged[0].what.starts_with(
                "body `caps` is 2 separate pieces, which print as 2 parts. Each spans the whole body in y and z (4 and 4 mm), \
                 side by side along x. Largest 4 x 4 x 4 mm"
            ),
            "{}",
            seated.flagged[0].what
        );
        assert!(seated.flagged[0].fix.starts_with("nothing to change if they are meant apart"));

        let stepped = check_of(&[([0.0, 0.0, 30.0], 4.0), ([10.0, 0.0, 32.0], 4.0)]);
        let kinds: Vec<&str> = stepped.failed.iter().map(|f| f.kind).collect();
        assert_eq!((stepped.verdict, kinds), ("failed", vec!["floating"]));
        assert!(stepped.failed[0].what.starts_with("1 of the 2 pieces of body `caps` starts 2 mm above the bed"), "{}", stepped.failed[0].what);
    }
}
