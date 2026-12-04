//! Supports and outlines in a plane, seen from a point: whether an outline
//! encloses it, whether supports surround it, and the shortest line through
//! it from one support to another. What a ceiling's walls, seen from above,
//! say about bridging it.

use crate::section::P2;

fn cross(o: P2, a: P2, b: P2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn wedge(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn minus(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// Whether `point` is inside the closed loops `outline` draws, by how many
/// of them a ray from it crosses: odd is inside. The segments may come in
/// any order.
pub fn encloses(outline: &[[P2; 2]], point: P2) -> bool {
    outline
        .iter()
        .filter(|[a, b]| {
            (a[1] > point[1]) != (b[1] > point[1])
                && a[0] + (point[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) > point[0]
        })
        .count()
        % 2
        == 1
}

/// The hull's corners, anticlockwise, with no three in a line; fewer than
/// three when the points are all on one line or fewer.
pub fn convex_hull(points: &[P2]) -> Vec<P2> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    sorted.dedup();
    if sorted.len() < 3 {
        return sorted;
    }
    // Andrew's monotone chain: the lower chain left to right, then the upper
    // chain back, each popping any corner that does not turn left.
    let reversed: Vec<P2> = sorted.iter().rev().copied().collect();
    let mut hull: Vec<P2> = Vec::with_capacity(sorted.len() + 1);
    for pass in [&sorted[..], &reversed[..]] {
        let floor = hull.len();
        for &p in pass {
            while hull.len() >= floor + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// Whether `point` lies inside `hull` farther than `margin` from each of its
/// edges. A hull of fewer than three corners holds nothing.
pub fn contains(hull: &[P2], point: P2, margin: f64) -> bool {
    hull.len() >= 3
        && (0..hull.len()).all(|i| {
            let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
            cross(a, b, point) / (b[0] - a[0]).hypot(b[1] - a[1]) > margin
        })
}

/// How far along the ray from `from` in `direction`, a unit vector, it first
/// meets `segments`, and which one it meets.
fn nearest(from: P2, direction: P2, segments: &[[P2; 2]]) -> Option<(f64, usize)> {
    let mut found: Option<(f64, usize)> = None;
    for (index, &[a, b]) in segments.iter().enumerate() {
        let (ab, fa, fb) = (minus(b, a), minus(a, from), minus(b, from));
        let scale = dot(ab, ab).sqrt().max(1.0);
        let denom = wedge(direction, ab);
        let t = if denom.abs() <= 1e-12 * scale {
            // Along the ray's own line the segment is met at its nearer end.
            if wedge(fa, direction).abs() > 1e-9 * scale {
                continue;
            }
            [dot(fa, direction), dot(fb, direction)].into_iter().filter(|t| *t > 0.0).fold(f64::INFINITY, f64::min)
        } else {
            let s = wedge(fa, direction) / denom;
            if !(-1e-12..=1.0 + 1e-12).contains(&s) {
                continue;
            }
            wedge(fa, ab) / denom
        };
        if t > 0.0 && t.is_finite() && found.is_none_or(|(best, _)| t < best) {
            found = Some((t, index));
        }
    }
    found
}

/// How far along the ray from `from` in `direction` it meets the line
/// through `segment`, wherever on that line.
fn to_line(from: P2, direction: P2, [a, b]: [P2; 2]) -> f64 {
    let ab = minus(b, a);
    wedge(minus(a, from), ab) / wedge(direction, ab)
}

/// The least of `f` on `[lo, hi]`, where it is convex.
fn golden_least(f: impl Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> f64 {
    let ratio = 0.5 * (5f64.sqrt() - 1.0);
    let mut left = hi - ratio * (hi - lo);
    let mut right = lo + ratio * (hi - lo);
    let (mut at_left, mut at_right) = (f(left), f(right));
    while hi - lo > 1e-9 {
        if at_left <= at_right {
            hi = right;
            right = left;
            at_right = at_left;
            left = hi - ratio * (hi - lo);
            at_left = f(left);
        } else {
            lo = left;
            left = right;
            at_left = at_right;
            right = lo + ratio * (hi - lo);
            at_right = f(right);
        }
    }
    at_left.min(at_right)
}

/// The length of the shortest line through `point` that meets `segments`
/// on both sides of it, or `None` when no line through it does. The
/// segments may share ends but must not cross.
pub fn shortest_crossing(point: P2, segments: &[[P2; 2]]) -> Option<f64> {
    use std::f64::consts::PI;
    let ray = |theta: f64| {
        let (sin, cos) = theta.sin_cos();
        [cos, sin]
    };
    let back = |d: P2| [-d[0], -d[1]];
    let reach = |d: P2| nearest(point, d, segments).map_or(f64::INFINITY, |(t, _)| t);
    let mut ends: Vec<f64> = segments
        .iter()
        .flatten()
        .map(|p| (p[1] - point[1]).atan2(p[0] - point[0]).rem_euclid(PI))
        .collect();
    ends.sort_by(f64::total_cmp);
    ends.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let first = *ends.first()?;
    let mut best = f64::INFINITY;
    for (i, &from) in ends.iter().enumerate() {
        let to = ends.get(i + 1).copied().unwrap_or(first + PI);
        let at_end = ray(from);
        best = best.min(reach(at_end) + reach(back(at_end)));
        // A ray's nearest segment changes only where it passes a segment's
        // end, so between two ends each side meets one fixed line, at
        // p / cos(θ − φ): the crossing is a sum of two convex functions.
        let middle = ray(0.5 * (from + to));
        let (Some((_, ahead)), Some((_, behind))) = (nearest(point, middle, segments), nearest(point, back(middle), segments))
        else {
            continue;
        };
        let across = |theta: f64| {
            let d = ray(theta);
            to_line(point, d, segments[ahead]) + to_line(point, back(d), segments[behind])
        };
        best = best.min(golden_least(across, from, to));
    }
    best.is_finite().then_some(best)
}

/// What of an outline's inside no straight strand along `direction` carries
/// from one support to another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hanging {
    /// The area whose strand ends on an edge that is not a support.
    pub area: f64,
    /// The longest such strand: how far material is laid from its one support,
    /// or between two edges that are neither.
    pub reach: f64,
}

/// Lay `strands` parallel strands along `direction`, a unit vector, across the
/// inside of `outline` — closed loops, a hole being a loop inside another, each
/// segment a support or not — and measure the ones a hole, a slot or a free edge
/// stops short of a support. A strand between two supports is a bridge; any other
/// is laid on air at one end. The area is a midpoint sum over the strands.
pub fn hanging(outline: &[([P2; 2], bool)], direction: P2, strands: usize) -> Hanging {
    let across = |p: P2| wedge(direction, p);
    let (lo, hi) = outline
        .iter()
        .flat_map(|(segment, _)| segment.iter().map(|p| across(*p)))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| (lo.min(c), hi.max(c)));
    let mut found = Hanging { area: 0.0, reach: 0.0 };
    if strands == 0 || hi <= lo {
        return found;
    }
    let pitch = (hi - lo) / strands as f64;
    let mut met: Vec<(f64, bool)> = Vec::new();
    for k in 0..strands {
        let level = lo + (k as f64 + 0.5) * pitch;
        met.clear();
        for &([a, b], support) in outline {
            let (ca, cb) = (across(a), across(b));
            if (ca <= level) != (cb <= level) {
                let t = (level - ca) / (cb - ca);
                met.push((dot(a, direction) + t * dot(minus(b, a), direction), support));
            }
        }
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in met.chunks_exact(2) {
            let length = pair[1].0 - pair[0].0;
            if !(pair[0].1 && pair[1].1) {
                found.area += length * pitch;
                found.reach = found.reach.max(length);
            }
        }
    }
    found
}

/// How many directions [`least_hanging`] tries: 2° apart.
const DIRECTIONS: usize = 90;
/// How many strands it lays to rank the directions, and how many of the best
/// it then measures in full.
const COARSE_STRANDS: usize = 128;
const FINALISTS: usize = 3;

/// The strand direction that leaves the least of `outline` hanging, of
/// `DIRECTIONS` evenly round the half turn, and what it leaves, measured on
/// `strands` strands: laid the best of those ways, this much still ends short
/// of a support.
pub fn least_hanging(outline: &[([P2; 2], bool)], strands: usize) -> (Hanging, P2) {
    let direction = |k: usize| {
        let (sin, cos) = (k as f64 * std::f64::consts::PI / DIRECTIONS as f64).sin_cos();
        [cos, sin]
    };
    if outline.iter().all(|(_, support)| *support) {
        return (Hanging { area: 0.0, reach: 0.0 }, direction(0));
    }
    let mut ranked: Vec<(f64, usize)> = (0..DIRECTIONS).map(|k| (hanging(outline, direction(k), COARSE_STRANDS).area, k)).collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    ranked
        .iter()
        .take(FINALISTS)
        .map(|&(_, k)| (hanging(outline, direction(k), strands), direction(k)))
        .min_by(|a, b| a.0.area.total_cmp(&b.0.area))
        .unwrap_or((Hanging { area: 0.0, reach: 0.0 }, direction(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polyline(points: &[P2]) -> Vec<[P2; 2]> {
        points.windows(2).map(|w| [w[0], w[1]]).collect()
    }

    fn brute_crossing(point: P2, segments: &[[P2; 2]]) -> f64 {
        (0..200_000)
            .map(|k| {
                let theta = k as f64 * std::f64::consts::PI / 200_000.0;
                let d = [theta.cos(), theta.sin()];
                let reach = |d: P2| nearest(point, d, segments).map_or(f64::INFINITY, |(t, _)| t);
                reach(d) + reach([-d[0], -d[1]])
            })
            .fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn an_outline_encloses_its_hole_but_not_its_bay() {
        // A C: a 10 x 10 square with a 4 x 6 bay cut in from its right side.
        let c = polyline(&[[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [6.0, 2.0], [6.0, 8.0], [10.0, 8.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]]);
        assert!(encloses(&c, [3.0, 5.0]));
        assert!(!encloses(&c, [8.0, 5.0]), "in the bay");
        assert!(!encloses(&c, [11.0, 5.0]));
        // Through a corner, level with it, still counted once.
        assert!(encloses(&c, [3.0, 2.0]) && encloses(&c, [3.0, 8.0]));
    }

    #[test]
    fn a_rectangle_holds_its_centre_and_not_its_edge() {
        let mut points = vec![[-6.0, -10.0], [6.0, -10.0], [6.0, 10.0], [-6.0, 10.0]];
        // Points on its sides and inside change nothing.
        points.extend([[0.0, -10.0], [6.0, 3.0], [1.0, 1.0]]);
        let hull = convex_hull(&points);
        assert_eq!(hull.len(), 4, "{hull:?}");
        assert!(contains(&hull, [0.0, 0.0], 0.01));
        assert!(contains(&hull, [5.98, 0.0], 0.01));
        assert!(!contains(&hull, [5.995, 0.0], 0.01), "within the margin of an edge");
        assert!(!contains(&hull, [7.0, 0.0], 0.0));
        let line = convex_hull(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0], [3.0, 3.0]]);
        assert!(line.len() < 3 && !contains(&line, [1.0, 1.0], 0.0), "{line:?}");
    }

    /// Two walls meeting at a corner hold a square ceiling on two adjacent
    /// sides: its centre is on their hull's long edge, not inside it.
    #[test]
    fn two_walls_at_a_corner_do_not_surround_the_middle_between_them() {
        let hull = convex_hull(&[[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]]);
        assert_eq!(hull.len(), 3);
        assert!(!contains(&hull, [5.0, 5.0], 0.01));
        assert!(contains(&hull, [2.0, 2.0], 0.01));
    }

    /// Whichever pair of sides the walls are: across the gap between them,
    /// never along them.
    #[test]
    fn the_crossing_runs_between_the_walls_whichever_way_they_lie() {
        let long_walls = [[[-4.0, -20.0], [-4.0, 20.0]], [[4.0, -20.0], [4.0, 20.0]]];
        assert!((shortest_crossing([0.0, 0.0], &long_walls).unwrap() - 8.0).abs() < 1e-9);
        // A bar 8 wide on two towers 40 apart bridges 40, not its width.
        let end_walls = [[[-20.0, -4.0], [-20.0, 4.0]], [[20.0, -4.0], [20.0, 4.0]]];
        assert!((shortest_crossing([0.0, 0.0], &end_walls).unwrap() - 40.0).abs() < 1e-9);
        // Off-centre between walls that are not parallel, the least is found
        // between the directions the walls' ends mark, not at one of them.
        let wedge = [[[-5.0, -10.0], [-3.0, 10.0]], [[6.0, -10.0], [4.0, 10.0]]];
        let found = shortest_crossing([0.5, 1.0], &wedge).unwrap();
        let brute = brute_crossing([0.5, 1.0], &wedge);
        assert!(found <= brute + 1e-9 && brute - found < 1e-6, "{found} against {brute}");
    }

    /// A circle sampled every 5°, through its centre: its diameter less the
    /// sag of one chord either side. One arc of it meets any line through the
    /// middle on one side only, and so do three posts round it.
    #[test]
    fn a_circle_is_crossed_at_its_diameter_and_an_arc_or_three_posts_not_at_all() {
        let circle: Vec<P2> = (0..=72)
            .map(|k| {
                let a = (k as f64 * 5.0).to_radians();
                [5.0 * a.cos(), 5.0 * a.sin()]
            })
            .collect();
        let sag = 5.0 * (1.0 - (2.5f64).to_radians().cos());
        let across = shortest_crossing([0.0, 0.0], &polyline(&circle)).unwrap();
        assert!(across <= 10.0 && 10.0 - across <= 2.0 * sag + 1e-9, "{across}");
        assert!((across - brute_crossing([0.0, 0.0], &polyline(&circle))).abs() < 1e-6);
        assert_eq!(shortest_crossing([0.0, 0.0], &polyline(&circle[..=30])), None);
        let posts: Vec<[P2; 2]> = [0.0f64, 120.0, 240.0]
            .iter()
            .flat_map(|deg| {
                let (s, c) = deg.to_radians().sin_cos();
                let (at, across) = ([15.0 * c, 15.0 * s], [-2.0 * s, 2.0 * c]);
                polyline(&[[at[0] - across[0], at[1] - across[1]], [at[0] + across[0], at[1] + across[1]]])
            })
            .collect();
        assert!(contains(&convex_hull(&posts.iter().flatten().copied().collect::<Vec<_>>()), [0.0, 0.0], 0.01));
        assert_eq!(shortest_crossing([0.0, 0.0], &posts), None);
        assert_eq!(shortest_crossing([0.0, 0.0], &[]), None);
    }

    fn ring(points: &[P2], support: bool) -> Vec<([P2; 2], bool)> {
        let mut closed = points.to_vec();
        closed.push(points[0]);
        polyline(&closed).into_iter().map(|segment| (segment, support)).collect()
    }

    fn circle(radius: f64, sides: usize) -> Vec<P2> {
        (0..sides)
            .map(|k| {
                let a = k as f64 * std::f64::consts::TAU / sides as f64;
                [radius * a.cos(), radius * a.sin()]
            })
            .collect()
    }

    /// A slot's ceiling 12 across and 30 long: walls along its two long sides,
    /// open at both ends. Strands across it rest on both walls; strands along
    /// it rest on neither.
    #[test]
    fn a_strand_between_two_walls_does_not_hang_and_one_along_them_does() {
        let ceiling: Vec<([P2; 2], bool)> = [
            ([[0.0, 0.0], [30.0, 0.0]], true),
            ([[30.0, 0.0], [30.0, 12.0]], false),
            ([[30.0, 12.0], [0.0, 12.0]], true),
            ([[0.0, 12.0], [0.0, 0.0]], false),
        ]
        .to_vec();
        assert_eq!(hanging(&ceiling, [0.0, 1.0], 256), Hanging { area: 0.0, reach: 0.0 });
        let along = hanging(&ceiling, [1.0, 0.0], 256);
        assert!((along.area - 360.0).abs() < 1e-9 && (along.reach - 30.0).abs() < 1e-9, "{along:?}");
        let (least, direction) = least_hanging(&ceiling, 256);
        assert!(least.area == 0.0 && direction[0].abs() < 1e-9, "{least:?} along {direction:?}");
    }

    /// A counterbore's ceiling, Ø8 round a Ø4 hole: every strand that would
    /// cross the hole stops at it, over the strip the hole's width less the
    /// hole. The longest is the one that grazes the hole, √12 from the wall.
    #[test]
    fn a_hole_through_a_ceiling_leaves_the_strands_that_met_it_hanging() {
        let mut ceiling = ring(&circle(4.0, 720), true);
        ceiling.extend(ring(&circle(2.0, 720), false));
        let found = hanging(&ceiling, [1.0, 0.0], 2048);
        let strip = 2.0 * (2.0 * 12f64.sqrt() + 16.0 * 0.5f64.asin());
        let want = strip - std::f64::consts::PI * 4.0;
        assert!((found.area - want).abs() < 0.02, "{} against {want}", found.area);
        assert!(found.reach < 12f64.sqrt() && found.reach > 12f64.sqrt() - 0.1, "{found:?}");
    }

    /// A 16 x 18 ceiling on three walls, open along its top edge, with a slot 2
    /// wide cut from its middle out through the left wall: the strands the slot
    /// crosses end in it.
    #[test]
    fn a_slot_cut_to_the_edge_leaves_what_it_crosses_hanging() {
        let ceiling: Vec<([P2; 2], bool)> = [
            ([[0.0, 0.0], [16.0, 0.0]], true),
            ([[16.0, 0.0], [16.0, 18.0]], true),
            ([[16.0, 18.0], [0.0, 18.0]], false),
            ([[0.0, 18.0], [0.0, 10.0]], true),
            ([[0.0, 10.0], [8.0, 10.0]], false),
            ([[8.0, 10.0], [8.0, 8.0]], false),
            ([[8.0, 8.0], [0.0, 8.0]], false),
            ([[0.0, 8.0], [0.0, 0.0]], true),
        ]
        .to_vec();
        // Across, wall to wall: only the 2 mm band the slot is in hangs, 8 long.
        let across = hanging(&ceiling, [1.0, 0.0], 1800);
        assert!((across.area - 16.0).abs() < 1e-6 && (across.reach - 8.0).abs() < 1e-9, "{across:?}");
        // Towards the open edge everything hangs but the slot itself.
        let towards = hanging(&ceiling, [0.0, 1.0], 1600);
        assert!((towards.area - (16.0 * 18.0 - 16.0)).abs() < 1e-6 && (towards.reach - 18.0).abs() < 1e-9, "{towards:?}");
        // No direction does better than wall to wall.
        let (least, direction) = least_hanging(&ceiling, 1800);
        assert!((least.area - 16.0).abs() < 1e-6 && direction[1].abs() < 1e-9, "{least:?} along {direction:?}");
    }
}
