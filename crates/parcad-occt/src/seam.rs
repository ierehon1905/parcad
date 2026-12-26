//! Whether two bodies cut apart along a seam lock, measured on the finished
//! bodies: both are sliced square to the seam's walls at three heights, and
//! the outlines are pulled apart every way in that plane. What the plastic
//! would have to give for the loosest of those ways is the measure. A `slides`
//! check that `catches` asks one such way of the whole solids, in seconds
//! each; this looks over every way in tenths, and the test below holds it to
//! what that check reads.
//! docs/ARCHITECTURE.md, "A seam is the user's line".

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use opencascade::primitives::{BooleanShape, Shape};
use opencascade::surfacing::plane_face;
use parcad_core::seam::Joined;

use crate::backend::BuiltPart;
use crate::protocol::JointMeasured;

/// Where along the walls the two bodies are sliced: off the middle and the
/// quarters, where a part's own faces like to lie.
const SLICED_AT: [f64; 3] = [0.21, 0.52, 0.83];
/// An outline's chords stray this far from it at most, mm.
const OUTLINE_MM: f64 = 0.003;
/// No stretch of outline is longer, so a corner cannot pass between two points, mm.
const STEP_MM: f64 = 1.0;
/// Directions tried, degrees apart, from square across one way to the other.
const TURN_DEG: f64 = 10.0;
/// Two directions closer than this are one, degrees.
const SAME_TURN_DEG: f64 = 0.5;
/// Overlap that is the outlines' own noise, mm.
const NOISE_MM: f64 = 0.02;
/// Bodies further apart than the seam's gap by this were not left as cut, mm.
const STANDS_OFF_MM: f64 = 0.3;

/// The outline of a slice, `x` across and `y` out of the plane.
#[derive(Default)]
struct Outline {
    segments: Vec<[DVec2; 2]>,
    /// The segments over each [`STEP_MM`] of `x` from `from`, so a point asks
    /// only those beside it: a long seam is asked thousands of times.
    beside: Vec<Vec<[DVec2; 2]>>,
    from: f64,
}

impl Outline {
    fn of(shape: &Shape, [across, depth, up]: [DVec3; 3], at: f64, reach: f64) -> Self {
        let Ok(sheet) = plane_face(depth * at, depth, reach) else { return Self::default() };
        let slice = BooleanShape::common(&sheet, shape);
        let mut segments = Vec::new();
        for edge in slice.shape.edges() {
            let points: Vec<DVec2> = edge.approximation_within(OUTLINE_MM).map(|p| DVec2::new(p.dot(across), p.dot(up))).collect();
            for ends in points.windows(2) {
                let pieces = (ends[0].distance(ends[1]) / STEP_MM).ceil().max(1.0) as usize;
                let at = |k: usize| ends[0].lerp(ends[1], k as f64 / pieces as f64);
                segments.extend((0..pieces).map(|k| [at(k), at(k + 1)]).filter(|[a, b]| a.distance(*b) > 1e-9));
            }
        }
        Self { segments, ..Self::default() }
    }

    /// What of it the other can meet: `y` within the two.
    fn between(mut self, low: f64, high: f64) -> Self {
        self.segments.retain(|[a, b]| a.y.max(b.y) >= low && a.y.min(b.y) <= high);
        let ends = self.segments.iter().flatten().map(|p| p.x);
        let (from, to) = ends.fold((f64::INFINITY, f64::NEG_INFINITY), |(from, to), x| (from.min(x), to.max(x)));
        self.from = from;
        self.beside = vec![Vec::new(); if to >= from { self.column(to) as usize + 1 } else { 0 }];
        for segment in &self.segments {
            let [a, b] = segment.map(|p| self.column(p.x) as usize);
            for column in a.min(b)..=a.max(b) {
                self.beside[column].push(*segment);
            }
        }
        self
    }

    fn column(&self, x: f64) -> i64 {
        ((x - self.from) / STEP_MM).floor() as i64
    }

    fn over(&self, column: i64) -> &[[DVec2; 2]] {
        usize::try_from(column).ok().and_then(|column| self.beside.get(column)).map_or(&[], Vec::as_slice)
    }

    fn points(&self) -> impl Iterator<Item = DVec2> + '_ {
        self.segments.iter().map(|[a, _]| *a)
    }

    /// How far `p` is inside, counted along `out` where nothing of the body is
    /// left to cut away: 0 outside, and 0 where it is no deeper than `past`.
    fn depth_of(&self, p: DVec2, out: f64, past: f64) -> f64 {
        let column = self.column(p.x);
        let crossed = self
            .over(column)
            .iter()
            .filter(|[a, b]| (a.x > p.x) != (b.x > p.x))
            .filter(|[a, b]| (a.y + (p.x - a.x) / (b.x - a.x) * (b.y - a.y) - p.y) * out > 0.0)
            .count();
        if crossed % 2 == 0 {
            return 0.0;
        }
        let mut nearest = f64::INFINITY;
        for away in 0..=self.beside.len() as i64 {
            // Every column further out is at least this far off.
            if nearest <= past || (away - 1) as f64 * STEP_MM >= nearest {
                break;
            }
            let columns = if away == 0 { [column, -1] } else { [column - away, column + away] };
            nearest = columns.iter().flat_map(|c| self.over(*c)).map(|[a, b]| from_segment(p, *a, *b)).fold(nearest, f64::min);
        }
        if nearest <= past { 0.0 } else { nearest }
    }
}

fn from_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    crate::perceive::point_segment_distance(p.extend(0.0), a.extend(0.0), b.extend(0.0))
}

/// How far `p` goes along the unit `way` before it meets a segment.
fn meets(p: DVec2, way: DVec2, [a, b]: [DVec2; 2]) -> Option<f64> {
    let along = b - a;
    let square = way.perp_dot(along);
    if square.abs() < 1e-12 {
        return None;
    }
    let t = (a - p).perp_dot(along) / square;
    let s = (a - p).perp_dot(way) / square;
    (t >= 0.0 && (0.0..=1.0).contains(&s)).then_some(t)
}

/// One slice of both bodies: the one under the seam, and the one over it.
struct Slice {
    under: Outline,
    over: Outline,
}

impl Slice {
    /// How deep the two are in each other with the one over moved by `by`.
    fn overlap(&self, by: DVec2) -> f64 {
        let into_over = self.under.points().fold(0.0, |most: f64, p| most.max(self.over.depth_of(p - by, -1.0, most)));
        self.over.points().fold(into_over, |most, p| most.max(self.under.depth_of(p + by, 1.0, most)))
    }

    fn gap(&self) -> f64 {
        let to = |points: &Outline, others: &Outline| {
            points.points().flat_map(|p| others.segments.iter().map(move |[a, b]| from_segment(p, *a, *b))).fold(f64::INFINITY, f64::min)
        };
        to(&self.under, &self.over).min(to(&self.over, &self.under))
    }

    /// How far the one over goes along `way` before it meets the one under.
    fn catches(&self, way: DVec2) -> f64 {
        let leaving = self.over.points().flat_map(|p| self.under.segments.iter().filter_map(move |s| meets(p, way, *s)));
        let left = self.under.points().flat_map(|p| self.over.segments.iter().filter_map(move |s| meets(p, -way, *s)));
        leaving.chain(left).fold(f64::INFINITY, f64::min)
    }
}

/// The pair measured; `None` where they do not meet along the seam.
pub fn measure(joined: &Joined, under: &Shape, over: &Shape) -> Option<JointMeasured> {
    let (up, depth) = (DVec3::from(joined.up), DVec3::from(joined.depth));
    // A script may give `up` to three decimals.
    let across = depth.cross(up).normalize();
    let depth = up.cross(across);
    let frame = [across, depth, up];
    let bounds = |shape: &Shape| crate::stepped::in_frame(shape, across, depth, up).bounds_optimal();
    let ((under_low, under_high), (over_low, over_high)) = (bounds(under)?, bounds(over)?);
    let (from, to) = (under_low.y.max(over_low.y), under_high.y.min(over_high.y));
    if to <= from {
        return None;
    }
    let extreme = |axis: fn(DVec3) -> f64| [under_low, under_high, over_low, over_high].map(|v| axis(v).abs()).into_iter().fold(0.0, f64::max) + 10.0;
    let reach = extreme(|v| v.x).max(extreme(|v| v.z));
    let (low, high) = (over_low.z, under_high.z);
    let slices: Vec<Slice> = SLICED_AT
        .iter()
        .map(|share| {
            let at = from + share * (to - from);
            let of = |shape| Outline::of(shape, frame, at, reach).between(low - 1.0, high + 1.0);
            Slice { under: of(under), over: of(over) }
        })
        .filter(|slice| !slice.under.segments.is_empty() && !slice.over.segments.is_empty())
        .collect();
    let gap_mm = slices.iter().map(Slice::gap).fold(f64::INFINITY, f64::min);
    if joined.moved || gap_mm > joined.gap + STANDS_OFF_MM {
        return None;
    }

    // Past the length the two reach into each other there is nothing left to catch.
    let engaged = (high - low).max(0.0);
    let wide = (under_high.x - under_low.x).min(over_high.x - over_low.x);
    // The most the two are into each other on the way out; `enough` settles it early.
    let gives = |degrees: f64, enough: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let way = DVec2::new(sin, cos);
        let far = (engaged / cos.max(1e-9)).min(engaged + wide);
        let steps = (far / 0.5).ceil().clamp(1.0, 120.0) as usize;
        let mut most = 0.0_f64;
        for step in 1..=steps {
            let by = way * (far * step as f64 / steps as f64);
            most = slices.iter().map(|slice| slice.overlap(by)).fold(most, f64::max);
            if most >= enough {
                break;
            }
        }
        most
    };
    let mut loosest = (0.0, f64::INFINITY);
    let turns = (90.0 / TURN_DEG) as i32;
    // Straight out first, so a tie is told the plain way.
    let mut ways: Vec<f64> = std::iter::once(0).chain((1..=turns).flat_map(|k| [k, -k])).map(|k| f64::from(k) * TURN_DEG).collect();
    // A way out narrower than the turn runs along a side of the seam.
    for [a, b] in slices.iter().flat_map(|slice| &slice.over.segments) {
        let along = if b.y >= a.y { *b - *a } else { *a - *b };
        let degrees = along.x.atan2(along.y).to_degrees();
        if degrees.abs() < 89.0 && !ways.iter().any(|known| (known - degrees).abs() < SAME_TURN_DEG) {
            ways.push(degrees);
        }
    }
    for degrees in ways {
        let most = gives(degrees, loosest.1);
        if most < loosest.1 {
            loosest = (degrees, most);
        }
    }

    let straight = slices.iter().map(|slice| slice.catches(DVec2::Y)).fold(f64::INFINITY, f64::min);
    let (sin, cos) = loosest.0.to_radians().sin_cos();
    // Lifted off, the body over crosses what is above it of the one under.
    let blocked = |over_is_lifted: bool| {
        slices.iter().enumerate().any(|(i, a)| {
            slices.iter().enumerate().filter(|(j, _)| if over_is_lifted { *j > i } else { *j < i }).any(|(_, b)| {
                let crossed = |points: &Outline, body: &Outline, out: f64| points.points().any(|p| body.depth_of(p, out, NOISE_MM) > 0.0);
                crossed(&b.under, &a.over, -1.0) || crossed(&a.over, &b.under, 1.0)
            })
        })
    };
    Some(JointMeasured {
        bodies: joined.bodies.clone(),
        up: joined.up,
        depth: joined.depth,
        gap_mm,
        gives_mm: loosest.1,
        loosest: (across * sin + up * cos).to_array(),
        catches_mm: straight.is_finite().then_some(straight),
        slides_in: !blocked(true) || !blocked(false),
    })
}

/// Each joint of the last builds, under the seam and both bodies' build keys.
#[derive(Default)]
pub(crate) struct Kept {
    joints: HashMap<(String, String, String), KeptJoint>,
    generation: u64,
}

struct KeptJoint {
    /// The bodies it was measured on: a key alone does not say they are these.
    shapes: [Shape; 2],
    joint: Option<JointMeasured>,
    used: u64,
}

impl Kept {
    /// Every pair of bodies that keep the two sides of a seam, measured.
    pub(crate) fn measured(&mut self, part: &BuiltPart, doc: &parcad_core::graph::Doc) -> Vec<JointMeasured> {
        let body = |name: &str| part.bodies.iter().zip(&part.keys).find(|(body, _)| body.name == name).map(|(body, key)| (&body.shape, key));
        let mut out = Vec::new();
        for joined in doc.joined() {
            let [Some((under, under_key)), Some((over, over_key))] = [body(&joined.bodies[0]), body(&joined.bodies[1])] else { continue };
            let key = under_key.clone().zip(over_key.clone()).map(|(a, b)| (format!("{joined:?}"), a, b));
            let kept = key.as_ref().and_then(|key| self.joints.get_mut(key));
            if let Some(kept) = kept.filter(|kept| kept.shapes[0].is_same(under) && kept.shapes[1].is_same(over)) {
                kept.used = self.generation;
                out.extend(kept.joint.clone());
                continue;
            }
            crate::protocol::breadcrumb(&format!("pulling {} and {} apart along their seam", joined.bodies[0], joined.bodies[1]));
            let joint = measure(&joined, under, over);
            if let Some(key) = key {
                self.joints.insert(key, KeptJoint { shapes: [under.clone(), over.clone()], joint: joint.clone(), used: self.generation });
            }
            out.extend(joint);
        }
        out
    }

    /// One document older: what the last `keep` have not asked for is gone.
    pub(crate) fn turn(&mut self, keep: u64) {
        self.generation += 1;
        let generation = self.generation;
        self.joints.retain(|_, kept| generation - kept.used <= keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Motion, MotionReading, MotionSpec};

    /// A 200 mm rail cut across its middle along `seam`.
    fn rail(up: [f64; 3], seam: serde_json::Value) -> (parcad_core::graph::Doc, BuiltPart) {
        let side = |over: bool| serde_json::json!({ "op": "split_at", "child": 0, "level": 0.0, "over": over, "up": { "x": up[0], "y": up[1], "z": up[2] }, "seam": seam });
        let doc: parcad_core::graph::Doc = serde_json::from_value(serde_json::json!({
            "units": "mm", "root": 3,
            "nodes": [
                { "op": "cuboid", "size": { "x": 200.0, "y": 40.0, "z": 6.0 } },
                side(false),
                side(true),
                { "op": "bodies", "bodies": [{ "name": "left", "child": 1 }, { "name": "right", "child": 2 }] },
            ],
        }))
        .unwrap();
        let part = crate::backend::build_part(&doc).unwrap();
        (doc, part)
    }

    /// The loosest way found is asked again of the motion sweep, which reads
    /// the two whole solids. The puzzle's curves take that sweep far longer;
    /// docs/ARCHITECTURE.md has what it read.
    #[test]
    fn the_loosest_way_gives_what_a_catches_check_reads() {
        let ready: serde_json::Value = serde_json::from_str(include_str!("../../../eval/seams.json")).unwrap();
        let slant = serde_json::json!({ "line": [[0, -6], [12, -1], [12, 11], [0, 6]], "gap": 0.2 });
        std::thread::scope(|threads| {
            for (name, seam) in [("dovetail", ready["dovetail"].clone()), ("slant", slant)] {
                threads.spawn(move || {
                    let (doc, part) = rail([1.0, 0.0, 0.0], seam);
                    let joint = Kept::default().measured(&part, &doc).remove(0);
                    let spec = MotionSpec {
                        body: "right".into(),
                        frame: None,
                        motion: Motion::Slide { direction: joint.loosest, mm: [0.0, 15.0] },
                        against: vec!["left".into()],
                        reading: MotionReading::Catches { deeper_than_mm: 0.3 },
                    };
                    let read = crate::motion::measure(&part, &[spec]).unwrap().remove(0);
                    assert!(read.uncertified.is_none(), "{name}: {:?}", read.uncertified);
                    let deep = read.deepest.map_or(0.0, |deepest| deepest.depth_mm);
                    assert!((deep - joint.gives_mm).abs() < 0.05, "{name}: the outlines give {} mm, the solids {deep}", joint.gives_mm);
                    assert_eq!(joint.gives_mm > 0.3, name != "slant");
                });
            }
        });
    }

    /// A part that prints on a slant is offered a cut along `up` rounded to
    /// three decimals, which is not quite square to the way it prints.
    #[test]
    fn a_rounded_way_up_still_cuts_a_seam() {
        let ready: serde_json::Value = serde_json::from_str(include_str!("../../../eval/seams.json")).unwrap();
        let mut seam = ready["puzzle"].clone();
        seam["depth"] = serde_json::json!({ "x": 0.1, "y": 0.0, "z": 1.0 });
        let (doc, part) = rail([0.995, 0.0, -0.1], seam);
        assert!(Kept::default().measured(&part, &doc).remove(0).gives_mm > 0.3);
    }
}
