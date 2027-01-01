//! The openings whose size nothing reads: what "passed" leaves unsaid until
//! the reply names it. docs/PERCEPTION.md §54.

use crate::holes::{hole_reports, walls_of, Built};
use crate::loosest::gaps_of_the_fit;
use crate::{round_mm, EvaluationSnapshot, SizedHole};
use parcad_core::checks::{Check, HolesCheck, MATCH_MM};
use parcad_core::graph::{Doc, Op};
use parcad_core::view::Axis;
use parcad_occt::protocol::{FaceSummary, LoosestGap, OpeningMeasure, WidestGap, FITS_FROM};
use serde::Serialize;
use std::collections::BTreeSet;

/// A blind opening shallower than this is a mark, not a fit, mm: lettering
/// and grip lines are 0.2 to 0.8 deep.
const SHALLOW_MM: f64 = 1.0;
/// A blind pocket is narrowed where its bar is at least this share of its
/// width: crush ribs in a magnet's or a nut's. Under it something stands in the
/// pocket, as a box has its posts, and a round one has posts less often.
const ROUND_FIT_SHARE: f64 = 0.5;
const FIT_SHARE: f64 = 0.95;
/// A bar this little under the width is a fitted curve's own waver, mm.
const WAVER_MM: f64 = 0.05;
/// A gap up to this wide is what a printed fit has, mm: 0.1 to 0.3 a side, and
/// more in the corner of a square pocket round a rounded lip.
const FIT_GAP_MM: f64 = 0.5;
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
    pub fn of(doc: &Doc, openings: &[OpeningMeasure], loosest: &[LoosestGap], faces: &[FaceSummary], sized: &[SizedHole]) -> Option<Self> {
        // A bought body's holes are its maker's.
        let bought = |o: &OpeningMeasure| doc.bodies().is_some_and(|bodies| bodies.iter().any(|b| b.bought.is_some() && Some(&b.name) == o.body.as_ref()));
        let fits: Vec<&OpeningMeasure> =
            openings.iter().filter(|o| (o.through || o.depth_mm >= SHALLOW_MM) && !threaded(doc, o, faces) && !bought(o)).collect();
        let names = doc.names();
        let linkages = doc.linkages().unwrap_or_default();
        let reads = doc.checks.iter().map(|check| check.pairs_read(&names, &linkages, &doc.checks)).collect();
        let helped = walls_of(doc, faces, &sized.iter().flat_map(|hole| hole.nodes.iter().copied()).collect::<Vec<_>>());
        let part = Part { doc, faces, openings: &fits, loosest, reads, helped };
        let mut unread: Vec<(&OpeningMeasure, Unread)> = fits.iter().filter_map(|o| Some((*o, part.leaves(o)?))).collect();
        if unread.is_empty() {
            return None;
        }
        // The section most easily drawn wrong first, then the deepest.
        unread.sort_by(|(a, _), (b, _)| (a.round, !a.through).cmp(&(b.round, !b.through)).then(b.depth_mm.total_cmp(&a.depth_mm)));
        let mut alike: Vec<(Vec<&OpeningMeasure>, Unread)> = Vec::new();
        for &(opening, what) in &unread {
            match alike.iter_mut().find(|(group, of)| *of == what && same_size(group[0], opening)) {
                Some((group, _)) => group.push(opening),
                None => alike.push((vec![opening], what)),
            }
        }
        let mut unchecked: Vec<String> = alike.iter().take(SIZES_LISTED).map(|(group, what)| described(group, *what, faces, loosest)).collect();
        if alike.len() > SIZES_LISTED {
            unchecked.push(format!("and {} more sizes; probe_part with holes: true lists the round ones", alike.len() - SIZES_LISTED));
        }
        let narrow = unread.iter().any(|(o, _)| !o.bar_is_least && narrowed(o, faces));
        Some(Self { verdict: verdict(&unread, fits.len(), narrow), unchecked })
    }
}

impl EvaluationSnapshot {
    /// Sets the holes the script's helpers sized, measured, and leaves them
    /// out of the openings nothing reads.
    pub fn with_sized_holes(&mut self, sized: &[SizedHole], built: &Built) {
        (self.holes, self.holes_note) = hole_reports(sized, built);
        self.verdicts.openings = OpeningsReport::of(built.doc, &self.openings, &self.loosest, built.faces, sized);
    }
}

fn verdict(unread: &[(&OpeningMeasure, Unread)], of: usize, narrow: bool) -> String {
    let (loose, unread_sizes): (Vec<_>, Vec<_>) = unread.iter().partition(|(_, what)| matches!(what, Unread::Loose(_)));
    let count = |n: usize| match (n, of) {
        (1, 1) => ("the part's one opening".to_string(), "it is"),
        (1, of) => (format!("1 of the part's {of} openings"), "it is"),
        (n, of) if n == of => (format!("the part's {of} openings"), "they are"),
        (n, of) => (format!("{n} of the part's {of} openings"), "they are"),
    };
    let widest = "atMost, the widest gap it may have, to the check of the two bodies";
    if unread_sizes.is_empty() {
        let (what, _) = count(loose.len());
        return format!(
            "unchecked: a body stands loosely in {what}, and the check of the two holds only the least gap, so a hole of the \
             wrong shape passes. The part is not ready while a gap below is wider than anyone asked for: fix the hole or \
             the body, or ask the user whether it is meant. Then add {widest}."
        );
    }
    let (what, they) = count(unread_sizes.len());
    // No numbers of its own: a reader sets the slit it measured against an example's D-bore and finds them alike.
    let form = match (unread_sizes.iter().any(|(o, _)| !o.round), unread_sizes.iter().any(|(o, _)| o.round)) {
        (true, false) => "{ holes: { across: [least width, the width square to it] } }",
        (false, _) => "{ holes: { diameter } }",
        (true, true) => "{ holes: { diameter } }, or for one that is not round { holes: { across: [least width, the width square to it] } }",
    };
    let along = |axis: Axis| unread_sizes.iter().any(|(o, _)| runs_along(o.axis, axis));
    let sideways = if along(Axis::X) || along(Axis::Y) { ", with axis: \"x\" or \"y\" for one along it" } else { "" };
    let slanted = unread_sizes.iter().any(|(o, _)| !Axis::ALL.into_iter().any(|axis| runs_along(o.axis, axis)));
    let slanted = if slanted { "; one on a slant as { feature: { tag, size } }, its cutter tagged" } else { "" };
    let bar = if narrow { "; one narrowed inside takes bar too, the round bar that has to go in" } else { "" };
    let loose = if loose.is_empty() { String::new() } else { format!("; for one a body stands loosely in, add {widest}") };
    let by_its_body = if unread_sizes.iter().any(|(o, _)| !o.round) {
        " Two widths do not say the whole shape of a hole that is not round: where something goes into it, draw that thing as a \
         body of its own, by its own sizes and .reference() if it is not printed, and check { clear: [the two bodies], atLeast: \
         the least gap, atMost: the widest }."
    } else {
        ""
    };
    format!(
        "unchecked: no check reads the size of {what}, so nothing above says {they} right: a wrong one passes. Before \
         saying the part is done, compare each below with what has to go in it, and fix or tell the user of any that is \
         not what was asked. Then write the size asked for, never the one measured, as a check: {form}{sideways}{bar}{slanted}{loose}.{by_its_body} Where nobody gave \
         a size, tell the user what it measures."
    )
}

/// Whether a thread's own flanks are among its walls: a thread is held to its
/// closed form where it is cut.
fn threaded(doc: &Doc, opening: &OpeningMeasure, faces: &[FaceSummary]) -> bool {
    let first_makers = walls(opening, faces).flat_map(|face| face.made_by.iter().filter_map(|chain| chain.first()));
    first_makers.filter_map(|&node| doc.nodes.get(node as usize)).any(|node| matches!(node.op, Op::Thread { .. }))
}

/// Whether its widths leave unsaid what goes in: a rib, a detent, a narrower
/// step or the arms of a cross let a thinner bar in than the least width. The
/// foot of a pocket is no such place, and a box with posts in it is no fit.
fn narrowed(opening: &OpeningMeasure, faces: &[FaceSummary]) -> bool {
    if opening.bar_is_least {
        return opening.through;
    }
    let least = opening.across_mm[0];
    let a_fit = opening.bar_mm >= least * if opening.round { ROUND_FIT_SHARE } else { FIT_SHARE };
    let stepped = steps_to_its_bar(opening, faces);
    let waver = if stepped { MATCH_MM } else { WAVER_MM };
    least - opening.bar_mm > waver && (opening.through || a_fit || stepped)
}

/// Whether the bar that goes in is a narrower bore of the same hole.
fn steps_to_its_bar(opening: &OpeningMeasure, faces: &[FaceSummary]) -> bool {
    let bored = |face: &FaceSummary| {
        face.surface.kind == "cylinder" && face.surface.radius.is_some_and(|r| (2.0 * r - opening.bar_mm).abs() <= MATCH_MM)
    };
    opening.round && walls(opening, faces).any(bored)
}

fn walls<'a>(opening: &'a OpeningMeasure, faces: &'a [FaceSummary]) -> impl Iterator<Item = &'a FaceSummary> {
    opening.faces.iter().filter_map(|&f| faces.get(f as usize))
}

/// The two things a check can read of an opening.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Width,
    Bar,
}

/// What of an opening is left for the reply to name.
#[derive(Clone, Copy, PartialEq)]
enum Unread {
    Size,
    /// Its widths are read, and the thinner bar that goes in is not.
    Bar,
    /// A check holds the least gap round the body in it, and nothing the
    /// widest, which is that one of the measured gaps.
    Loose(usize),
}

/// What decides whether an opening of the part is read.
struct Part<'a> {
    doc: &'a Doc,
    faces: &'a [FaceSummary],
    openings: &'a [&'a OpeningMeasure],
    loosest: &'a [LoosestGap],
    /// The pairs of bodies each check measures against each other, check by check.
    reads: Vec<Vec<[String; 2]>>,
    /// The faces the hole helpers' own cutters left.
    helped: BTreeSet<usize>,
}

impl Part<'_> {
    /// What of `opening` nothing reads; none when everything is read.
    fn leaves(&self, opening: &OpeningMeasure) -> Option<Unread> {
        let reads = |of: Of| {
            let width = if of == Of::Width { opening.across_mm[0] } else { opening.bar_mm };
            self.sized(opening, width) || self.doc.checks.iter().zip(&self.reads).any(|(check, pairs)| self.checks(check, pairs, opening, of))
        };
        match reads(Of::Width) {
            false => Some(self.loose_in(opening).map_or(Unread::Size, Unread::Loose)),
            true if narrowed(opening, self.faces) && !reads(Of::Bar) => Some(Unread::Bar),
            true => None,
        }
    }

    /// Whether `check` fails when that measure of this opening is another.
    fn checks(&self, check: &Check, pairs: &[[String; 2]], opening: &OpeningMeasure, of: Of) -> bool {
        if let Some(holes) = &check.holes {
            let is_the_bar = |size: Option<f64>| size.is_some_and(|size| !opening.bar_is_least && (size - opening.bar_mm).abs() <= MATCH_MM);
            let read = match of {
                Of::Width => is_sized(holes, opening),
                // A step's own bore has a rim a diameter finds; a detent has none, and that check read another hole.
                Of::Bar => {
                    is_the_bar(holes.diameter) && steps_to_its_bar(opening, self.faces) || is_sized(holes, opening) && is_the_bar(holes.bar)
                }
            };
            return runs_along(opening.axis, holes.axis()) && read;
        }
        if let Some(feature) = check.feature.as_ref().filter(|feature| feature.size.is_some()) {
            // A box around several holes says where they are, not how wide each is.
            let carries = |face: &FaceSummary| face.tags.contains(&feature.tag);
            return opening.tags.contains(&feature.tag)
                && self.openings.iter().filter(|o| walls(o, self.faces).any(carries)).count() == 1
                && self.faces.iter().filter(|face| carries(face)).count() == walls(opening, self.faces).filter(|face| carries(face)).count();
        }
        let Some(own) = &opening.body else { return false };
        let reads = |held: &str| pairs.iter().any(|[a, b]| (a == own && b == held) || (a == held && b == own));
        opening
            .holds
            .iter()
            .filter(|held| reads(held))
            .any(|held| self.holds_the_widest(check, opening, held))
    }

    /// Whether a check of the pair says enough of the hole: it names the widest
    /// gap, or that is as small as a fit's all round. The least gap of a post
    /// in a box, or of a key beside its shaft, says nothing of the hole.
    fn holds_the_widest(&self, check: &Check, opening: &OpeningMeasure, held: &str) -> bool {
        let Some(gap) = self.gaps_in(opening).map(|(_, gap)| gap).find(|gap| gap.body == held) else { return check.at_most.is_none() };
        if check.at_most.is_some() {
            return gaps_of_the_fit(self.loosest, &gap.hole, held).iter().any(|judged| std::ptr::eq(*judged, gap));
        }
        gap.widest.as_ref().is_some_and(|widest| widest.mm <= FIT_GAP_MM + MATCH_MM)
    }

    /// The gaps measured in this opening.
    fn gaps_in<'b>(&'b self, opening: &'b OpeningMeasure) -> impl Iterator<Item = (usize, &'b LoosestGap)> + 'b {
        let own = |gap: &LoosestGap| Some(&gap.hole) == opening.body.as_ref() && opening.faces.iter().any(|face| gap.walls.contains(face));
        self.loosest.iter().enumerate().filter(move |(_, gap)| own(gap))
    }

    /// The gap in it to name, wider than a fit's.
    fn loose_in(&self, opening: &OpeningMeasure) -> Option<usize> {
        let is_loose = |gap: &LoosestGap| gap.widest.as_ref().is_some_and(|widest| widest.fills >= FITS_FROM && widest.mm > FIT_GAP_MM + MATCH_MM);
        self.gaps_in(opening).find(|(_, gap)| is_loose(gap)).map(|(i, _)| i)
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

/// Whether the opening is one of the size a `holes` check asks for. A round
/// wall with ribs along it is still of its diameter.
pub(crate) fn is_sized(want: &HolesCheck, opening: &OpeningMeasure) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= MATCH_MM;
    let [least, square] = opening.across_mm;
    // A spline's bore is round between its teeth, and 13 × 13 to whoever drew it.
    let by_widths = !opening.round || least - opening.bar_mm > MATCH_MM;
    want.diameter.is_some_and(|d| opening.round && near(d, least))
        || by_widths && want.across.is_some_and(|[a, b]| near(a.min(b), least) && near(a.max(b), square))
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
        && a.bar_is_least == b.bar_is_least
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
fn described(alike: &[&OpeningMeasure], what: Unread, faces: &[FaceSummary], loosest: &[LoosestGap]) -> String {
    let first = alike[0];
    // The two lugs of a clevis are one hole, as a `holes` check counts them; two pockets back to back are two.
    let mut apart: Vec<(Option<&str>, String)> = Vec::new();
    for spot in alike.iter().map(|o| (o.body.as_deref(), place(o).1)) {
        if !first.through || !apart.contains(&spot) {
            apart.push(spot);
        }
    }
    let mut s = if apart.len() > 1 { format!("{} of ", apart.len()) } else { String::new() };
    s.push_str(&size(first));
    if first.bar_is_least {
        s.push_str(", the widest bar that goes in not measured");
    } else if narrowed(first, faces) {
        s.push_str(&format!(", narrowed inside to a Ø{} bar", round_mm(first.bar_mm)));
    }
    s.push_str(&if first.through { ", through".to_string() } else { format!(", {} mm deep", round_mm(first.depth_mm)) });
    s.push_str(&format!(", {} at ", place(first).0));
    let places: Vec<&str> = apart.iter().take(PLACES_LISTED).map(|(_, at)| at.as_str()).collect();
    s.push_str(&places.join(" "));
    if apart.len() > PLACES_LISTED {
        s.push_str(&format!(" and {} more", apart.len() - PLACES_LISTED));
    }
    let mut bodies: Vec<&str> = apart.iter().filter_map(|(body, _)| *body).collect();
    bodies.dedup();
    if !bodies.is_empty() {
        s.push_str(&format!(" in {}", bodies.iter().take(PLACES_LISTED).copied().collect::<Vec<_>>().join(", ")));
    }
    match what {
        Unread::Size => {}
        Unread::Bar => s.push_str(": its width is checked, the bar that goes in is not"),
        Unread::Loose(gap) => {
            let LoosestGap { body, widest, .. } = &loosest[gap];
            if let Some(WidestGap { mm, at_mm: [wall, _], .. }) = widest {
                let [x, y, z] = crate::round_point(*wall);
                s.push_str(&format!(": the gap round {body} is up to {} mm wide, at ({x}, {y}, {z}), and no check says how wide it may be", round_mm(*mm)));
            }
        }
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

    fn bodied(checks: serde_json::Value) -> Doc {
        parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 2, "checks": checks, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 },
            { "op": "cylinder", "r": 5, "h": 30 },
            { "op": "bodies", "bodies": [{ "name": "hub", "child": 0 }, { "name": "shaft", "child": 1 }] }
        ] }))
        .unwrap()
    }

    fn opening(across_mm: [f64; 2], round: bool, depth_mm: f64, through: bool) -> OpeningMeasure {
        OpeningMeasure {
            body: None,
            across_mm,
            bar_mm: across_mm[0],
            bar_is_least: false,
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
        OpeningsReport::of(&doc(checks), openings, &[], faces, &[]).map(|report| report.unchecked).unwrap_or_default()
    }

    #[test]
    fn a_slit_no_check_reads_is_named_by_its_two_widths() {
        let report = OpeningsReport::of(&doc(serde_json::json!([{ "bodies": 1 }, { "watertight": true }])), &[slit()], &[], &[], &[]).unwrap();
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
        let detent = std::slice::from_ref(&stepped);
        assert_eq!(unread(serde_json::json!([narrow, { "holes": { "diameter": 6 } }]), detent, &[]).len(), 1, "a Ø5 somewhere else");
        let press_fit = OpeningMeasure { bar_mm: 5.96, ..stepped.clone() };
        let land: FaceSummary = serde_json::from_value(serde_json::json!({
            "area_mm2": 1.0, "centroid": [0, 0, 0], "adjacent": [], "surface": { "kind": "cylinder", "radius": 2.98 }
        }))
        .unwrap();
        assert_eq!(unread(diameter.clone(), &[press_fit], &[land]).len(), 1, "a step is exact, however small");
        let square = opening([6.0, 6.0], false, 18.0, true);
        assert_eq!(unread(diameter, &[square], &[]).len(), 1, "a square is no Ø6");
    }

    /// The least gap passes a keyway twice as wide as its key.
    #[test]
    fn a_body_loose_in_its_hole_is_named_until_a_check_holds_the_widest_gap() {
        let keyed = OpeningMeasure { body: Some("hub".into()), holds: vec!["shaft".into()], ..opening([10.2, 11.6], false, 18.0, true) };
        let gap = |mm: f64, fills: f64| LoosestGap {
            hole: "hub".into(),
            body: "shaft".into(),
            on_axis: 0,
            walls: vec![0],
            widest: Some(WidestGap { mm, at_mm: [[3.0, 5.81, 0.0], [1.5, 5.81, 0.0]], fills }),
        };
        let left = |check: serde_json::Value, gap: LoosestGap| {
            OpeningsReport::of(&bodied(serde_json::json!([check])), std::slice::from_ref(&keyed), &[gap], &[], &[])
        };
        let least = serde_json::json!({ "clear": ["hub", "shaft"], "atLeast": 0.05 });
        assert!(left(least.clone(), gap(0.1, 0.96)).is_none(), "as near all round as a fit is");
        let report = left(least.clone(), gap(1.5, 0.9)).unwrap();
        assert!(report.unchecked[0].ends_with("in hub: the gap round shaft is up to 1.5 mm wide, at (3, 5.81, 0), and no check says how wide it may be"), "{:?}", report.unchecked);
        assert!(report.verdict.starts_with("unchecked: a body stands loosely in the part's one opening,"), "{}", report.verdict);
        let post = left(least, gap(18.0, 0.1)).unwrap();
        assert!(post.verdict.starts_with("unchecked: no check reads the size"), "a post in a box is no fit: {}", post.verdict);
        let widest = serde_json::json!({ "clear": ["hub", "shaft"], "atLeast": 0.05, "atMost": 0.2 });
        assert!(left(widest.clone(), gap(1.5, 0.9)).is_none(), "the check itself fails");
        assert!(left(widest, gap(18.0, 0.1)).is_none(), "and so it does of a post in a box");
        let least = serde_json::json!({ "clear": ["hub", "shaft"], "atLeast": 0.05 });
        let uncut = left(least, LoosestGap { widest: None, ..gap(0.0, 0.0) }).unwrap();
        assert!(uncut.verdict.starts_with("unchecked: no check reads the size"), "what is not measured is not read: {}", uncut.verdict);
    }

    /// Crush ribs, a detent, the arms of a cross: a width is no word on them.
    #[test]
    fn a_bar_thinner_than_the_width_is_read_by_name() {
        let ribbed = OpeningMeasure { bar_mm: 9.8, ..opening([10.0, 10.0], true, 5.0, false) };
        let bore = serde_json::json!([{ "holes": { "diameter": 10 } }]);
        let left = unread(bore, std::slice::from_ref(&ribbed), &[]);
        assert_eq!(left.len(), 1);
        assert!(left[0].starts_with("Ø10, narrowed inside to a Ø9.8 bar, 5 mm deep"), "{left:?}");
        assert!(left[0].ends_with("its width is checked, the bar that goes in is not"), "{left:?}");
        let stated = serde_json::json!([{ "holes": { "diameter": 10, "bar": 9.8 } }]);
        assert!(unread(stated, std::slice::from_ref(&ribbed), &[]).is_empty());
        let another = serde_json::json!([{ "holes": { "diameter": 10, "bar": 9.5 } }]);
        assert_eq!(unread(another, std::slice::from_ref(&ribbed), &[]).len(), 1, "said of another hole of that width");
        let unsettled = OpeningMeasure { bar_mm: 0.1, bar_is_least: true, ..opening([94.0, 94.0], true, 92.0, true) };
        let hollow = unread(serde_json::json!([{ "holes": { "diameter": 94 } }]), &[unsettled], &[]);
        assert!(hollow[0].starts_with("Ø94, the widest bar that goes in not measured, through, along z at"), "no number for it: {hollow:?}");
        let posts = OpeningMeasure { bar_mm: 12.0, ..opening([44.0, 64.0], false, 20.0, false) };
        assert!(unread(serde_json::json!([{ "holes": { "across": [44, 64] } }]), &[posts], &[]).is_empty(), "a box with posts in it");
        let nut_trap = OpeningMeasure { bar_mm: 5.3, ..opening([5.5, 6.351], false, 3.0, false) };
        assert_eq!(unread(serde_json::json!([{ "holes": { "across": [5.5, 6.351] } }]), &[nut_trap], &[]).len(), 1, "crush ribs in a hexagon");
        let cross = OpeningMeasure { bar_mm: 5.657, ..opening([12.0, 12.0], false, 18.0, true) };
        assert_eq!(unread(serde_json::json!([{ "holes": { "across": [12, 12] } }]), std::slice::from_ref(&cross), &[]).len(), 1);
        assert!(unread(serde_json::json!([{ "holes": { "across": [12, 12], "bar": 5.657 } }]), &[cross], &[]).is_empty());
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
        assert!(OpeningsReport::of(&doc, std::slice::from_ref(&own), &[], &[], &[]).is_none());
        assert!(OpeningsReport::of(&doc, &[OpeningMeasure { holds: Vec::new(), ..own }], &[], &[], &[]).is_some());
    }

    #[test]
    fn a_bought_bodys_holes_are_its_makers() {
        let part = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 2, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 }, { "op": "cylinder", "r": 11, "h": 7 },
            { "op": "bodies", "bodies": [{ "name": "knob", "child": 0 }, { "name": "bearing", "child": 1, "bought": "608 bearing" }] }
        ] }))
        .unwrap();
        let of = |body: &str| OpeningMeasure { body: Some(body.into()), ..opening([8.0, 8.0], true, 7.0, true) };
        assert!(OpeningsReport::of(&part, &[of("bearing")], &[], &[], &[]).is_none());
        let both = OpeningsReport::of(&part, &[of("knob"), of("bearing")], &[], &[], &[]).unwrap();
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
        assert!(OpeningsReport::of(&part, &[holding("shaft")], &[], &[], &[]).is_some(), "never swept");
        assert!(OpeningsReport::of(&part, &[holding("panel")], &[], &[], &[]).is_none());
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
        let unread = |openings: &[OpeningMeasure]| OpeningsReport::of(&part, openings, &[], &[wall(1), wall(2)], std::slice::from_ref(&helper)).map_or(0, |r| r.unchecked.len());
        assert_eq!(unread(&[bore(0)]), 0);
        assert_eq!(unread(&[bore(1)]), 1, "the same diameter is not the same hole");
    }

    /// A check is along z until told otherwise, and along no slant at all.
    #[test]
    fn the_check_it_asks_for_can_pass_on_a_hole_that_is_not_along_z() {
        let along = |axis: [f64; 3]| {
            let hole = OpeningMeasure { axis, ..opening([3.3, 3.3], true, 5.0, true) };
            OpeningsReport::of(&doc(serde_json::json!([])), &[hole], &[], &[], &[]).unwrap().verdict
        };
        assert!(along([0.0, 0.0, 1.0]).contains("as a check: { holes: { diameter } }. Where"));
        assert!(along([1.0, 0.0, 0.0]).contains("{ holes: { diameter } }, with axis: \"x\" or \"y\" for one along it. Where"));
        assert!(along([0.5, 0.0, 0.866]).contains("; one on a slant as { feature: { tag, size } }, its cutter tagged. Where"));
    }

    #[test]
    fn alike_openings_are_one_line_and_a_shallow_mark_is_none() {
        let plate = [
            opening([3.4, 3.4], true, 5.0, true),
            OpeningMeasure { center: [30.0, 2.75, 9.0], ..opening([3.4, 3.4], true, 5.0, true) },
            OpeningMeasure { center: [30.0, 2.75, 40.0], ..opening([3.4, 3.4], true, 5.0, true) },
            opening([4.0, 6.0], false, 0.6, false),
            opening([20.0, 50.0], false, 12.0, false),
        ];
        assert_eq!(
            unread(serde_json::json!([]), &plate, &[]),
            [
                "20 mm at its narrowest and 50 mm square to that, not round, 12 mm deep, along z at (0, 2.75)",
                "2 of Ø3.4, through, along z at (0, 2.75) (30, 2.75)",
            ]
        );
        assert!(unread(serde_json::json!([]), &plate[3..4], &[]).is_empty(), "lettering alone is no verdict");
    }
}
