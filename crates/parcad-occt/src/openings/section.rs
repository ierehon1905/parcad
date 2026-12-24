//! An opening's section in the plane square to it: what a caliper reads across
//! it, and the largest round bar that goes in.

use glam::DVec2;
use std::f64::consts::{PI, TAU};

/// How far a sampled edge's chords may stray from it, mm: under the third
/// decimal a reply carries.
pub(super) const CHORD_MM: f64 = 2e-4;
/// A point this near an outline is on it.
pub(super) const RIM_MM: f64 = 1e-3;
/// A section this near a circle everywhere is round.
pub(super) const ROUND_MM: f64 = 2e-3;
/// A caliper's jaw turns this far to sit on a flat, 25°, as a cosine: a key's
/// corner is 12 to 14° off its middle, a teardrop's roof 45°.
const JAW_TURN: f64 = 0.906;
/// A bar's place is looked for in steps down to this, mm, and a step has to
/// widen the bar by this share of itself: a sampled curve has a crumb to give at every one.
const FINEST_STEP_MM: f64 = 1e-5;
const LEAST_CLIMB: f64 = 1e-3;
/// How many sides of an outline a bar is first stood against, and how often
/// each is made smaller for what is in it.
const SIDES_TRIED: usize = 128;
const TOUCHING_ROUNDS: usize = 32;
/// What holds a bar from two sides this near opposite, in radians, pins it between them.
const OPPOSITE: f64 = 0.05;
/// A sampled arc turns less than this from chord to chord, in radians, and a corner more.
const ARC_TURN: f64 = 0.3;
/// Two directions this near, in radians, are one.
const SAME_WAY: f64 = 1e-5;

pub(super) type Segment = [DVec2; 2];

fn cross(o: DVec2, a: DVec2, b: DVec2) -> f64 {
    (a - o).perp_dot(b - o)
}

fn angle(d: DVec2) -> f64 {
    d.y.atan2(d.x)
}

/// The convex hull of `points`, anticlockwise.
fn hull(mut points: Vec<DVec2>) -> Vec<DVec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup_by(|a, b| a.distance(*b) <= 1e-9);
    if points.len() < 3 {
        return points;
    }
    let half = |points: &mut dyn Iterator<Item = DVec2>| {
        let mut side: Vec<DVec2> = Vec::new();
        for p in points {
            while side.len() >= 2 && cross(side[side.len() - 2], side[side.len() - 1], p) <= 0.0 {
                side.pop();
            }
            side.push(p);
        }
        side.pop();
        side
    };
    let mut lower = half(&mut points.iter().copied());
    lower.extend(half(&mut points.iter().rev().copied()));
    lower
}

/// What a caliper reads across `hull`: the least width and the width square to
/// it, and the middle of the two. A round bore with a keyway is 10 across in a
/// whole fan of directions; of those the second width is the longest, taken
/// square to a flat where one is within [`JAW_TURN`] of it: 11.4 over the key,
/// not 11.57 to its corner. A jaw does not bridge a gap in the walls: a cross
/// 12 long is 12 × 12, and a rib along a Ø10 bore leaves it 10 × 10. `flats`
/// are the plane walls' directions.
pub(super) fn calipers(hull: &Hull, gaps: &[bool], flats: &[DVec2]) -> ([f64; 2], DVec2) {
    let span = |d: DVec2| hull.corners.iter().map(|p| d.dot(*p)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
    let width = |d: DVec2| span(d).1 - span(d).0;
    let both_ways = |d: DVec2| [d, d.perp()].map(|d| (d, width(d)));
    let sides: Vec<(DVec2, f64)> =
        hull.sides().filter(|[a, b]| a.distance(*b) > 2.0 * RIM_MM).map(|[a, b]| (b - a).normalize()).flat_map(both_ways).collect();
    // A flat a jaw could reach: a lug's own sides stand inside the hull.
    let outermost = |d: &DVec2| hull.sides().zip(gaps).any(|([a, b], gap)| !gap && a.distance(b) > RIM_MM && d.perp_dot((b - a).normalize()).abs() <= SAME_WAY);
    let on_flats: Vec<(DVec2, f64)> = flats.iter().copied().filter(outermost).flat_map(both_ways).collect();
    let bridged = hull.bridged(gaps);
    let seated = |jaws: &[(DVec2, f64)]| {
        let bridges = |d: DVec2| bridged.iter().any(|&(from, sweep)| ((angle(d) - from).rem_euclid(TAU) - sweep / 2.0).abs() < sweep / 2.0 - SAME_WAY);
        jaws.iter().copied().filter(|(d, _)| !bridges(*d) && !bridges(-*d)).collect::<Vec<_>>()
    };
    let (mut sides, mut on_flats) = match (seated(&sides), seated(&on_flats)) {
        // Every way across bridges a gap, as between the points of a star.
        (a, b) if a.is_empty() && b.is_empty() => (sides, on_flats),
        kept => kept,
    };
    let least = sides.iter().chain(&on_flats).map(|(_, w)| *w).fold(f64::INFINITY, f64::min);
    for jaws in [&mut sides, &mut on_flats] {
        jaws.retain(|(_, w)| *w <= least + ROUND_MM);
    }
    let directions = |jaws: &[(DVec2, f64)]| jaws.iter().map(|(d, _)| *d).collect::<Vec<_>>();
    let (sides, on_flats) = (directions(&sides), directions(&on_flats));
    let Some(longest) = sides.iter().chain(&on_flats).copied().max_by(|a, b| width(a.perp()).total_cmp(&width(b.perp()))) else {
        return ([0.0; 2], DVec2::ZERO);
    };
    let turned = |d: &DVec2| d.dot(longest).abs();
    let across = on_flats.into_iter().filter(|d| turned(d) >= JAW_TURN).max_by(|a, b| turned(a).total_cmp(&turned(b))).unwrap_or(longest);
    let middle = [across, across.perp()].into_iter().map(|d| d * (span(d).0 + span(d).1) / 2.0).sum();
    // Of a C, jaws rest on its two ends alone, the longer way: the shorter width is still the one named first.
    let [one, other] = [width(across), width(across.perp())];
    ([one.min(other), one.max(other)], middle)
}

/// The diameter and middle of the round wall a section keeps where all that is
/// off its circle stands on it: a key's rib, a row of crush ribs, the bore
/// between a spline's teeth.
pub(super) fn ribbed_round(hull: &Hull, gaps: &[bool], circles: &[(DVec2, f64)]) -> Option<(f64, DVec2)> {
    let sides: Vec<Segment> = hull.sides().collect();
    circles.iter().copied().find_map(|(c, r)| {
        if hull.corners.iter().any(|p| p.distance(c) > r + ROUND_MM) {
            return None;
        }
        let off: Vec<bool> = sides.iter().map(|side| to_segment(c, *side) < r - ROUND_MM).collect();
        let first = off.iter().position(|off| !off)?;
        // How long each stretch off the circle is, how much of it is a gap, and how far round it goes.
        let mut stretch = [0.0; 3];
        for i in (0..=sides.len()).map(|i| (first + i) % sides.len()) {
            if off[i] {
                let [a, b] = sides[i];
                stretch[0] += a.distance(b);
                stretch[1] += if gaps[i] { a.distance(b) } else { 0.0 };
                stretch[2] += (a - c).angle_between(b - c).abs();
            } else {
                let [length, open, turned] = std::mem::take(&mut stretch);
                if 2.0 * open < length || turned >= PI {
                    return None;
                }
            }
        }
        Some((2.0 * r, c))
    })
}

/// The corners of the box around `points`.
fn extents(points: &[DVec2]) -> (DVec2, DVec2) {
    points.iter().fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

/// A convex outline that says of a point where it stands without walking the
/// whole of it: a rim sampled to [`CHORD_MM`] has a thousand corners.
pub(super) struct Hull {
    /// Corners anticlockwise, the least angle about `centre` first.
    pub corners: Vec<DVec2>,
    pub centre: DVec2,
    angles: Vec<f64>,
}

impl Hull {
    /// The hull of `points`; nothing where they enclose no area.
    pub fn of(points: impl Iterator<Item = DVec2>) -> Option<Self> {
        let mut corners = hull(points.collect());
        // Two rims of one corner leave it twice, and a side between them that faces anywhere.
        corners.dedup_by(|a, b| a.distance(*b) <= CHORD_MM);
        while corners.len() > 1 && corners[0].distance(corners[corners.len() - 1]) <= CHORD_MM {
            corners.pop();
        }
        if corners.len() < 3 {
            return None;
        }
        let centre = corners.iter().sum::<DVec2>() / corners.len() as f64;
        let least = (0..corners.len()).min_by(|&a, &b| angle(corners[a] - centre).total_cmp(&angle(corners[b] - centre)))?;
        corners.rotate_left(least);
        let angles = corners.iter().map(|c| angle(*c - centre)).collect();
        Some(Self { corners, centre, angles })
    }

    fn sides(&self) -> impl Iterator<Item = Segment> + '_ {
        (0..self.corners.len()).map(|i| [self.corners[i], self.corners[(i + 1) % self.corners.len()]])
    }

    /// How far its farthest corner is from its middle.
    pub fn reach(&self) -> f64 {
        self.corners.iter().map(|c| c.distance(self.centre)).fold(0.0, f64::max)
    }

    /// Which sides none of `along`, where the walls' own edges run, lies on:
    /// chords over a gap.
    pub fn gaps(&self, along: &[Segment]) -> Vec<bool> {
        let shared = |a: DVec2, d: DVec2, length: f64, wall: &Segment| {
            let [from, to] = wall.map(|p| DVec2::new(d.dot(p - a), d.perp_dot(p - a)));
            let (from, to) = if from.x <= to.x { (from, to) } else { (to, from) };
            let (start, end) = (from.x.max(0.0), to.x.min(length));
            // Off the side where the two run together, not where the wall has turned away past its end.
            let off = |x: f64| (from.y + (to.y - from.y) * (x - from.x) / (to.x - from.x).max(f64::MIN_POSITIVE)).abs();
            if end > start && off(start).max(off(end)) <= RIM_MM { end - start } else { 0.0 }
        };
        // Two rims sampled a hair apart leave sides too short to say where they run.
        let is_gap = |[a, b]: Segment| {
            let length = a.distance(b);
            let d = (b - a) / length;
            length > 2.0 * RIM_MM && 2.0 * along.iter().map(|wall| shared(a, d, length, wall)).sum::<f64>() < length
        };
        self.sides().map(is_gap).collect()
    }

    /// The ways a jaw would face to rest on the ends of a gap, each as the
    /// angle it starts at and how far it turns. An end rounded tighter than the
    /// gap is wide is the gap's own: a rib's root is no seat. A gap the walls
    /// run smoothly on into is one they hold a jaw over: three lobes.
    fn bridged(&self, gaps: &[bool]) -> Vec<(f64, f64)> {
        let sides: Vec<Segment> = self.sides().collect();
        let n = sides.len();
        let length = |i: usize| sides[i][0].distance(sides[i][1]);
        let way = |i: usize| (sides[i][1] - sides[i][0]).normalize_or_zero();
        let turn = |i: usize, step: usize| way(i).angle_between(way((i + step) % n)).abs();
        let rounds_off = |i: usize, gap: usize, step: usize| {
            let onward = turn(i, step);
            onward < ARC_TURN && 2.0 * length(i) < length(gap) * onward
        };
        let runs_into = |gap: usize, step: usize| {
            let next = (gap + step) % n;
            !rounds_off(next, gap, step) && turn(gap, step) < (1.5 * turn(next, step)).min(ARC_TURN / 2.0) + SAME_WAY
        };
        let seat = |gap: usize, step: usize| {
            let mut i = (gap + step) % n;
            while i != gap && (gaps[i] || rounds_off(i, gap, step)) {
                i = (i + step) % n;
            }
            (i != gap).then_some(i)
        };
        let facing = |i: usize| angle(-way(i).perp());
        (0..n)
            .filter(|&i| gaps[i] && !(runs_into(i, 1) && runs_into(i, n - 1)))
            .map(|gap| match (seat(gap, n - 1), seat(gap, 1)) {
                (Some(before), Some(after)) => (facing(before), (facing(after) - facing(before)).rem_euclid(TAU)),
                _ => (0.0, 2.0 * TAU),
            })
            .collect()
    }

    /// How far `p` is past the side it faces; negative inside.
    pub fn past(&self, p: DVec2) -> f64 {
        let n = self.corners.len();
        let from = (self.angles.partition_point(|a| *a <= angle(p - self.centre)) + n - 1) % n;
        let (a, b) = (self.corners[from], self.corners[(from + 1) % n]);
        -cross(a, b, p) / a.distance(b)
    }
}

/// The point of a segment nearest `p`.
pub(super) fn on_segment(p: DVec2, [a, b]: Segment) -> DVec2 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    a + ab * t
}

pub(super) fn to_segment(p: DVec2, segment: Segment) -> f64 {
    p.distance(on_segment(p, segment))
}

/// The largest circle inside `rim` that no segment enters: its centre and radius.
pub(super) fn widest_bar(hull: &Hull, rim: &[Segment], segments: &[Segment]) -> (DVec2, f64) {
    let (lo, hi) = extents(&hull.corners);
    // Runs of neighbours with the box round each, so a point far from a run skips it whole.
    let runs: Vec<Run> = segments
        .chunks(16)
        .map(|run| {
            let (lo, hi) = extents(run.as_flattened());
            (lo, hi, run)
        })
        .collect();
    // The ways off everything within `reach` of `p`: along the middle of a turn free of it, half
    // the way round or more. None where it stands all round, and the bar is as large as it gets;
    // two where it is pinned between opposite ribs, with room to either side.
    let ways_off = |p: DVec2, reach: f64| {
        let close = runs.iter().filter(|(lo, hi, _)| p.distance(p.clamp(*lo, *hi)) <= reach).flat_map(|(.., run)| run.iter());
        let mut from: Vec<f64> = close.map(|s| p - on_segment(p, *s)).filter(|d| d.length() <= reach).map(angle).collect();
        from.sort_by(f64::total_cmp);
        let next = |i: usize| if i + 1 == from.len() { from[0] + TAU } else { from[i + 1] };
        (0..from.len()).filter(|&i| next(i) - from[i] > PI - OPPOSITE).map(|i| DVec2::from_angle((from[i] + next(i)) / 2.0 + PI)).collect::<Vec<_>>()
    };
    // The clear radius at `p`, or anything no more than `beat` once it cannot be more.
    let room = |p: DVec2, beat: f64| {
        if hull.past(p) > 0.0 {
            return -1.0;
        }
        let mut clear = f64::INFINITY;
        for (lo, hi, run) in &runs {
            if p.distance(p.clamp(*lo, *hi)) < clear {
                clear = run.iter().map(|s| to_segment(p, *s)).fold(clear, f64::min);
                if clear <= beat {
                    return clear;
                }
            }
        }
        // Between the arms of an L there is as much room, all of it material.
        if within(rim, p) { clear } else { -1.0 }
    };
    const GRID: usize = 24;
    let cell = (hi - lo) / GRID as f64;
    let mut starts = vec![(hull.centre, room(hull.centre, -1.0))];
    let mut most = starts[0].1;
    for i in 1..GRID {
        for j in 1..GRID {
            let p = lo + cell * DVec2::new(i as f64, j as f64);
            let r = room(p, most - cell.length());
            most = most.max(r);
            starts.push((p, r));
        }
    }
    // Legs thinner than a cell can lie between the grid's points: then a start against the rim.
    if most < cell.length() {
        for p in against_the_rim(rim, &runs, hull.reach()) {
            let r = room(p, -1.0);
            most = most.max(r);
            starts.push((p, r));
        }
    }
    starts.sort_by(|a, b| b.1.total_cmp(&a.1));
    // A place a cell away from the roomiest start may still end up roomier.
    let mut best = starts[0];
    let mut tried: Vec<DVec2> = Vec::new();
    for (p, r) in starts.into_iter().take_while(|(_, r)| *r > 0.0 && *r > most - cell.length()) {
        if tried.len() == 4 {
            break;
        }
        if tried.iter().any(|q| q.distance(p) < 3.0 * cell.max_element()) {
            continue;
        }
        tried.push(p);
        let mut here = (p, r);
        let mut step = cell.max_element();
        while step > FINEST_STEP_MM {
            let mut next = ways_off(here.0, here.1 + 2.0 * step).into_iter().map(|way| here.0 + way * step).map(|p| (p, room(p, here.1)));
            match next.find(|(_, r)| *r > here.1 + step * LEAST_CLIMB) {
                Some(next) => here = next,
                None => step *= 0.5,
            }
        }
        if here.1 > best.1 {
            best = here;
        }
    }
    (best.0, best.1.max(0.0))
}

/// Neighbouring segments and the box round them.
type Run<'a> = (DVec2, DVec2, &'a [Segment]);

/// The middles of circles that touch `rim` from inside and are as large as
/// `runs` leave them, from the middle and ends of each side longer than a
/// curve's chords and of every few chords: a leg's middle, and the corner two
/// legs meet in.
fn against_the_rim(rim: &[Segment], runs: &[Run], most: f64) -> Vec<DVec2> {
    let nearest = |p: DVec2| {
        let mut best = (f64::INFINITY, p);
        for (lo, hi, run) in runs {
            if p.distance(p.clamp(*lo, *hi)) < best.0 {
                best = run.iter().map(|s| on_segment(p, *s)).map(|q| (p.distance(q), q)).fold(best, |a, b| if b.0 < a.0 { b } else { a });
            }
        }
        best
    };
    // A circle on `at` made to pass by the nearest thing in it, until nothing is.
    let touching = |at: DVec2, inward: DVec2| {
        let mut r = most;
        for _ in 0..TOUCHING_ROUNDS {
            let (apart, q) = nearest(at + inward * r);
            let ahead = inward.dot(q - at);
            if apart >= r - FINEST_STEP_MM || ahead <= 0.0 {
                break;
            }
            r = (q - at).length_squared() / (2.0 * ahead);
        }
        r
    };
    let every = rim.len().div_ceil(SIDES_TRIED);
    let around: f64 = rim.iter().map(|[a, b]| a.distance(*b)).sum();
    let is_a_side = |length: f64| length > 2.0 * around / rim.len() as f64;
    let tried = |(i, [a, b]): &(usize, &Segment)| a.distance(*b) > 4.0 * RIM_MM && (i % every == 0 || is_a_side(a.distance(*b)));
    rim.iter()
        .enumerate()
        .filter(tried)
        .map(|(_, side)| side)
        .flat_map(|&[a, b]| {
            let (length, along) = (a.distance(b), (b - a).normalize());
            let middle = (a + b) / 2.0;
            let inward = if within(rim, middle + along.perp() * RIM_MM) { along.perp() } else { -along.perp() };
            let r = touching(middle, inward);
            // Where two legs meet, the most room is a little over half a leg from the end of its side.
            let near_ends = [r, 1.2 * r].into_iter().filter(move |d| *d < length / 2.0).flat_map(move |d| [a + along * d, b - along * d]);
            std::iter::once(middle).chain(near_ends).map(|at| at + inward * touching(at, inward)).collect::<Vec<_>>()
        })
        .collect()
}

/// The circle `points` lie on, where they do.
pub(super) fn circle_through(points: &[DVec2]) -> Option<(DVec2, f64)> {
    let [a, b, c] = [0, points.len() / 3, 2 * points.len() / 3].map(|i| points.get(i).copied()).into_iter().collect::<Option<Vec<_>>>()?.try_into().ok()?;
    let (b, c): (DVec2, DVec2) = (b - a, c - a);
    let twice = 2.0 * b.perp_dot(c);
    let centre = a + (b * c.length_squared() - c * b.length_squared()).perp() / twice;
    let r = centre.distance(a);
    (r.is_finite() && points.iter().all(|p| (p.distance(centre) - r).abs() <= RIM_MM)).then_some((centre, r))
}

/// Whether `p` is inside the outline `rim` draws, its segments in any order.
pub(super) fn within(rim: &[Segment], p: DVec2) -> bool {
    // The ray leaves at one radian: along an axis it meets a corner of a symmetric outline.
    let ray = DVec2::from_angle(1.0);
    let seen = |q: DVec2| DVec2::new(ray.dot(q - p), ray.perp_dot(q - p));
    let crossed = |[a, b]: &Segment| {
        let (a, b) = (seen(*a), seen(*b));
        (a.y > 0.0) != (b.y > 0.0) && a.x - (b.x - a.x) * a.y / (b.y - a.y) > 0.0
    };
    rim.iter().filter(|side| crossed(side)).count() % 2 == 1
}

/// The diameter of a section that is a circle all the way round, and its middle.
pub(super) fn round_section(hull: &Hull) -> Option<(f64, DVec2)> {
    let (lo, hi) = extents(&hull.corners);
    let centre = (lo + hi) / 2.0;
    let most = hull.corners.iter().map(|p| p.distance(centre)).fold(0.0, f64::max);
    let least = hull.sides().map(|side| to_segment(centre, side)).fold(f64::INFINITY, f64::min);
    (most - least <= ROUND_MM).then_some((2.0 * most, centre))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points on a circle of `r` from `from` to `to` degrees.
    fn arc(r: f64, from: f64, to: f64) -> impl Iterator<Item = DVec2> {
        (0..=720).map(move |i| DVec2::from_angle((from + (to - from) * i as f64 / 720.0).to_radians()) * r)
    }

    fn joined(points: &[DVec2]) -> Vec<Segment> {
        (0..points.len()).map(|i| [points[i], points[(i + 1) % points.len()]]).collect()
    }

    /// What a section drawn point to point reads.
    fn reads(points: impl Iterator<Item = DVec2>, flats: &[DVec2]) -> [f64; 2] {
        let points: Vec<DVec2> = points.collect();
        let hull = Hull::of(points.iter().copied()).unwrap();
        calipers(&hull, &hull.gaps(&joined(&points)), flats).0
    }

    /// The diameter a section keeps of a Ø10 wall.
    fn still_round(points: impl Iterator<Item = DVec2>) -> Option<f64> {
        let points: Vec<DVec2> = points.collect();
        let hull = Hull::of(points.iter().copied()).unwrap();
        ribbed_round(&hull, &hull.gaps(&joined(&points)), &[(DVec2::ZERO, 5.0)]).map(|(d, _)| d)
    }

    fn drawn(points: &[(f64, f64)]) -> Vec<DVec2> {
        points.iter().map(|&(x, y)| DVec2::new(x, y)).collect()
    }

    /// Arms of 12 by 4, one across the other.
    fn cross_of_two_slots() -> Vec<DVec2> {
        drawn(&[(6.0, -2.0), (6.0, 2.0), (2.0, 2.0), (2.0, 6.0), (-2.0, 6.0), (-2.0, 2.0), (-6.0, 2.0), (-6.0, -2.0), (-2.0, -2.0), (-2.0, -6.0), (2.0, -6.0), (2.0, -2.0)])
    }

    /// 12 by 13, arms 5 wide.
    fn an_l() -> Vec<DVec2> {
        drawn(&[(0.0, 0.0), (12.0, 0.0), (12.0, 5.0), (5.0, 5.0), (5.0, 13.0), (0.0, 13.0)])
    }

    fn near(got: [f64; 2], want: [f64; 2]) {
        assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 3e-3), "{got:?} is not {want:?}");
    }

    #[test]
    fn a_caliper_reads_the_section_a_request_names() {
        let half = (9.0_f64 - 6.25).sqrt();
        let flat_at = 2.5_f64.atan2(half).to_degrees();
        near(reads(arc(3.0, 180.0 - flat_at, 360.0 + flat_at), &[DVec2::X]), [5.5, 6.0]);
        near(reads((0..6).map(|i| DVec2::from_angle(f64::from(i) * std::f64::consts::FRAC_PI_3) * 10.0 / 3f64.sqrt()), &[]), [10.0, 20.0 / 3f64.sqrt()]);
        let key = [DVec2::new(1.5, 6.4), DVec2::new(-1.5, 6.4)];
        near(reads(arc(5.0, 0.0, 360.0).chain(key), &[DVec2::X, DVec2::Y]), [10.0, 11.4]);
    }

    /// Between the ends of a cross its hull has a side a jaw could sit on, and nothing there to sit on it.
    #[test]
    fn a_jaw_does_not_bridge_a_gap() {
        near(reads(cross_of_two_slots().into_iter(), &[DVec2::X, DVec2::Y]), [12.0, 12.0]);
        near(reads(an_l().into_iter(), &[DVec2::X, DVec2::Y]), [12.0, 13.0]);
        let a_c = drawn(&[(0.0, 0.0), (8.0, 0.0), (8.0, 3.0), (3.0, 3.0), (3.0, 9.0), (8.0, 9.0), (8.0, 12.0), (0.0, 12.0)]);
        near(reads(a_c.into_iter(), &[DVec2::X, DVec2::Y]), [8.0, 12.0]);
        // A star has nothing but gaps: its points are what a jaw touches.
        let star = (0..10).map(|i| DVec2::from_angle(f64::from(i) * PI / 5.0) * if i % 2 == 0 { 8.0 } else { 4.0 });
        near(reads(star, &[]), [8.0 * (1.0 + (PI / 5.0).cos()), 16.0 * (PI / 10.0).cos()]);
    }

    /// Three crush ribs, or the four teeth of a spline, stand on a wall that is still Ø10.
    #[test]
    fn a_rib_along_a_bore_leaves_it_its_diameter() {
        let ribbed = |ribs: u32, half: f64, height: f64| {
            (0..ribs)
                .flat_map(move |i| {
                    let (from, to) = (f64::from(i) * 360.0 / f64::from(ribs) + half, f64::from(i + 1) * 360.0 / f64::from(ribs) - half);
                    arc(5.0, from, to).chain(arc(5.0 - height, to, to + 2.0 * half))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(still_round(ribbed(3, 3.0, 0.1).into_iter()), Some(10.0));
        assert_eq!(still_round(ribbed(4, 15.0, 1.5).into_iter()), Some(10.0));
        // A flat cut across it is no rib: a D is 9 across.
        let flat_at = 0.8_f64.asin().to_degrees();
        let d_bore = || arc(5.0, 180.0 - flat_at, 360.0 + flat_at);
        assert_eq!(still_round(d_bore()), None);
        near(reads(d_bore(), &[DVec2::X]), [9.0, 10.0]);
        // Nor is a key's slot, which goes out past it.
        let key = [DVec2::new(1.5, 6.4), DVec2::new(-1.5, 6.4)];
        assert_eq!(still_round(arc(5.0, 107.5, 432.5).chain(key)), None);
    }

    #[test]
    fn the_widest_bar_stands_in_the_opening_and_clears_all_of_it() {
        let widest = |points: &[DVec2], pimples: &[DVec2]| {
            let rim = joined(points);
            let met: Vec<Segment> = rim.iter().copied().chain(pimples.iter().map(|&p| [p; 2])).collect();
            widest_bar(&Hull::of(points.iter().copied()).unwrap(), &rim, &met)
        };
        let (c, r) = widest(&an_l(), &[]);
        // Into the inner corner, square to both outer walls.
        assert!((r - 5.0 * 2f64.sqrt() / (1.0 + 2f64.sqrt())).abs() < CHORD_MM && (c.x - c.y).abs() < CHORD_MM, "{c:?} {r}");
        assert!((widest(&cross_of_two_slots(), &[]).1 - 8f64.sqrt()).abs() < CHORD_MM);
        // Legs a sixtieth of the box, none of them on a grid's point; and one a bar cannot turn into.
        let thin = |w: f64| drawn(&[(0.0, 0.0), (40.0, 0.0), (40.0, w), (w, w), (w, 40.0), (0.0, 40.0)]);
        for w in [1.5, 0.7, 0.2] {
            let r = widest(&thin(w), &[]).1;
            assert!((r - w * 2f64.sqrt() / (1.0 + 2f64.sqrt())).abs() < CHORD_MM, "{w}: {r}");
        }
        // With its legs' ends rounded, the two sides that lead to the corner are a few of hundreds.
        let end = |c: DVec2, from: f64, chords: u32| {
            (0..=chords).map(move |i| c + DVec2::from_angle((from + 180.0 * f64::from(i) / f64::from(chords)).to_radians()) * 0.35)
        };
        let legs = end(DVec2::new(40.0, 0.35), -90.0, 200).chain([DVec2::splat(0.7)]).chain(end(DVec2::new(0.35, 40.0), 0.0, 201));
        let mut round_ended: Vec<DVec2> = std::iter::once(DVec2::ZERO).chain(legs).collect();
        for _ in 0..4 {
            round_ended.rotate_left(1);
            let r = widest(&round_ended, &[]).1;
            assert!((r - 0.7 * 2f64.sqrt() / (1.0 + 2f64.sqrt())).abs() < CHORD_MM, "{r}");
        }
        // Held by two sides and a pimple: near there the way up is narrower than any fixed set of ways.
        let square = drawn(&[(-4.0, -4.0), (4.0, -4.0), (4.0, 4.0), (-4.0, 4.0)]);
        let (c, r) = widest(&square, &[DVec2::new(-3.0, 0.7)]);
        assert!((c.x - (4.0 - r)).abs() < CHORD_MM && (c.y + (4.0 - r)).abs() < CHORD_MM && (r - 3.588).abs() < 1e-3, "{c:?} {r}");
    }

    #[test]
    fn a_point_level_with_a_corner_is_inside_or_out_by_the_outline() {
        // The two sides that meet at the right-hand corner end a rounding apart, as two curves do.
        let gap = 1e-12;
        let kite = [
            [DVec2::new(4.0, gap), DVec2::new(0.0, 3.0)],
            [DVec2::new(0.0, 3.0), DVec2::new(-3.0, 0.0)],
            [DVec2::new(-3.0, 0.0), DVec2::new(0.0, -3.0)],
            [DVec2::new(0.0, -3.0), DVec2::new(4.0, -gap)],
        ];
        assert!(within(&kite, DVec2::new(-1.0, 0.0)));
        assert!(!within(&kite, DVec2::new(-3.5, 0.0)));
        assert!(!within(&kite, DVec2::new(4.5, 0.0)));
    }

    #[test]
    fn a_circle_is_known_by_the_points_on_it() {
        let shifted: Vec<DVec2> = arc(4.0, 20.0, 80.0).map(|p| p + DVec2::new(1.0, -2.0)).collect();
        let (c, r) = circle_through(&shifted).unwrap();
        assert!(c.distance(DVec2::new(1.0, -2.0)) < 1e-6 && (r - 4.0).abs() < 1e-6, "{c:?} {r}");
        assert!(circle_through(&an_l()).is_none() && circle_through(&[DVec2::X]).is_none());
        assert!(circle_through(&drawn(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)])).is_none());
    }

    /// A roof at 45° is a flat the jaws could sit on, and 6.6 across both ways.
    #[test]
    fn a_teardrop_is_read_to_its_point() {
        let roof = [DVec2::from_angle(std::f64::consts::FRAC_PI_4), DVec2::from_angle(3.0 * std::f64::consts::FRAC_PI_4)];
        near(reads(arc(3.3, 0.0, 360.0).chain([DVec2::new(0.0, 3.3 * 2f64.sqrt())]), &roof), [6.6, 3.3 + 3.3 * 2f64.sqrt()]);
        let cut = [DVec2::new(-0.6, 4.0), DVec2::new(0.6, 4.0)];
        near(reads(arc(3.3, 0.0, 360.0).chain(cut), &[roof[0], roof[1], DVec2::X]), [6.6, 7.3]);
    }

    #[test]
    fn a_hull_knows_which_side_a_point_is_past() {
        let square = Hull::of([(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0), (2.0, 2.0)].into_iter().map(|(x, y)| DVec2::new(x, y))).unwrap();
        assert_eq!(square.corners.len(), 4);
        for (p, past) in [((2.0, 2.0), -2.0), ((5.0, 2.0), 1.0), ((-1.0, 2.0), 1.0), ((2.0, 4.5), 0.5), ((3.5, 2.0), -0.5), ((2.0, -0.25), 0.25)] {
            assert!((square.past(DVec2::new(p.0, p.1)) - past).abs() < 1e-12, "{p:?}");
        }
        assert!(round_section(&square).is_none());
        let (d, middle) = round_section(&Hull::of(arc(3.0, 0.0, 360.0).map(|p| p + DVec2::X)).unwrap()).unwrap();
        assert!((d - 6.0).abs() < 1e-9 && middle.distance(DVec2::X) < 1e-9);
    }
}
