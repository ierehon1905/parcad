//! A piece from above: its outline, and the turn on the bed that sets it square.

/// Straight sides are what a piece is set square by when they are this share
/// of the box round it; on fewer, a boss's flat would turn a round body.
const SIDES_SHARE: f64 = 0.05;
/// Two sides within this are one direction, degrees.
const ONE_DIRECTION_DEG: f64 = 0.05;
/// A direction with this share of the best one's sides is as good.
const AS_GOOD: f64 = 0.99;
/// A box this much smaller is worth turning a piece with no straight sides for.
const WORTH_TURNING: f64 = 0.995;
/// The outline's longest edges tried: the smallest box has a side along one.
const EDGES_TRIED: usize = 64;

/// The corners of the convex outline, anticlockwise.
pub(super) fn hull(points: impl Iterator<Item = [f64; 2]>) -> Vec<[f64; 2]> {
    // Hulled a batch at a time, so a fine mesh is never sorted whole.
    const BATCH: usize = 4096;
    let mut kept: Vec<[f64; 2]> = Vec::new();
    let mut full = BATCH;
    for point in points {
        kept.push(point);
        if kept.len() == full {
            kept = wrapped(kept);
            full = kept.len() + BATCH;
        }
    }
    wrapped(kept)
}

fn wrapped(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let half = |walk: &mut dyn Iterator<Item = &[f64; 2]>| {
        let mut side: Vec<[f64; 2]> = Vec::new();
        for p in walk {
            while side.len() > 1 && cross(side[side.len() - 2], side[side.len() - 1], *p) <= 0.0 {
                side.pop();
            }
            side.push(*p);
        }
        side.pop();
        side
    };
    let mut out = half(&mut points.iter());
    out.extend(half(&mut points.iter().rev()));
    out
}

fn cross(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

pub(super) fn inside(hull: &[[f64; 2]], p: [f64; 2]) -> bool {
    hull.len() > 2 && (0..hull.len()).all(|i| cross(hull[i], hull[(i + 1) % hull.len()], p) >= 0.0)
}

/// Width and depth of the box round `outline` turned by `degrees`.
fn box_at(outline: &[[f64; 2]], degrees: f64) -> [f64; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let span = |along: &dyn Fn(&[f64; 2]) -> f64| {
        let (lo, hi) = outline.iter().map(along).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        hi - lo
    };
    [span(&|p| p[0] * cos - p[1] * sin), span(&|p| p[0] * sin + p[1] * cos)]
}

fn area_at(outline: &[[f64; 2]], degrees: f64) -> f64 {
    let [width, depth] = box_at(outline, degrees);
    width * depth
}

/// The least turn that lays a side at `degrees` along one of the bed's.
fn to_an_edge(degrees: f64) -> f64 {
    let past = degrees.rem_euclid(90.0);
    if past > 45.0 { 90.0 - past } else { 0.0 - past }
}

/// How far to turn a piece on the bed so it lies square, in degrees and at
/// most 45 either way. `sides` are its flat upright faces, the direction each
/// faces from above and its area; `tall` is how high it stands.
pub(super) fn square(outline: &[[f64; 2]], tall: f64, sides: &[(f64, f64)]) -> f64 {
    let turns: Vec<(f64, f64)> = sides.iter().map(|(faces, area)| (to_an_edge(*faces), *area)).collect();
    let near = |a: f64, b: f64| {
        let apart = (a - b).abs();
        apart.min(90.0 - apart) <= ONE_DIRECTION_DEG
    };
    let mut directions: Vec<(f64, f64)> = Vec::new();
    for (turn, area) in &turns {
        match directions.iter_mut().find(|(other, _)| near(*other, *turn)) {
            Some((_, sum)) => *sum += area,
            None => directions.push((*turn, *area)),
        }
    }
    let [width, depth] = box_at(outline, 0.0);
    let most = directions.iter().map(|(_, area)| *area).fold(0.0, f64::max);
    if most > 0.0 && most >= SIDES_SHARE * 2.0 * (width + depth) * tall {
        directions.retain(|(_, area)| *area >= AS_GOOD * most);
        let smallest = directions.iter().map(|(turn, _)| area_at(outline, *turn)).fold(f64::INFINITY, f64::min);
        directions.retain(|(turn, _)| area_at(outline, *turn) * WORTH_TURNING <= smallest);
        return directions.iter().map(|(turn, _)| *turn).min_by(|a, b| a.abs().total_cmp(&b.abs()).then(b.total_cmp(a))).unwrap_or(0.0);
    }
    let mut edges: Vec<[f64; 2]> = (0..outline.len())
        .map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            [b[0] - a[0], b[1] - a[1]]
        })
        .collect();
    edges.sort_by(|a, b| b[0].hypot(b[1]).total_cmp(&a[0].hypot(a[1])));
    edges
        .iter()
        .take(EDGES_TRIED)
        .map(|[x, y]| to_an_edge(y.atan2(*x).to_degrees()))
        .map(|turn| (turn, area_at(outline, turn)))
        .filter(|(_, area)| *area < WORTH_TURNING * width * depth)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0.0, |(turn, _)| turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(points: &[[f64; 2]], degrees: f64) -> Vec<[f64; 2]> {
        let (sin, cos) = f64::to_radians(degrees).sin_cos();
        hull(points.iter().map(|p| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos]))
    }

    fn round(radius: f64) -> Vec<[f64; 2]> {
        (0..180).map(|i| f64::to_radians(f64::from(i) * 2.0).sin_cos()).map(|(s, c)| [radius * c, radius * s]).collect()
    }

    #[test]
    fn an_outline_is_its_corners_however_many_points_it_is_made_of() {
        let filled = (0..40_000).map(|i| [f64::from(i % 200), f64::from(i / 200)]);
        assert_eq!(hull(filled), [[0.0, 0.0], [199.0, 0.0], [199.0, 199.0], [0.0, 199.0]]);
        let square = hull([[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]].into_iter());
        assert!(inside(&square, [1.0, 1.0]) && !inside(&square, [2.1, 1.0]));
    }

    #[test]
    fn a_piece_is_set_square_by_its_sides_and_not_by_the_box_round_it() {
        // An arm wider at one end: its long side is a side, and the line from corner to corner over the taper is not.
        let arm = [[0.0, 0.0], [60.0, 0.0], [60.0, 6.0], [20.0, 20.0], [0.0, 20.0]];
        let sides = |by: f64| [(270.0 + by, 1200.0), (180.0 + by, 400.0), (by, 120.0)];
        for by in [12.0, -12.0, 30.0, -44.0] {
            assert!((square(&turned(&arm, by), 20.0, &sides(by)) + by).abs() < 1e-9, "turned {by}");
        }
        assert_eq!(square(&turned(&arm, 0.0), 20.0, &sides(0.0)), 0.0);
        assert!((square(&turned(&arm, 60.0), 20.0, &sides(60.0)) - 30.0).abs() < 1e-9, "never more than 45°");
    }

    #[test]
    fn a_piece_with_no_straight_sides_lies_in_its_smallest_box_and_a_round_one_as_it_is() {
        let oval: Vec<[f64; 2]> = round(10.0).into_iter().map(|[x, y]| [3.0 * x, y]).collect();
        assert!((square(&turned(&oval, 20.0), 5.0, &[]) + 20.0).abs() < 1.5);
        assert_eq!(square(&turned(&round(10.0), 7.0), 5.0, &[]), 0.0);
        // A set screw's flat on a knob.
        assert_eq!(square(&turned(&round(10.0), 7.0), 5.0, &[(33.0, 8.0)]), 0.0);
    }
}
