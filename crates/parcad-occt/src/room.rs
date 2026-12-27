//! Where on a flat of a solid something else has room: a pin across a cut, a
//! number on the bed's side. The solid is sliced at every height the thing
//! reaches, and a place is good where every slice has material round it.

use glam::{DVec2, DVec3};
use opencascade::primitives::{BooleanShape, Shape};
use opencascade::surfacing::plane_face;

/// An outline's chords stray this far from it at most, mm.
const OUTLINE_MM: f64 = 0.01;
/// Places looked at along the longer side of a slice.
const PLACES: f64 = 72.0;

/// One slice of a solid as straight pieces, in the plane's own two axes.
pub(crate) struct Slice {
    segments: Vec<[DVec2; 2]>,
}

impl Slice {
    /// `solid` at `height` along the frame's third axis.
    pub(crate) fn of(solid: &Shape, frame: [DVec3; 3], height: f64, reach: f64) -> Self {
        Self::within(OUTLINE_MM, solid, frame, height, reach)
    }

    /// The same with chords that stray `chord` from the outline at most.
    pub(crate) fn within(chord: f64, solid: &Shape, [x, y, up]: [DVec3; 3], height: f64, reach: f64) -> Self {
        let Ok(sheet) = plane_face(up * height, up, reach) else { return Self { segments: Vec::new() } };
        let mut segments = Vec::new();
        for edge in BooleanShape::common(&sheet, solid).shape.edges() {
            let points: Vec<DVec2> = edge.approximation_within(chord).map(|p| DVec2::new(p.dot(x), p.dot(y))).collect();
            segments.extend(points.windows(2).map(|ends| [ends[0], ends[1]]).filter(|[a, b]| a.distance(*b) > 1e-9));
        }
        Self { segments }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    fn holds(&self, p: DVec2) -> bool {
        let crossed = self.segments.iter().filter(|[a, b]| (a.y > p.y) != (b.y > p.y) && a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) > p.x);
        crossed.count() % 2 == 1
    }

    fn from_edge(&self, p: DVec2) -> f64 {
        self.segments.iter().map(|[a, b]| crate::perceive::point_segment_distance(p.extend(0.0), a.extend(0.0), b.extend(0.0))).fold(f64::INFINITY, f64::min)
    }

    /// How far apart two outlines are at the least.
    pub(crate) fn apart(&self, other: &Self) -> f64 {
        let mut least = f64::INFINITY;
        for (from, to) in [(self, other), (other, self)] {
            for p in from.segments.iter().flatten() {
                for [a, b] in &to.segments {
                    // The segment's box is a lower bound, and almost every segment is farther than the least so far.
                    let beside = (a.min(*b) - *p).max(*p - a.max(*b)).max_element();
                    if beside < least {
                        least = least.min(crate::perceive::point_segment_distance(p.extend(0.0), a.extend(0.0), b.extend(0.0)));
                    }
                }
            }
        }
        least
    }
}

/// Whether a segment comes into the box `half` either way of `centre`.
fn enters([a, b]: [DVec2; 2], centre: DVec2, half: DVec2) -> bool {
    let (from, along) = (a - centre, b - a);
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
    for (at, way, half) in [(from.x, along.x, half.x), (from.y, along.y, half.y)] {
        if way.abs() < 1e-12 {
            if at.abs() >= half {
                return false;
            }
            continue;
        }
        let (one, two) = ((-half - at) / way, (half - at) / way);
        enter = enter.max(one.min(two));
        leave = leave.min(one.max(two));
    }
    enter < leave
}

/// The slices a thing reaches through, and the places looked at in them.
pub(crate) struct Room {
    slices: Vec<Slice>,
    /// Each place with material in every slice, and how far it is from the nearest edge of any.
    places: Vec<(DVec2, f64)>,
    middle: DVec2,
}

impl Room {
    /// None where a slice is empty: the thing would come out of the solid there.
    pub(crate) fn of(slices: Vec<Slice>) -> Option<Self> {
        if slices.is_empty() || slices.iter().any(Slice::is_empty) {
            return None;
        }
        let corners = slices[0].segments.iter().flatten();
        let (low, high) = corners.fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(low, high), p| (low.min(*p), high.max(*p)));
        let (middle, size) = ((low + high) / 2.0, high - low);
        let step = (size.max_element() / PLACES).max(0.1);
        let count = (size / 2.0 / step).floor();
        let mut places = Vec::new();
        for i in -(count.x as i32)..=count.x as i32 {
            for j in -(count.y as i32)..=count.y as i32 {
                let p = middle + DVec2::new(f64::from(i), f64::from(j)) * step;
                if slices.iter().all(|slice| slice.holds(p)) {
                    places.push((p, slices.iter().map(|slice| slice.from_edge(p)).fold(f64::INFINITY, f64::min)));
                }
            }
        }
        Some(Self { slices, places, middle })
    }

    /// `count` places a disc of `radius` fits at, `apart` or more from each
    /// other: well inside the edge where there is room, and as far apart as
    /// that lets them be. In order along the first axis, then the second.
    pub(crate) fn for_discs(&self, count: usize, radius: f64, apart: f64) -> Option<Vec<DVec2>> {
        let widest = self.places.iter().map(|(_, clear)| *clear).fold(0.0, f64::max);
        [radius.max(widest / 2.0), radius].into_iter().find_map(|inside| {
            let open: Vec<DVec2> = self.places.iter().filter(|(_, clear)| *clear >= inside - 1e-9).map(|(p, _)| *p).collect();
            // Of pairs about as far apart, the one that lies along the first axis.
            let far = |a: DVec2, b: DVec2| a.distance(b) - 0.15 * (a.y - b.y).abs();
            let mut chosen = if count == 1 {
                let best = self.places.iter().filter(|(_, clear)| *clear >= inside - 1e-9);
                vec![best.max_by(|a, b| (a.1 - 1e-3 * a.0.distance(self.middle)).total_cmp(&(b.1 - 1e-3 * b.0.distance(self.middle))))?.0]
            } else {
                let mut farthest: Option<(f64, [DVec2; 2])> = None;
                for (i, a) in open.iter().enumerate() {
                    for b in &open[i + 1..] {
                        let away = far(*a, *b);
                        if farthest.as_ref().is_none_or(|(most, _)| away > *most + 1e-9) {
                            farthest = Some((away, [*a, *b]));
                        }
                    }
                }
                farthest?.1.to_vec()
            };
            while chosen.len() < count {
                let nearest = |p: &DVec2| chosen.iter().map(|q| far(*p, *q)).fold(f64::INFINITY, f64::min);
                let next = *open.iter().max_by(|a, b| nearest(a).total_cmp(&nearest(b)))?;
                chosen.push(next);
            }
            // The first pair took the far ends; each moved in turn to where the others leave most room evens three or more out.
            for turn in 0..if count > 2 { 6 * count } else { 0 } {
                let moved = chosen.remove(turn % count);
                let nearest = |p: &DVec2| chosen.iter().map(|q| far(*p, *q)).fold(f64::INFINITY, f64::min);
                let next = open.iter().max_by(|a, b| nearest(a).total_cmp(&nearest(b))).filter(|p| nearest(p) > nearest(&moved) + 1e-9);
                chosen.insert(turn % count, next.copied().unwrap_or(moved));
            }
            let spread = chosen.iter().enumerate().all(|(i, a)| chosen[i + 1..].iter().all(|b| a.distance(*b) >= apart));
            chosen.sort_by(|a, b| (a.x + 1e-3 * a.y).total_cmp(&(b.x + 1e-3 * b.y)));
            spread.then_some(chosen)
        })
    }

    /// Where a box `half` either way fits: as far along `toward` as it goes
    /// without leaving the middle for little, or where there is most room.
    pub(crate) fn for_box(&self, half: DVec2, toward: Option<DVec2>) -> Option<DVec2> {
        let worth = |(p, clear): &(DVec2, f64)| match toward {
            Some(way) => (*p - self.middle).dot(way) - 0.3 * (*p - self.middle).perp_dot(way).abs(),
            None => clear - 1e-3 * p.distance(self.middle),
        };
        let mut places: Vec<&(DVec2, f64)> = self.places.iter().filter(|(_, clear)| *clear >= half.min_element()).collect();
        places.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
        let fits = |p: DVec2| !self.slices.iter().any(|slice| slice.segments.iter().any(|segment| enters(*segment, p, half)));
        places.into_iter().map(|(p, _)| *p).find(|p| fits(*p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opencascade::adhoc::AdHocShape;

    const FRAME: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];

    fn slice(solid: &Shape) -> Vec<Slice> {
        vec![Slice::of(solid, FRAME, 0.0, 200.0)]
    }

    #[test]
    fn pins_stand_well_inside_and_far_apart() {
        let round = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -5.0), 30.0, 10.0).0;
        let room = Room::of(slice(&round)).unwrap();
        let two = room.for_discs(2, 6.0, 12.0).unwrap();
        assert!((two[0] + two[1]).length() < 0.1, "either side of the middle: {two:?}");
        assert!((two[1].x - 15.0).abs() < 1.0 && two[1].y.abs() < 0.5, "halfway out along the first axis: {two:?}");
        assert!(room.for_discs(1, 6.0, 0.0).unwrap()[0].length() < 0.1);
        assert!(room.for_discs(2, 14.0, 40.0).is_none(), "no room for two that far apart");
        assert!(room.for_discs(1, 31.0, 0.0).is_none());
    }

    #[test]
    fn a_ring_takes_them_in_its_wall() {
        let ring = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -5.0), 30.0, 10.0).0;
        let hole = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -6.0), 20.0, 12.0).0;
        let ring = BooleanShape::cut_all(&ring, [&hole]).shape;
        let room = Room::of(slice(&ring)).unwrap();
        let three = room.for_discs(3, 3.5, 10.0).unwrap();
        for (i, p) in three.iter().enumerate() {
            assert!((23.4..26.6).contains(&p.length()), "{p}");
            assert!(p.distance(three[(i + 1) % 3]) > 38.0, "a third of the way round each: {three:?}");
        }
        assert!(room.for_discs(1, 5.5, 0.0).is_none());
    }

    #[test]
    fn a_box_goes_toward_what_it_is_asked_to_stand_by() {
        let bar = AdHocShape::make_box_point_point(DVec3::new(-50.0, -10.0, -5.0), DVec3::new(50.0, 10.0, 5.0)).0;
        let room = Room::of(slice(&bar)).unwrap();
        let by_the_end = room.for_box(DVec2::new(6.0, 4.0), Some(DVec2::X)).unwrap();
        assert!(by_the_end.x > 42.0 && by_the_end.x <= 44.0 && by_the_end.y.abs() < 0.1, "{by_the_end}");
        assert!(room.for_box(DVec2::new(6.0, 4.0), None).unwrap().y.abs() < 0.1);
        assert!(room.for_box(DVec2::new(6.0, 11.0), None).is_none());
    }
}
