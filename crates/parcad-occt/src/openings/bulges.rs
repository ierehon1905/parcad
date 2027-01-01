//! What of a wall stands into an opening between the wall's edges: a pimple, a
//! crush rib's crown, a free-form wall's own swell.

use super::section::RIM_MM;
use super::SAME_POINT_MM;
use glam::{DVec2, DVec3};
use opencascade::primitives::{Edge, Face, NearestBoundary, Shape};
use std::cell::{OnceCell, RefCell};

/// A face reaches into a bar past this, mm, and how often a bar is made
/// smaller for one: a dozen rounds settle six bumps to it.
pub(super) const BULGE_MM: f64 = 1e-4;
const BULGE_ROUNDS: usize = 40;
/// A free-form face reaching no further into a bar than this, mm, may be missed.
const MISSED_MM: f64 = 0.005;
/// Each step of the search for where a face comes nearest leaves this share of it.
const GOLDEN: f64 = 0.618_033_988_749_895;
const NEAREST_AT_MM: f64 = 1e-5;

/// A face of the walls that is neither flat nor straight along the opening.
pub(super) struct Bulging {
    face: Face,
    shape: Shape,
    /// It or its rim is a free curve: the kernel takes a tenth of a second to say how near a line it comes, and
    /// microseconds for a point.
    free_form: bool,
    held: OnceCell<RefCell<NearestBoundary>>,
}

/// Where a bar's middle and a face come nearest, a point on each.
type Nearest = [DVec3; 2];

impl Bulging {
    pub fn of(face: &Face, free_form: bool) -> Self {
        Self { face: face.clone(), shape: Shape::from(face.clone()), free_form, held: OnceCell::new() }
    }

    /// How near the face comes to `middle`, as a distance it is no nearer than
    /// and the points where it is nearer than `radius`.
    fn nearest_to(&self, middle: [DVec3; 2], radius: f64) -> (f64, Option<Nearest>) {
        let least = || Shape::from(Edge::segment(middle[0], middle[1])).least_distance_to(&self.shape);
        match if self.free_form { None } else { least() } {
            Some((apart, on_middle, on_face)) => (apart, (apart < radius).then_some([on_middle, on_face])),
            None => self.nearest_by_points(middle, radius),
        }
    }

    /// The same asked point by point along the middle. A face `m` into a bar of
    /// radius `r` is nearer than `r` to every point of the middle within
    /// √(2rm - m²) of it, so points twice that apart miss nothing deeper.
    fn nearest_by_points(&self, [foot, head]: [DVec3; 2], radius: f64) -> (f64, Option<Nearest>) {
        let mut held = self.held.get_or_init(|| RefCell::new(self.shape.nearest_boundary())).borrow_mut();
        let length = foot.distance(head);
        let missed = MISSED_MM.min(radius / 2.0);
        let count = (length / (2.0 * (2.0 * radius * missed - missed * missed).sqrt())).ceil().max(1.0);
        let step = length / count;
        let along = (head - foot) / length;
        let mut from = |t: f64| held.nearest_within(foot + along * t, radius).map(|near| (near.distance, near.point));
        let apart = |near: Option<(f64, DVec3)>| near.map_or(radius, |(distance, _)| distance);
        let nearest = (0..count as usize)
            .map(|i| (i as f64 + 0.5) * step)
            .map(|t| (t, apart(from(t))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, distance)| *distance < radius);
        let Some((middle, _)) = nearest else { return (radius - missed, None) };
        let (mut low, mut high) = ((middle - step).max(0.0), (middle + step).min(length));
        while high - low > NEAREST_AT_MM {
            let reach = GOLDEN * (high - low);
            let (left, right) = (high - reach, low + reach);
            if apart(from(left)) <= apart(from(right)) {
                high = right;
            } else {
                low = left;
            }
        }
        // The least may stand at an end, which the search only nears.
        let found = [low, high, middle].into_iter().filter_map(|t| from(t).map(|(distance, on_face)| (distance, [foot + along * t, on_face])));
        found.min_by(|a, b| a.0.total_cmp(&b.0)).map_or((radius - missed, None), |(distance, nearest)| (distance, Some(nearest)))
    }
}

/// The widest bar that goes in, or one that is sure to where the search for it did not settle.
#[derive(Clone, Copy)]
pub(super) struct Bar {
    pub centre: DVec2,
    pub radius: f64,
    pub is_widest: bool,
}

impl Bar {
    fn widest((centre, radius): (DVec2, f64)) -> Self {
        Self { centre, radius, is_widest: true }
    }
}

/// The bar `found` between a wall's edges, made as small as the faces that
/// bulge between them leave it. `line` is the middle of a bar standing at a
/// point, `again` the largest bar that also keeps off the points given. Each
/// round finds what reaches furthest into the last bar, so what is left is
/// exact. A bar stops at a point `of_the_floor`, given with its normal, and is
/// made no smaller.
pub(super) fn clear_of(
    bulging: &[Bulging],
    found: (DVec2, f64),
    line: impl Fn(DVec2) -> [DVec3; 2],
    again: impl Fn(&[DVec3]) -> (DVec2, f64),
    of_the_floor: impl Fn(DVec3, DVec3) -> bool,
) -> Bar {
    let mut bar = found;
    let mut sure = (found.0, 0.0);
    let mut bulges = Vec::new();
    // No face is nearer the bar than this: moving a bar takes it no closer than it moved.
    let mut at_least = vec![0.0_f64; bulging.len()];
    for _ in 0..BULGE_ROUNDS {
        let [foot, head] = line(bar.0);
        // At the mouth alone nothing stands beside a bar but the rim.
        if foot.distance(head) <= RIM_MM {
            return Bar::widest(bar);
        }
        let mut room = bar.1;
        for (face, at_least) in bulging.iter().zip(&mut at_least).filter(|(_, at_least)| **at_least < bar.1 - BULGE_MM) {
            let (apart, nearest) = face.nearest_to([foot, head], bar.1 - BULGE_MM);
            *at_least = apart;
            let Some([on_middle, on_face]) = nearest else { continue };
            // Past the ends is a floor's dome or a mouth's flare, which a bar stops at or enters by.
            let level = (on_face - foot).dot((head - foot).normalize());
            let beside = (-SAME_POINT_MM..=foot.distance(head) + SAME_POINT_MM).contains(&level);
            if beside && !of_the_floor(on_face, face.face.normal_at(on_face)) {
                room = room.min(on_middle.distance(on_face));
                bulges.push(on_face);
            }
        }
        if room == bar.1 {
            return Bar::widest(bar);
        }
        bar.1 = room;
        if room > sure.1 {
            sure = bar;
        }
        let next = again(&bulges);
        if next.1 <= room {
            return Bar::widest(bar);
        }
        at_least.iter_mut().for_each(|apart| *apart -= next.0.distance(bar.0));
        bar = next;
    }
    // A wide hollow a bar leaves only by a narrow vent is ruled out a point at a time, and never settles.
    Bar { centre: sure.0, radius: sure.1, is_widest: false }
}
