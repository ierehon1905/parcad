//! The `holes` check: the holes of a size the finished part has, round ones by
//! their rims and any other by its walls.

use super::*;
use crate::openings;
use parcad_core::view::Axis;
use parcad_occt::protocol::OpeningMeasure;

/// A failure lists at most this many holes; a plate of 200 is not a reply.
const MAX_HOLES_LISTED: usize = 16;

/// One hole a check counts, round or not.
struct Counted<'a> {
    body: Option<&'a str>,
    center: [f64; 3],
    through: Option<bool>,
}

/// The holes of the check's size along its axis: how many, whether each goes
/// through, and whether one stands at every place it names, two where it names
/// a place twice: blind holes from opposite ends share one. A failure lists
/// every hole the part has, so a Ø12 read for a Ø6, or a slit read for a
/// D-bore, is in front of the reader rather than a count of zero.
pub(super) fn judge_holes(check: &Check, found: &[HoleMeasure], openings: &[OpeningMeasure]) -> Option<FailedCheck> {
    let want = check.holes.as_ref().expect("holes");
    let axis = want.axis();
    // What one drill makes in one body is one hole, whatever gap it crosses, and it stops in one place at most.
    let one_hole = |a: (Option<&str>, [f64; 3]), b: (Option<&str>, [f64; 3])| {
        let ([ax, ay], [bx, by]) = (axis.across(a.1), axis.across(b.1));
        a.0 == b.0 && (ax - bx).hypot(ay - by) <= MATCH_MM
    };
    let (sized, another_bar): (Vec<&OpeningMeasure>, Vec<&OpeningMeasure>) = openings
        .iter()
        .filter(|o| openings::runs_along(o.axis, axis) && openings::is_sized(want, o))
        .partition(|o| want.bar.is_none_or(|bar| (o.bar_mm - bar).abs() <= MATCH_MM));
    let mut matching: Vec<Counted> = Vec::new();
    if let (Some(d), None) = (want.diameter, want.bar) {
        let rimmed = found.iter().filter(|h| runs_along(h, axis) && (h.diameter_mm - d).abs() <= MATCH_MM);
        matching.extend(rimmed.map(|h| {
            // One rim does not say where the other end is; the hole's walls do.
            let walls = || sized.iter().find(|o| one_hole((o.body.as_deref(), o.center), (h.body.as_deref(), h.center))).map(|o| o.through);
            Counted { body: h.body.as_deref(), center: h.center, through: h.through.or_else(walls) }
        }));
    }
    let rimmed = matching.len();
    for o in sized {
        let body = o.body.as_deref();
        let one_drill = |(i, h): (usize, &Counted)| {
            one_hole((h.body, h.center), (body, o.center)) && (i < rimmed || o.through || h.through == Some(true))
        };
        match matching.iter().enumerate().position(one_drill) {
            // Its rims have said already.
            Some(i) if i < rimmed => {}
            Some(i) => matching[i].through = matching[i].through.map(|through| through && o.through),
            // A hole that is not round, or is between curved faces, has no rim.
            None => matching.push(Counted { body, center: o.center, through: Some(o.through) }),
        }
    }
    let holes = |n: usize| {
        let noun = if n == 1 { "hole" } else { "holes" };
        let bar = want.bar.map_or(String::new(), |bar| format!(" letting a Ø{bar} bar in"));
        if want.across.is_some() { format!("{noun} {}{bar}", want.size()) } else { format!("{} {noun}{bar}", want.size()) }
    };
    let mut wrong = Vec::new();
    match want.wanted() {
        Some(n) if matching.len() != n => {
            wrong.push(format!("{} {} along {}, not {n}", matching.len(), holes(matching.len()), axis.name()))
        }
        None if matching.is_empty() => wrong.push(format!("no {} along {}", holes(1), axis.name())),
        _ => {}
    }
    if let Some(through) = want.through {
        for h in matching.iter().filter(|h| h.through != Some(through)) {
            let [a, b] = axis.across(h.center).map(crate::round_mm);
            let end = match h.through {
                Some(true) => "goes through",
                Some(false) => "is blind",
                None => "has one circular rim, its other end on a slanted or curved face, so through is not measured",
            };
            let line = format!("the one at ({a}, {b}) {end}");
            if !wrong.contains(&line) {
                wrong.push(line);
            }
        }
    }
    let mut in_line = Vec::new();
    for (i, [a, b]) in want.at.iter().enumerate() {
        let near = |[x, y]: [f64; 2]| (x - a).hypot(y - b) <= MATCH_MM;
        if want.at[..i].iter().any(|&place| near(place)) {
            continue;
        }
        let asked = want.at.iter().filter(|&&place| near(place)).count();
        match matching.iter().filter(|h| near(axis.across(h.center))).count() {
            0 => wrong.push(format!("none at ({a}, {b})")),
            got if got < asked => wrong.push(format!("{got} at ({a}, {b}), not {asked}")),
            got if got > asked => in_line.push(format!("{got} at ({a}, {b})")),
            _ => {}
        }
    }
    if let Some(first) = in_line.first() {
        let more = if in_line.len() > 1 { format!(", and the same at {} more", in_line.len() - 1) } else { String::new() };
        wrong.push(format!("{first}{more}, one behind the other and not joined: each is a hole, so list its place once for each"));
    }
    if wrong.is_empty() {
        return None;
    }
    wrong.extend(another_bar.iter().take(MAX_HOLES_LISTED).map(|o| {
        let [a, b] = axis.across(o.center).map(crate::round_mm);
        format!("the one at ({a}, {b}) lets a Ø{} bar in", crate::round_mm(o.bar_mm))
    }));
    let not_round: Vec<&OpeningMeasure> = openings.iter().filter(|o| !o.round).collect();
    if matching.is_empty() && another_bar.is_empty() {
        match want.diameter {
            Some(_) if !not_round.is_empty() => wrong.push(
                "a hole that is not round is checked by its two widths, the ones asked for: \
                 { holes: { across: [least width, the width square to it] } }"
                    .to_string(),
            ),
            None if want.across.is_some_and(|[a, b]| (a - b).abs() <= MATCH_MM) && not_round.len() < openings.len() => {
                wrong.push("a round hole is checked as { holes: { diameter } }".to_string())
            }
            _ => {}
        }
    }
    let mut f = FailedCheck::of(check);
    let mut round: Vec<serde_json::Value> = found.iter().map(|h| described(h, openings.iter().find(|o| is_its_rim(h, o)))).collect();
    let on_no_rim = |o: &&OpeningMeasure| o.round && !found.iter().any(|h| is_its_rim(h, o));
    round.extend(openings.iter().filter(on_no_rim).map(described_opening));
    let other: Vec<serde_json::Value> = not_round.into_iter().map(described_opening).collect();
    let mut listed = if want.diameter.is_some() { [round, other].concat() } else { [other, round].concat() };
    listed.truncate(MAX_HOLES_LISTED);
    f.measured = Some(if listed.is_empty() {
        serde_json::json!("no round hole: none of the part's circular edges is the rim of one, and it has no opening of another section")
    } else {
        serde_json::Value::Array(listed)
    });
    f.mismatch = Some(wrong.join("; "));
    Some(f)
}

/// Whether a round rim is one end of that opening.
fn is_its_rim(h: &HoleMeasure, o: &OpeningMeasure) -> bool {
    let from = [0, 1, 2].map(|i| o.center[i] - h.center[i]);
    let beside = |i: usize, j: usize| from[i] * h.axis[j] - from[j] * h.axis[i];
    let off_its_line = beside(0, 1).hypot(beside(1, 2)).hypot(beside(2, 0));
    o.round && h.body == o.body && off_its_line <= MATCH_MM && (h.diameter_mm - o.across_mm[0]).abs() <= MATCH_MM
}

/// The bar that goes in, where that is less than the hole is wide.
fn with_its_bar(out: &mut serde_json::Value, o: &OpeningMeasure) {
    if o.across_mm[0] - o.bar_mm > MATCH_MM {
        out["bar"] = serde_json::json!(crate::round_mm(o.bar_mm));
    }
}

/// One opening with no circular rim, as [`described`] lists a hole that has one.
fn described_opening(o: &OpeningMeasure) -> serde_json::Value {
    let mut out = if o.round {
        serde_json::json!({ "diameter": crate::round_mm(o.across_mm[0]) })
    } else {
        serde_json::json!({ "across": o.across_mm.map(crate::round_mm) })
    };
    with_its_bar(&mut out, o);
    placed(&mut out, o.axis, o.center);
    out["through"] = serde_json::json!(o.through);
    out["length_mm"] = serde_json::json!(crate::round_mm(o.depth_mm));
    if let Some(body) = &o.body {
        out["body"] = serde_json::json!(body);
    }
    out
}

/// Where a hole stands across its axis when that is a model axis, its centre
/// and direction otherwise.
fn placed(out: &mut serde_json::Value, along: [f64; 3], center: [f64; 3]) {
    match Axis::ALL.into_iter().find(|axis| openings::runs_along(along, *axis)) {
        Some(axis) => {
            out["along"] = serde_json::json!(axis.name());
            out["at"] = serde_json::json!(axis.across(center).map(crate::round_mm));
        }
        None => {
            out["along"] = serde_json::json!(crate::round_dir(along));
            out["center"] = serde_json::json!(crate::round_point(center));
        }
    }
}

/// Whether a hole's unit axis is this one, either way along it.
fn runs_along(h: &HoleMeasure, axis: Axis) -> bool {
    openings::runs_along(h.axis, axis)
}

/// One round hole as a failure lists it.
fn described(h: &HoleMeasure, opening: Option<&OpeningMeasure>) -> serde_json::Value {
    let mut out = serde_json::json!({ "diameter": crate::round_mm(h.diameter_mm) });
    if let Some(opening) = opening {
        with_its_bar(&mut out, opening);
    }
    placed(&mut out, h.axis, h.center);
    out["through"] = serde_json::json!(h.through);
    out["length_mm"] = serde_json::json!(crate::round_mm(h.length_mm));
    if let Some(body) = &h.body {
        out["body"] = serde_json::json!(body);
    }
    out
}
