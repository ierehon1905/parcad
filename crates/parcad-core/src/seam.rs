//! A cut that follows a drawn line in place of a flat plane, so the two halves
//! print flat and lock into each other. Here is the line: how it is fitted to
//! the face it cuts, and the region it bounds. No shape of joint is known here. The kernel resolves
//! the cut face the line is placed on (`backend/ops/treatments.rs`), and
//! measures whether the finished halves lock (`parcad-occt`'s `seam.rs`).
//! docs/ARCHITECTURE.md, "A seam is the user's line".

use crate::graph::{Doc, NodeId, Op, V3};
use crate::section::{self, Section, SectionEntry};
use serde::{Deserialize, Serialize};

/// Most copies of a line one stretch of cut face is given.
const MOST_COPIES: f64 = 100.0;

/// How far past a line's ends, and behind it, the box its gap is stepped in
/// stands. Measured over eight shapes of line and six widths: at 40 mm past the
/// ends the kernel refuses a puzzle edge, and under 8 mm behind a row of arcs.
const NEAR_SIDE_MM: f64 = 0.5;
const NEAR_BACK_MM: f64 = 8.0;

/// The line `Op::SplitAt` cuts along.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seam {
    /// An open curve of section entries, `[out, across]`: out of the plane
    /// along `up`, and across the cut face from its middle.
    pub line: Vec<SectionEntry>,
    /// How the line is fitted to the cut face; placed as drawn when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sized: Option<Sized>,
    /// Left open all along the line, mm, taken off the side under the plane.
    pub gap: f64,
    /// The way both halves print, which the seam's walls run along; +z when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<V3>,
}

/// A line drawn once, for the kernel to scale and repeat over the face it
/// measures. What the line looks like is the script's: the ready-made ones
/// are `READY_SEAMS` in `app/src/dsl/seams.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sized {
    /// How wide a face the line was drawn for, mm, ending on both its sides.
    pub face: f64,
    /// One copy of the line to about this much cut face, mm.
    pub every: f64,
    /// A stretch of face narrower than this is cut straight, mm.
    pub at_least: f64,
    /// Where the line heads past the sides of the face, `[out, across]` from its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<[f64; 2]>,
}

/// A stretch of cut face as a sized line fills it.
struct Stretch {
    from: f64,
    copies: usize,
    pitch: f64,
    /// How far the line may run past each end before it meets another stretch.
    clear: [f64; 2],
}

impl Sized {
    fn over(&self, line: &[SectionEntry], faces: &[[f64; 2]]) -> Result<Vec<SectionEntry>, String> {
        let Self { face, every, at_least, .. } = *self;
        if ![face, every, at_least].iter().all(|v| v.is_finite() && *v > 0.0) {
            return Err(format!("a sized seam's face, every and at_least are lengths in mm over 0; got {face}, {every} and {at_least}"));
        }
        let wide: Vec<[f64; 2]> = faces.iter().filter(|[from, to]| to - from >= at_least).copied().collect();
        if wide.is_empty() {
            let widest = faces.iter().map(|[from, to]| to - from).fold(0.0, f64::max);
            return Err(format!(
                "seam: a ready-made line needs a cut face {at_least} mm across or more, and this one is {widest:.1} mm: cut where the part is wider, or draw the line yourself"
            ));
        }
        let mut out = Vec::new();
        for (i, &[from, to]) in wide.iter().enumerate() {
            let copies = ((to - from) / every).round().max(1.0);
            if copies > MOST_COPIES {
                return Err(format!("seam: a line every {every} mm is {copies} of them on a face {:.1} mm across; {MOST_COPIES} is the most", to - from));
            }
            // A third of the way to the next stretch, so two lines never meet between them.
            let before = i.checked_sub(1).map_or(f64::INFINITY, |k| (from - wide[k][1]) / 3.0);
            let after = wide.get(i + 1).map_or(f64::INFINITY, |next| (next[0] - to) / 3.0);
            out.extend(self.along(line, &Stretch { from, copies: copies as usize, pitch: (to - from) / copies, clear: [before, after] })?);
        }
        Ok(out)
    }

    fn along(&self, line: &[SectionEntry], stretch: &Stretch) -> Result<Vec<SectionEntry>, String> {
        let scale = stretch.pitch / self.face;
        let mut out: Vec<SectionEntry> = Vec::new();
        for copy in 0..stretch.copies {
            let middle = stretch.from + stretch.pitch * (copy as f64 + 0.5);
            let next = line.iter().map(|entry| placed(entry, scale, middle)).collect::<Result<Vec<_>, _>>()?;
            join(&mut out, next);
        }
        let Some([past_out, past_across]) = self.runs_on else { return with_ends(&out) };
        let ends = with_ends(&out)?;
        let (Some([first_out, first]), Some([last_out, last])) = (end_of(ends.first()), end_of(ends.last())) else {
            return Err(OPEN_LINE.into());
        };
        let share = |side: usize| scale * (stretch.clear[side] / (past_across * scale)).min(1.0);
        let (before, after) = (share(0), share(1));
        out.insert(0, SectionEntry::Point([first_out + past_out * before, first - past_across * before]));
        out.push(SectionEntry::Point([last_out + past_out * after, last + past_across * after]));
        Ok(out)
    }
}

/// One copy after another: a curve runs on through where they meet, and a
/// corner that turns nothing there is none.
fn join(out: &mut Vec<SectionEntry>, next: Vec<SectionEntry>) {
    let mut next = next.into_iter();
    let Some(first) = next.next() else { return };
    match (out.last_mut(), first) {
        (Some(SectionEntry::Spline { points, end, .. }), SectionEntry::Spline { points: more, end: last, .. }) => {
            points.extend(more.into_iter().skip(1));
            *end = last;
        }
        (Some(SectionEntry::Fit { points, .. }), SectionEntry::Fit { points: more, .. }) => points.extend(more.into_iter().skip(1)),
        (Some(SectionEntry::Point(shared)), SectionEntry::Point(_)) => {
            let shared = *shared;
            let rest: Vec<_> = next.by_ref().collect();
            let level = |entry: Option<&SectionEntry>| match entry {
                Some(SectionEntry::Point(p) | SectionEntry::Corner { at: p, .. }) => (p[0] - shared[0]).abs() < 1e-9,
                _ => false,
            };
            if level(out.iter().rev().nth(1)) && level(rest.first()) {
                out.pop();
            }
            out.extend(rest);
        }
        (_, first) => out.push(first),
    }
    out.extend(next);
}

fn placed(entry: &SectionEntry, scale: f64, middle: f64) -> Result<SectionEntry, String> {
    let at = |[out, across]: [f64; 2]| [out * scale, middle + across * scale];
    let all = |points: &[[f64; 2]]| points.iter().map(|p| at(*p)).collect::<Vec<_>>();
    let along = |v: &Option<[f64; 2]>| v.map(|v| v.map(|c| c * scale));
    Ok(match entry {
        SectionEntry::Point(p) => SectionEntry::Point(at(*p)),
        SectionEntry::Corner { at: p, round } => SectionEntry::Corner { at: at(*p), round: round * scale },
        SectionEntry::Through(p) => SectionEntry::Through(at(*p)),
        SectionEntry::Radius(r) => SectionEntry::Radius(r * scale),
        SectionEntry::Spline { points, start, end } => SectionEntry::Spline { points: all(points), start: along(start), end: along(end) },
        SectionEntry::Bezier(poles) => SectionEntry::Bezier(all(poles)),
        SectionEntry::BSpline { poles, degree, knots, held } => SectionEntry::BSpline {
            poles: all(poles),
            degree: *degree,
            knots: knots.clone(),
            held: held.as_ref().map(|h| section::Held { within: h.within * scale, certified: h.certified, check: all(&h.check) }),
        },
        SectionEntry::Fit { points, tolerance } => SectionEntry::Fit { points: all(points), tolerance: tolerance * scale },
        SectionEntry::Inset { .. } => return Err(OPEN_LINE.into()),
    })
}

const OPEN_LINE: &str = "a seam is an open line and starts and ends on a corner [out, across]";

/// The line as it lies on one cut face, closed round the side under it.
#[derive(Debug, Clone)]
pub struct SeamRegion {
    /// Everything under the line.
    pub under: Section,
    /// The same, stepped back by the gap; `None` with no gap.
    pub under_with_gap: Option<SteppedBack>,
}

/// The side under a line, stepped back from it by the gap, two ways: the
/// kernel's inset fails on some lines in an outline as large as the part, and
/// on others in one drawn close round the line. Both are measured, so either
/// is the answer. docs/GOTCHAS.md, "A seam's gap is stepped near its line".
#[derive(Debug, Clone)]
pub struct SteppedBack {
    /// The whole side under the line, stepped back.
    pub whole: Section,
    /// The line closed by a box close round it, stepped back.
    pub near: Section,
    /// The box's three walls as they lie once stepped back: how far back, and
    /// how far across on either side.
    pub walls: SteppedWalls,
    /// The corners that close the line round the whole part in the box's
    /// place, from the line's end round to its start.
    pub far: [[f64; 2]; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct SteppedWalls {
    pub back: f64,
    pub across: [f64; 2],
}

impl SteppedWalls {
    pub fn hold(&self, [out, across]: [f64; 2]) -> bool {
        const ON_WALL_MM: f64 = 1e-6;
        out <= self.back + ON_WALL_MM || across <= self.across[0] + ON_WALL_MM || across >= self.across[1] - ON_WALL_MM
    }
}

impl Seam {
    /// Close the line round the side under it, for a shape whose cut face
    /// covers `faces`: stretches across, mm from the middle of the whole face,
    /// in order. The shape itself reaches `beside` mm from there and `below`
    /// the plane, which past the cut face may be further than the face does.
    pub fn region(&self, faces: &[[f64; 2]], beside: f64, below: f64) -> Result<SeamRegion, String> {
        if !(self.gap.is_finite() && self.gap >= 0.0) {
            return Err(format!("a seam's gap is the room left between the halves in mm, 0 or more; got {}", self.gap));
        }
        let line = match &self.sized {
            Some(sized) => sized.over(&self.line, faces)?,
            None => with_ends(&self.line)?,
        };
        let drawn = section::resolve_curve(&line, false, "seam")?;
        let (Some(first), Some(last)) = (end_of(line.first()), end_of(line.last())) else {
            return Err(OPEN_LINE.into());
        };
        let (low, high) = drawn.bounds();
        let beyond = 10.0 + 4.0 * self.gap;
        let side = beside.max(low[1].abs()).max(high[1].abs()) + beyond;
        let back = -(below.max(-low[0]) + beyond);
        // The line runs either way across; past its ends the cut goes straight on.
        let turn = if last[1] >= first[1] { 1.0 } else { -1.0 };
        let round = |back: f64, [before, after]: [f64; 2], step: f64| {
            [[last[0] - step, after], [back, after], [back, before], [first[0] - step, before]]
        };
        let closed = |corners: [[f64; 2]; 4]| {
            line.iter().cloned().chain(corners.map(SectionEntry::Point)).collect::<Vec<_>>()
        };
        let under = section::resolve(&closed(round(back, [-turn * side, turn * side], 0.0)), "seam")?;
        let stepped = || -> Result<SteppedBack, String> {
            let near = [low[1] - NEAR_SIDE_MM - 2.0 * self.gap, high[1] + NEAR_SIDE_MM + 2.0 * self.gap];
            let behind = low[0] - NEAR_BACK_MM - 2.0 * self.gap;
            let [before, after] = if turn > 0.0 { near } else { [near[1], near[0]] };
            let inset = |of| section::resolve(&[SectionEntry::Inset { of, by: self.gap }], "seam");
            Ok(SteppedBack {
                whole: inset(closed(round(back, [-turn * side, turn * side], 0.0)))?,
                near: inset(closed(round(behind, [before, after], 0.0)))?,
                walls: SteppedWalls { back: behind + self.gap, across: [near[0] + self.gap, near[1] - self.gap] },
                far: round(back, [-turn * side, turn * side], self.gap),
            })
        };
        let under_with_gap = (self.gap > 0.0).then(stepped).transpose()?;
        Ok(SeamRegion { under, under_with_gap })
    }
}

fn end_of(entry: Option<&SectionEntry>) -> Option<[f64; 2]> {
    match entry {
        Some(SectionEntry::Point(p)) => Some(*p),
        _ => None,
    }
}

/// A lone `{ spline }` or `{ fit }` names its own ends; every other line does
/// with corners.
fn with_ends(entries: &[SectionEntry]) -> Result<Vec<SectionEntry>, String> {
    let ends = |points: &[[f64; 2]]| match points {
        [first, middle @ .., last] if !middle.is_empty() => Ok((*first, middle.to_vec(), *last)),
        _ => Err("a seam drawn as one curve needs three points or more".to_string()),
    };
    Ok(match entries {
        [SectionEntry::Spline { points, start, end }] => {
            let (first, points, last) = ends(points)?;
            vec![SectionEntry::Point(first), SectionEntry::Spline { points, start: *start, end: *end }, SectionEntry::Point(last)]
        }
        [SectionEntry::Fit { points, tolerance }] => {
            let (first, points, last) = ends(points)?;
            vec![SectionEntry::Point(first), SectionEntry::Fit { points, tolerance: *tolerance }, SectionEntry::Point(last)]
        }
        _ => entries.to_vec(),
    })
}

/// Two bodies cut apart along one seam.
#[derive(Debug, Clone, PartialEq)]
pub struct Joined {
    /// The body under the line, then the one over it.
    pub bodies: [String; 2],
    /// Unit vectors: out of the plane, and the way the walls run.
    pub up: [f64; 3],
    pub depth: [f64; 3],
    pub gap: f64,
    /// Whether a body was turned, mirrored or scaled after the cut, or moved
    /// on its own: the two no longer stand as they were cut.
    pub moved: bool,
}

/// One side of a seam a body keeps.
struct Side<'a> {
    child: NodeId,
    level: f64,
    up: Option<V3>,
    seam: &'a Seam,
    over: bool,
    /// How far the body was moved after the cut; `None` when it was turned too.
    by: Option<V3>,
}

impl Doc {
    /// Every pair of bodies that keep the two sides of one seam. Bodies cut
    /// from one side again each keep it, so a pair here may not meet.
    pub fn joined(&self) -> Vec<Joined> {
        let Some(bodies) = self.bodies() else { return Vec::new() };
        if !self.nodes.iter().any(|node| matches!(node.op, Op::SplitAt { seam: Some(_), .. })) {
            return Vec::new();
        }
        let sides: Vec<Vec<Side>> = bodies
            .iter()
            .map(|body| if body.printed() { self.seams_under(body.child) } else { Vec::new() })
            .collect();
        let mut out = Vec::new();
        for (i, under) in sides.iter().enumerate() {
            for (j, over) in sides.iter().enumerate().filter(|(j, _)| *j != i) {
                for a in under.iter().filter(|side| !side.over) {
                    let twin = over.iter().find(|b| b.over && b.child == a.child && b.level == a.level && b.up == a.up && b.seam == a.seam);
                    let Some(b) = twin else { continue };
                    let unit = |v: Option<V3>| {
                        let v = v.map_or([0.0, 0.0, 1.0], |v| [v.x, v.y, v.z]);
                        let length = v.iter().map(|c| c * c).sum::<f64>().sqrt();
                        v.map(|c| c / length)
                    };
                    let apart = |p: V3, q: V3| (p.x - q.x).abs().max((p.y - q.y).abs()).max((p.z - q.z).abs()) > 1e-6;
                    out.push(Joined {
                        bodies: [bodies[i].name.clone(), bodies[j].name.clone()],
                        up: unit(a.up),
                        depth: unit(a.seam.depth),
                        gap: a.seam.gap,
                        moved: match (a.by, b.by) {
                            (Some(p), Some(q)) => apart(p, q),
                            _ => true,
                        },
                    });
                }
            }
        }
        out
    }

    fn seams_under(&self, root: NodeId) -> Vec<Side<'_>> {
        let mut out: Vec<Side> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![(root, Some(V3::new(0.0, 0.0, 0.0)))];
        while let Some((id, by)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else { continue };
            if !seen.insert(id) {
                continue;
            }
            let mut below = by;
            match &node.op {
                Op::SplitAt { child, level, over, up, seam: Some(seam) } => {
                    out.push(Side { child: *child, level: *level, up: *up, seam, over: *over, by });
                }
                Op::Translate { by: step, .. } => below = by.map(|b| V3::new(b.x + step.x, b.y + step.y, b.z + step.z)),
                Op::Rotate { .. } | Op::Mirror { .. } | Op::Scale { .. } | Op::Place { .. } => below = None,
                _ => {}
            }
            // What a body was cut with keeps no side of a seam.
            let children = match &node.op {
                Op::Difference { base, .. } => vec![*base],
                _ => self.geometry_children_of(id).unwrap_or_default(),
            };
            stack.extend(children.into_iter().map(|child| (child, below)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line the DSL offers by name, as it writes it: `seams.test.ts` holds it to the same file.
    fn ready(name: &str) -> Seam {
        let all: serde_json::Value = serde_json::from_str(include_str!("../../../eval/seams.json")).unwrap();
        serde_json::from_value(all[name].clone()).unwrap()
    }

    fn drawn(line: Vec<SectionEntry>) -> Seam {
        Seam { line, sized: None, gap: 0.2, depth: None }
    }

    #[test]
    fn a_puzzle_edge_is_one_curve_sized_to_its_face() {
        let region = ready("puzzle").region(&[[-25.5, 25.5]], 25.5, 100.0).unwrap();
        assert!(region.under.has_curves());
        assert_eq!(region.under_with_gap.unwrap().near.inset, Some(0.2));
        let small = ready("puzzle").region(&[[-10.0, 10.0]], 10.0, 100.0).unwrap();
        assert!(small.under.bounds().1[0] < 10.0, "{:?}", small.under.bounds());
    }

    #[test]
    fn a_wide_face_gets_more_knobs_and_each_post_of_a_frame_its_own() {
        // A knob's tip is where the line stands furthest out.
        let knobs = |faces: &[[f64; 2]]| {
            let seam = ready("puzzle");
            let line = seam.sized.unwrap().over(&seam.line, faces).unwrap();
            let points: Vec<_> = line.iter().filter_map(|e| if let SectionEntry::Spline { points, .. } = e { Some(points) } else { None }).flatten().collect();
            points.windows(3).filter(|p| p[1][0] > p[0][0] && p[1][0] > p[2][0] && p[1][0] > 5.0).count()
        };
        assert_eq!(knobs(&[[-60.0, 60.0]]), 2);
        assert_eq!(knobs(&[[-60.0, -40.0], [40.0, 60.0]]), 2);
        assert_eq!(knobs(&[[-60.0, -40.0], [55.0, 60.0]]), 1, "a post too thin for a knob is cut straight");
        for name in ["puzzle", "dovetail"] {
            for faces in [vec![[-60.0, 60.0]], vec![[-60.0, -40.0], [-38.0, 60.0]]] {
                ready(name).region(&faces, 60.0, 50.0).unwrap();
            }
        }
    }

    #[test]
    fn copies_of_a_line_meet_without_a_corner_that_turns_nothing() {
        let seam = ready("dovetail");
        let line = seam.sized.unwrap().over(&seam.line, &[[-60.0, 60.0]]).unwrap();
        assert_eq!(line.iter().filter(|e| matches!(e, SectionEntry::Point(_))).count(), 2, "{line:?}");
        let zigzag = vec![SectionEntry::Point([0.0, -5.0]), SectionEntry::Point([4.0, 0.0]), SectionEntry::Point([0.0, 5.0])];
        let sized = Sized { face: 10.0, every: 10.0, at_least: 5.0, runs_on: None };
        assert_eq!(sized.over(&zigzag, &[[-10.0, 10.0]]).unwrap().len(), 5, "a corner that turns is kept");
    }

    #[test]
    fn any_line_can_be_sized_to_its_face() {
        let arc = vec![SectionEntry::Point([0.0, -5.0]), SectionEntry::Through([4.0, 0.0]), SectionEntry::Point([0.0, 5.0])];
        let region = |face: f64| {
            let sized = Some(Sized { face: 10.0, every: 20.0, at_least: 5.0, runs_on: None });
            Seam { line: arc.clone(), sized, gap: 0.2, depth: None }.region(&[[-face / 2.0, face / 2.0]], face / 2.0, 30.0).unwrap()
        };
        assert!((region(10.0).under.bounds().1[0] - 4.0).abs() < 1e-6);
        assert!((region(20.0).under.bounds().1[0] - 8.0).abs() < 1e-6);
    }

    #[test]
    fn a_drawn_line_goes_straight_on_past_its_ends_whichever_way_it_runs() {
        let peg = vec![[0.0, -5.0], [8.0, -8.0], [8.0, 8.0], [0.0, 5.0]];
        let area = |points: Vec<[f64; 2]>| {
            drawn(points.into_iter().map(SectionEntry::Point).collect()).region(&[[-20.0, 20.0]], 20.0, 30.0).unwrap().under.area.abs()
        };
        let back: Vec<_> = peg.iter().rev().copied().collect();
        assert!((area(peg) - area(back)).abs() < 1e-9);
    }

    #[test]
    fn the_cut_takes_the_whole_of_a_part_wider_than_its_cut_face() {
        let region = ready("puzzle").region(&[[-20.0, 20.0]], 90.0, 50.0).unwrap();
        let ([_, low], [_, high]) = region.under.bounds();
        assert!(low < -90.0 && high > 90.0, "{low} to {high}");
    }

    #[test]
    fn a_line_with_no_room_or_no_ends_is_refused_with_what_to_do() {
        let narrow = ready("dovetail").region(&[[-3.0, 3.0]], 3.0, 10.0).unwrap_err();
        assert!(narrow.contains("6.0 mm: cut where the part is wider"), "{narrow}");
        let short = drawn(vec![SectionEntry::Spline { points: vec![[0.0, 0.0]], start: None, end: None }]).region(&[[-9.0, 9.0]], 9.0, 10.0);
        assert!(short.unwrap_err().contains("three points"));
        let mut dense = ready("puzzle");
        dense.sized.as_mut().unwrap().every = 1e-6;
        assert!(dense.region(&[[-9.0, 9.0]], 9.0, 10.0).unwrap_err().contains("is the most"));
    }

    #[test]
    fn a_seam_drawn_from_a_function_states_its_bound() {
        let curve = SectionEntry::BSpline {
            poles: vec![[4.0, -5.0], [4.0, 5.0]],
            degree: 3,
            knots: Some(vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]),
            held: Some(section::Held { within: 0.02, certified: true, check: vec![[3.0, 0.0]] }),
        };
        let seam = drawn(vec![SectionEntry::Point([0.0, -9.0]), curve, SectionEntry::Point([0.0, 9.0])]);
        let doc: Doc = serde_json::from_value(serde_json::json!({
            "units": "mm", "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 60.0, "y": 30.0, "z": 6.0 } },
                { "op": "split_at", "child": 0, "level": 0.0, "up": { "x": 1.0, "y": 0.0, "z": 0.0 }, "seam": seam },
            ],
        }))
        .unwrap();
        assert_eq!(doc.stated_curve_bound().unwrap().mm, 0.02);
    }
}
