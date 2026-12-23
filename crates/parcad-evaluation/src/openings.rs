//! The openings whose size nothing reads: what "passed" leaves unsaid until
//! the reply names it. docs/PERCEPTION.md §45.

use crate::holes::{hole_reports, walls_of, Built};
use crate::{round_mm, EvaluationSnapshot, SizedHole};
use parcad_core::checks::{Check, HolesCheck, MATCH_MM};
use parcad_core::graph::{Doc, Op};
use parcad_core::mechanism::Linkage;
use parcad_core::view::Axis;
use parcad_occt::protocol::{FaceSummary, OpeningMeasure};
use serde::Serialize;
use std::collections::BTreeSet;

/// A blind opening shallower than this is a mark, not a fit, mm: lettering
/// and grip lines are 0.2 to 0.8 deep.
const SHALLOW_MM: f64 = 1.0;
/// Sizes named one by one, and places of each.
const SIZES_LISTED: usize = 6;
const PLACES_LISTED: usize = 4;
/// An opening's axis is a model axis within this.
const ALONG_AXIS: f64 = 1.0 - 1e-6;

/// Every hole and pocket no check states, by what it measures. Never a door:
/// whether a size is the one asked for is in the request, which nothing here
/// has read.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct OpeningsReport {
    /// `unchecked`, then how many, and what to do about them.
    pub verdict: String,
    /// Each size once, alike openings together: its two widths or its
    /// diameter, how deep, and where.
    pub unchecked: Vec<String>,
}

impl OpeningsReport {
    /// The verdict for a built part; none when a check, or the helper that
    /// sized it, reads every opening. `faces` are the part's.
    pub fn of(doc: &Doc, openings: &[OpeningMeasure], faces: &[FaceSummary], sized: &[SizedHole]) -> Option<Self> {
        // A bought body's holes are its maker's.
        let bought = |o: &OpeningMeasure| doc.bodies().is_some_and(|bodies| bodies.iter().any(|b| b.bought.is_some() && Some(&b.name) == o.body.as_ref()));
        let fits: Vec<&OpeningMeasure> =
            openings.iter().filter(|o| (o.through || o.depth_mm >= SHALLOW_MM) && !threaded(doc, o, faces) && !bought(o)).collect();
        let linkage = doc.mechanism.as_ref().and_then(|mechanism| mechanism.resolve().ok());
        let helped = walls_of(doc, faces, &sized.iter().flat_map(|hole| hole.nodes.iter().copied()).collect::<Vec<_>>());
        let part = Part { doc, faces, openings: &fits, linkage, helped };
        let mut unread: Vec<&OpeningMeasure> = fits.iter().copied().filter(|o| !widths(o, faces).iter().all(|&width| part.reads(o, width))).collect();
        if unread.is_empty() {
            return None;
        }
        // The section most easily drawn wrong first, then the deepest.
        unread.sort_by(|a, b| (a.round, !a.through).cmp(&(b.round, !b.through)).then(b.depth_mm.total_cmp(&a.depth_mm)));
        let mut alike: Vec<Vec<&OpeningMeasure>> = Vec::new();
        for opening in &unread {
            match alike.iter_mut().find(|group| same_size(group[0], opening)) {
                Some(group) => group.push(opening),
                None => alike.push(vec![opening]),
            }
        }
        let mut unchecked: Vec<String> = alike.iter().take(SIZES_LISTED).map(|group| described(group)).collect();
        if alike.len() > SIZES_LISTED {
            unchecked.push(format!("and {} more sizes; probe_part with holes: true lists the round ones", alike.len() - SIZES_LISTED));
        }
        Some(Self { verdict: verdict(&unread, fits.len()), unchecked })
    }
}

impl EvaluationSnapshot {
    /// Sets the holes the script's helpers sized, measured, and leaves them
    /// out of the openings nothing reads.
    pub fn with_sized_holes(&mut self, sized: &[SizedHole], built: &Built) {
        (self.holes, self.holes_note) = hole_reports(sized, built);
        self.verdicts.openings = OpeningsReport::of(built.doc, &self.openings, built.faces, sized);
    }
}

fn verdict(unread: &[&OpeningMeasure], of: usize) -> String {
    let (what, they) = match (unread.len(), of) {
        (1, 1) => ("the part's one opening".to_string(), "it is"),
        (1, of) => (format!("1 of the part's {of} openings"), "it is"),
        (n, of) if n == of => (format!("the part's {of} openings"), "they are"),
        (n, of) => (format!("{n} of the part's {of} openings"), "they are"),
    };
    // No numbers of its own: a reader sets the slit it measured against an example's D-bore and finds them alike.
    let form = match (unread.iter().any(|o| !o.round), unread.iter().any(|o| o.round)) {
        (true, false) => "{ holes: { across: [least width, the width square to it] } }",
        (false, _) => "{ holes: { diameter } }",
        (true, true) => "{ holes: { diameter } }, or for one that is not round { holes: { across: [least width, the width square to it] } }",
    };
    format!(
        "unchecked: no check reads the size of {what}, so nothing above says {they} right: a wrong one passes. Before \
         saying the part is done, compare each below with what has to go in it, and fix or tell the user of any that is \
         not what was asked. Then write the size asked for, never the one measured, as a check: {form}. Where nobody gave \
         a size, tell the user what it measures."
    )
}

/// Whether a thread's own flanks are among its walls: a thread is held to its
/// closed form where it is cut.
fn threaded(doc: &Doc, opening: &OpeningMeasure, faces: &[FaceSummary]) -> bool {
    let first_makers = walls(opening, faces).flat_map(|face| face.made_by.iter().filter_map(|chain| chain.first()));
    first_makers.filter_map(|&node| doc.nodes.get(node as usize)).any(|node| matches!(node.op, Op::Thread { .. }))
}

/// The widths something has to read before nothing is left unsaid: a round
/// bore with a narrower one further in has two diameters. A dome's or a
/// taper's narrow end is no bore, and no check could state it.
fn widths(opening: &OpeningMeasure, faces: &[FaceSummary]) -> Vec<f64> {
    let [least, _] = opening.across_mm;
    let bored = |face: &FaceSummary| {
        face.surface.kind == "cylinder" && face.surface.radius.is_some_and(|r| (2.0 * r - opening.bar_mm).abs() <= MATCH_MM)
    };
    let stepped = opening.round && least - opening.bar_mm > MATCH_MM && walls(opening, faces).any(bored);
    if stepped { vec![least, opening.bar_mm] } else { vec![least] }
}

fn walls<'a>(opening: &'a OpeningMeasure, faces: &'a [FaceSummary]) -> impl Iterator<Item = &'a FaceSummary> {
    opening.faces.iter().filter_map(|&f| faces.get(f as usize))
}

/// What decides whether an opening of the part is read.
struct Part<'a> {
    doc: &'a Doc,
    faces: &'a [FaceSummary],
    openings: &'a [&'a OpeningMeasure],
    linkage: Option<Linkage>,
    /// The faces the hole helpers' own cutters left.
    helped: BTreeSet<usize>,
}

impl Part<'_> {
    fn reads(&self, opening: &OpeningMeasure, width: f64) -> bool {
        self.sized(opening, width) || self.doc.checks.iter().any(|check| self.checks(check, opening, width))
    }

    /// Whether `check` fails when this opening is another size than `width`.
    fn checks(&self, check: &Check, opening: &OpeningMeasure, width: f64) -> bool {
        if let Some(holes) = &check.holes {
            let round = holes.diameter.is_some_and(|d| opening.round && (d - width).abs() <= MATCH_MM);
            return runs_along(opening.axis, holes.axis()) && (round || is_across(holes, opening));
        }
        if let Some(feature) = check.feature.as_ref().filter(|feature| feature.size.is_some()) {
            // A box around several holes says where they are, not how wide each is.
            let carries = |face: &FaceSummary| face.tags.contains(&feature.tag);
            return opening.tags.contains(&feature.tag)
                && self.openings.iter().filter(|o| walls(o, self.faces).any(carries)).count() == 1
                && self.faces.iter().filter(|face| carries(face)).count() == walls(opening, self.faces).filter(|face| carries(face)).count();
        }
        let Some(own) = &opening.body else { return false };
        let bodies: Vec<&str> = std::iter::once(own.as_str()).chain(opening.holds.iter().map(String::as_str)).collect();
        opening.holds.iter().any(|held| check.reads_pair(own, held, &bodies, self.linkage.as_ref(), &self.doc.checks))
    }

    /// Whether a hole helper sized it: a wall its own cutter left stands at
    /// `width`, or is a countersink with no bore under it. The reply's `holes`
    /// measures that one; a teardrop keeps the wall under its roof.
    fn sized(&self, opening: &OpeningMeasure, width: f64) -> bool {
        let bored = walls(opening, self.faces).any(|face| face.surface.kind == "cylinder");
        opening.faces.iter().filter(|&&f| self.helped.contains(&(f as usize))).filter_map(|&f| self.faces.get(f as usize)).any(|face| {
            (face.surface.kind == "cone" && !bored) || face.surface.radius.is_some_and(|r| (2.0 * r - width).abs() <= MATCH_MM)
        })
    }
}

/// Whether the opening is one a `holes: { across }` check counts.
pub(crate) fn is_across(want: &HolesCheck, opening: &OpeningMeasure) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= MATCH_MM;
    !opening.round && want.across.is_some_and(|[a, b]| near(a.min(b), opening.across_mm[0]) && near(a.max(b), opening.across_mm[1]))
}

pub(crate) fn runs_along(axis: [f64; 3], along: Axis) -> bool {
    axis[along.index()].abs() >= ALONG_AXIS
}

fn same_size(a: &OpeningMeasure, b: &OpeningMeasure) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= MATCH_MM;
    a.round == b.round
        && a.through == b.through
        && near(a.across_mm[0], b.across_mm[0])
        && near(a.across_mm[1], b.across_mm[1])
        && near(a.bar_mm, b.bar_mm)
        && (a.through || near(a.depth_mm, b.depth_mm))
        && a.axis.iter().zip(b.axis).all(|(a, b)| (a - b).abs() <= 1e-6)
}

/// `Ø3.4`, or `0.5 mm at its narrowest and 3.317 mm square to that, not round`.
pub(crate) fn size(opening: &OpeningMeasure) -> String {
    let [least, square] = opening.across_mm.map(round_mm);
    if opening.round {
        format!("Ø{least}")
    } else {
        format!("{least} mm at its narrowest and {square} mm square to that, not round")
    }
}

/// Where it stands across its axis when that is a model axis, `along z at
/// (0, 2.75)`; its middle and direction otherwise.
fn place(opening: &OpeningMeasure) -> (String, String) {
    match Axis::ALL.into_iter().find(|axis| runs_along(opening.axis, *axis)) {
        Some(axis) => {
            let [a, b] = axis.across(opening.center).map(round_mm);
            (format!("along {}", axis.name()), format!("({a}, {b})"))
        }
        None => (format!("along {:?}", crate::round_dir(opening.axis)), format!("{:?}", crate::round_point(opening.center))),
    }
}

/// One line for openings of one size: `4 of Ø3.4, through, along z at …`.
fn described(alike: &[&OpeningMeasure]) -> String {
    let first = alike[0];
    let mut s = if alike.len() > 1 { format!("{} of ", alike.len()) } else { String::new() };
    s.push_str(&size(first));
    // A pocket's bar only says what stands on its floor.
    if (first.through || first.round) && first.across_mm[0] - first.bar_mm > MATCH_MM {
        s.push_str(&format!(", narrowed inside to a Ø{} bar", round_mm(first.bar_mm)));
    }
    s.push_str(&if first.through { ", through".to_string() } else { format!(", {} mm deep", round_mm(first.depth_mm)) });
    s.push_str(&format!(", {} at ", place(first).0));
    let places: Vec<String> = alike.iter().take(PLACES_LISTED).map(|o| place(o).1).collect();
    s.push_str(&places.join(" "));
    if alike.len() > PLACES_LISTED {
        s.push_str(&format!(" and {} more", alike.len() - PLACES_LISTED));
    }
    let mut bodies: Vec<&str> = alike.iter().filter_map(|o| o.body.as_deref()).collect();
    bodies.dedup();
    if !bodies.is_empty() {
        s.push_str(&format!(" in {}", bodies.iter().take(PLACES_LISTED).copied().collect::<Vec<_>>().join(", ")));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(checks: serde_json::Value) -> Doc {
        parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "checks": checks, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18, "tag": "bore" }
        ] }))
        .unwrap()
    }

    fn opening(across_mm: [f64; 2], round: bool, depth_mm: f64, through: bool) -> OpeningMeasure {
        OpeningMeasure {
            body: None,
            across_mm,
            bar_mm: across_mm[0],
            round,
            axis: [0.0, 0.0, 1.0],
            center: [0.0, 2.75, 9.0],
            depth_mm,
            through,
            tags: vec!["bore".into()],
            faces: vec![0],
            holds: Vec::new(),
        }
    }

    fn slit() -> OpeningMeasure {
        opening([0.49980, 3.31662], false, 18.0, true)
    }

    fn wall(tag: &str) -> FaceSummary {
        serde_json::from_value(serde_json::json!({
            "area_mm2": 1.0, "centroid": [0, 0, 0], "adjacent": [], "surface": { "kind": "plane" }, "tags": [tag]
        }))
        .unwrap()
    }

    fn unread(checks: serde_json::Value, openings: &[OpeningMeasure], faces: &[FaceSummary]) -> Vec<String> {
        OpeningsReport::of(&doc(checks), openings, faces, &[]).map(|report| report.unchecked).unwrap_or_default()
    }

    #[test]
    fn a_slit_no_check_reads_is_named_by_its_two_widths() {
        let report = OpeningsReport::of(&doc(serde_json::json!([{ "bodies": 1 }, { "watertight": true }])), &[slit()], &[], &[]).unwrap();
        assert_eq!(report.unchecked, ["0.5 mm at its narrowest and 3.317 mm square to that, not round, through, along z at (0, 2.75)"]);
        assert!(report.verdict.starts_with("unchecked: no check reads the size of the part's one opening,"), "{}", report.verdict);
    }

    #[test]
    fn a_check_of_its_size_reads_an_opening_whether_it_passes_or_not() {
        let round = opening([6.0, 6.0], true, 18.0, true);
        let across = serde_json::json!([{ "holes": { "across": [3.317, 0.5] } }]);
        assert!(unread(across, &[slit()], &[]).is_empty(), "either width first");
        let diameter = serde_json::json!([{ "holes": { "diameter": 6 } }]);
        assert!(unread(diameter.clone(), std::slice::from_ref(&round), &[]).is_empty());
        assert_eq!(unread(diameter.clone(), &[slit()], &[]).len(), 1, "a diameter is no word on a slit");
        assert_eq!(unread(serde_json::json!([{ "holes": { "diameter": 6, "axis": "x" } }]), &[round], &[]).len(), 1);
        let stepped = OpeningMeasure { bar_mm: 5.0, ..opening([6.0, 6.0], true, 18.0, true) };
        let bored: FaceSummary = serde_json::from_value(serde_json::json!({
            "area_mm2": 1.0, "centroid": [0, 0, 0], "adjacent": [], "surface": { "kind": "cylinder", "radius": 2.5 }
        }))
        .unwrap();
        let narrow = serde_json::json!({ "holes": { "diameter": 5 } });
        let left = |checks: serde_json::Value, wall: &FaceSummary| unread(checks, std::slice::from_ref(&stepped), std::slice::from_ref(wall)).len();
        assert_eq!(left(serde_json::json!([narrow]), &bored), 1, "the narrow end alone");
        assert_eq!(left(diameter.clone(), &bored), 1, "the wide end alone");
        assert_eq!(left(serde_json::json!([narrow, { "holes": { "diameter": 6 } }]), &bored), 0);
        assert_eq!(left(diameter.clone(), &wall("dome")), 0, "a taper's far end is no bore a check could state");
        let square = opening([6.0, 6.0], false, 18.0, true);
        assert_eq!(unread(diameter, &[square], &[]).len(), 1, "a square is no Ø6");
    }

    #[test]
    fn a_feature_reads_the_one_opening_its_tag_is_the_walls_of() {
        let sized = serde_json::json!([{ "feature": { "tag": "bore", "size": [3.317, 0.5, 18] } }]);
        assert!(unread(sized.clone(), &[slit()], &[wall("bore")]).is_empty());
        assert_eq!(unread(sized.clone(), &[slit()], &[wall("bore"), wall("bore")]).len(), 1, "the tag has faces elsewhere");
        let pair = [slit(), OpeningMeasure { faces: vec![1], ..slit() }];
        assert_eq!(unread(sized, &pair, &[wall("bore"), wall("bore")]).len(), 1, "one box round two holes sizes neither");
        let placed = serde_json::json!([{ "feature": { "tag": "bore", "center": [0, 2.75, 9] } }]);
        assert_eq!(unread(placed, &[slit()], &[wall("bore")]).len(), 1, "a centre is no size");
    }

    #[test]
    fn a_body_standing_in_it_that_a_check_names_reads_it() {
        let own = OpeningMeasure { body: Some("knob".into()), holds: vec!["shaft".into()], ..slit() };
        let bodies = serde_json::json!({ "units": "mm", "root": 2, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 }, { "op": "cylinder", "r": 3, "h": 30 },
            { "op": "bodies", "bodies": [{ "name": "knob", "child": 0 }, { "name": "shaft", "child": 1 }] }
        ], "checks": [{ "clear": ["knob", "shaft"], "atLeast": 0.1 }] });
        let doc = parcad_core::envelope::parse_doc(bodies).unwrap();
        assert!(OpeningsReport::of(&doc, std::slice::from_ref(&own), &[], &[]).is_none());
        assert!(OpeningsReport::of(&doc, &[OpeningMeasure { holds: Vec::new(), ..own }], &[], &[]).is_some());
    }

    #[test]
    fn a_bought_bodys_holes_are_its_makers() {
        let part = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 2, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 }, { "op": "cylinder", "r": 11, "h": 7 },
            { "op": "bodies", "bodies": [{ "name": "knob", "child": 0 }, { "name": "bearing", "child": 1, "bought": "608 bearing" }] }
        ] }))
        .unwrap();
        let of = |body: &str| OpeningMeasure { body: Some(body.into()), ..opening([8.0, 8.0], true, 7.0, true) };
        assert!(OpeningsReport::of(&part, &[of("bearing")], &[], &[]).is_none());
        let both = OpeningsReport::of(&part, &[of("knob"), of("bearing")], &[], &[]).unwrap();
        assert!(both.verdict.starts_with("unchecked: no check reads the size of the part's one opening,"), "{}", both.verdict);
    }

    #[test]
    fn a_body_riding_on_the_same_link_is_not_read_by_a_moves_check() {
        let holding = |held: &str| OpeningMeasure { body: Some("knob".into()), holds: vec![held.into()], ..slit() };
        let part = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 3, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 }, { "op": "cylinder", "r": 3, "h": 30 }, { "op": "cylinder", "r": 30, "h": 3 },
            { "op": "bodies", "bodies": [{ "name": "knob", "child": 0 }, { "name": "shaft", "child": 1 }, { "name": "panel", "child": 2 }] }
        ], "checks": [{ "moves": "all" }], "mechanism": { "joints": [
            { "body": "knob", "turns": { "about": "z", "at": [0, 0, 0] }, "knots": [[0, 0], [1, 90]] }, { "body": "shaft", "on": "knob" }
        ] } }))
        .unwrap();
        assert!(OpeningsReport::of(&part, &[holding("shaft")], &[], &[]).is_some(), "never swept");
        assert!(OpeningsReport::of(&part, &[holding("panel")], &[], &[]).is_none());
    }

    /// A bore of the helper's own diameter that no helper cut, and one a helper did.
    #[test]
    fn a_helper_reads_the_hole_its_own_cutter_left() {
        let part = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 3, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 }, { "op": "cylinder", "r": 2.75, "h": 30 }, { "op": "cylinder", "r": 2.75, "h": 40 },
            { "op": "difference", "base": 0, "tools": [1, 2], "blend": 0 }
        ] }))
        .unwrap();
        let wall = |maker: u32| -> FaceSummary {
            serde_json::from_value(serde_json::json!({
                "area_mm2": 1.0, "centroid": [0, 0, 0], "adjacent": [], "surface": { "kind": "cylinder", "radius": 2.75 }, "made_by": [[maker, 3]]
            }))
            .unwrap()
        };
        let helper: SizedHole = serde_json::from_value(serde_json::json!({
            "hole": "M5 normal", "nominal_mm": 5.5, "standard": "ISO 273", "drawn_mm": 5.5, "from": "uncalibrated", "nodes": [1]
        }))
        .unwrap();
        let bore = |face: u32| OpeningMeasure { faces: vec![face], ..opening([5.5, 5.5], true, 18.0, true) };
        let unread = |openings: &[OpeningMeasure]| OpeningsReport::of(&part, openings, &[wall(1), wall(2)], std::slice::from_ref(&helper)).map_or(0, |r| r.unchecked.len());
        assert_eq!(unread(&[bore(0)]), 0);
        assert_eq!(unread(&[bore(1)]), 1, "the same diameter is not the same hole");
    }

    #[test]
    fn alike_openings_are_one_line_and_a_shallow_mark_is_none() {
        let plate = [
            opening([3.4, 3.4], true, 5.0, true),
            opening([3.4, 3.4], true, 5.0, true),
            opening([4.0, 6.0], false, 0.6, false),
            opening([20.0, 50.0], false, 12.0, false),
        ];
        assert_eq!(
            unread(serde_json::json!([]), &plate, &[]),
            [
                "20 mm at its narrowest and 50 mm square to that, not round, 12 mm deep, along z at (0, 2.75)",
                "2 of Ø3.4, through, along z at (0, 2.75) (0, 2.75)",
            ]
        );
        assert!(unread(serde_json::json!([]), &plate[2..3], &[]).is_empty(), "lettering alone is no verdict");
    }
}
