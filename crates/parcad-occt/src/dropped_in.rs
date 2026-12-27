//! Whether a piece let into another body's pocket goes in and out along the
//! way it was given, and how much room is round it, measured on both bodies.

use glam::DVec3;
use opencascade::primitives::{BooleanShape, Shape};
use parcad_core::pins::DroppedIn;

use crate::backend::BuiltPart;
use crate::protocol::DroppedInMeasured;
use crate::room::Slice;

/// Where up the piece the room round it is measured.
const SLICED_AT: [f64; 3] = [0.21, 0.52, 0.83];
/// A slice this far in from an end lies in the end's own outline, mm.
const JUST_INSIDE_MM: f64 = 0.01;
/// How far a chord strays from the wall it stands for: a gap is read to hundredths.
const CHORD_MM: f64 = 0.001;
/// Farther from what was met than this, a way out had no part in it, mm.
const BESIDE_MM: f64 = 0.01;
/// Overlap that is the boolean's own noise, mm³.
const NOISE_MM3: f64 = 1e-3;

/// A height this near a flat is on it: rounding decides which side its outline is of.
const ON_A_FLAT_MM: f64 = 1e-6;

/// The heights whose outlines are read: from the foot up, less each one with
/// the outline of the one under it. `flats` are where a straight-walled body's
/// section changes; None is a body whose section can change anywhere.
fn outlines_apart(mut heights: Vec<f64>, flats: Option<&[f64]>) -> Vec<f64> {
    heights.sort_by(f64::total_cmp);
    let Some(flats) = flats else { return heights };
    let mut under = None;
    heights.retain(|height| {
        let Some(under) = under.replace(*height) else { return true };
        flats.iter().any(|flat| (under - ON_A_FLAT_MM..=*height + ON_A_FLAT_MM).contains(flat))
    });
    heights
}

/// A body pieces are dropped into, sliced once at each height they ask for.
struct Host<'a> {
    shape: &'a Shape,
    frame: [DVec3; 3],
    bounds: (DVec3, DVec3),
    flats: Option<Vec<f64>>,
    slices: Vec<(f64, f64, Slice)>,
}

fn frame_along(up: DVec3) -> [DVec3; 3] {
    let (x, y) = up.any_orthonormal_pair();
    if x.cross(y).dot(up) > 0.0 { [x, y, up] } else { [y, x, up] }
}

fn extent(shape: &Shape, [x, y, up]: [DVec3; 3]) -> Option<(DVec3, DVec3)> {
    crate::stepped::in_frame(shape, x, y, up).bounds_optimal()
}

impl<'a> Host<'a> {
    fn of(shape: &'a Shape, up: DVec3) -> Option<Self> {
        let frame = frame_along(up);
        Some(Self { shape, frame, bounds: extent(shape, frame)?, flats: shape.flats_across(up), slices: Vec::new() })
    }

    fn slice(&mut self, height: f64, reach: f64) -> &Slice {
        let at = self.slices.iter().position(|(h, r, _)| *h == height && *r == reach).unwrap_or_else(|| {
            self.slices.push((height, reach, Slice::within(CHORD_MM, self.shape, self.frame, height, reach)));
            self.slices.len() - 1
        });
        &self.slices[at].2
    }
}

/// How much of `host` one solid is in, mm³.
fn shared(swept: &Shape, host: &Shape) -> f64 {
    let met = BooleanShape::common(swept, host).shape;
    if met.faces().count() == 0 { 0.0 } else { met.signed_volume().abs() }
}

/// The most of `host` any of `ways` is in, mm³: asked of all of them in one boolean, and again of each near what it
/// found. A panel of 76 slats took 6 s one way out at a time, each boolean reading every wall of the host. Every way is
/// asked alone where the one boolean reports a fault, or found another volume than they share one by one.
fn most_shared(ways: &[Shape], host: &Shape) -> f64 {
    let most = |of: &[f64]| of.iter().copied().fold(0.0, f64::max);
    let alone = || most(&ways.iter().map(|way| shared(way, host)).collect::<Vec<_>>());
    if ways.len() < 2 {
        return alone();
    }
    let met = BooleanShape::common_all(host, ways);
    if !met.alerts().is_empty() {
        return alone();
    }
    let boxes: Vec<_> = met.shape.faces().map(|face| Shape::from(face).bounds_enclosing()).collect();
    if boxes.is_empty() {
        return 0.0;
    }
    let near = |way: &&Shape| {
        let of_way = way.bounds_enclosing();
        boxes.iter().any(|of_met| of_way.zip(*of_met).is_none_or(|(way, met)| crate::backend::box_gap(way, met) < BESIDE_MM))
    };
    let found: Vec<f64> = ways.iter().filter(near).map(|way| shared(way, host)).collect();
    let together = met.shape.signed_volume().abs();
    if (found.iter().sum::<f64>() - together).abs() > NOISE_MM3.max(1e-6 * together) { alone() } else { most(&found) }
}

fn measure(dropped: &DroppedIn, host: &mut Host, piece: &Shape) -> Option<DroppedInMeasured> {
    let up = host.frame[2];
    let (low, high) = extent(piece, host.frame)?;
    let (host_low, host_high) = host.bounds;
    let reach = [low, high, host_low, host_high].into_iter().map(|p| p.abs().max_element()).fold(0.0, f64::max) * 2.0 + 10.0;
    let flats = piece.flats_across(up);
    let both: Option<Vec<f64>> = flats.as_ref().zip(host.flats.as_ref()).map(|(a, b)| a.iter().chain(b).copied().collect());
    let sliced_at: Vec<f64> = SLICED_AT.iter().map(|share| low.z + share * (high.z - low.z)).collect();
    let room_mm = outlines_apart(sliced_at.clone(), both.as_deref())
        .into_iter()
        .map(|height| Slice::within(CHORD_MM, piece, host.frame, height, reach).apart(host.slice(height, reach)))
        .fold(f64::INFINITY, f64::min);
    // What is in its way where it is, and over each of its outlines all the way out.
    let ends = [low.z + JUST_INSIDE_MM, high.z - JUST_INSIDE_MM];
    let heights: Vec<f64> = sliced_at.into_iter().chain(ends).collect();
    let mut blocked_mm3 = shared(piece, host.shape);
    for height in outlines_apart(heights, flats.as_deref()).into_iter().filter(|height| host_high.z - height > JUST_INSIDE_MM) {
        let sheet = opencascade::surfacing::plane_face(up * height, up, reach).ok()?;
        let outlines = BooleanShape::common(&sheet, piece).shape;
        let way_out = |outline: opencascade::primitives::Face| crate::stepped::outward(Shape::from(outline.extrude(up * (host_high.z - height))));
        let ways: Vec<Shape> = outlines.faces().map(way_out).collect();
        blocked_mm3 = blocked_mm3.max(most_shared(&ways, host.shape));
    }
    Some(DroppedInMeasured {
        host: dropped.host.clone(),
        piece: dropped.piece.clone(),
        up: dropped.up,
        room_mm: room_mm.is_finite().then_some(room_mm),
        blocked_mm3: if blocked_mm3 <= NOISE_MM3 { 0.0 } else { blocked_mm3 },
    })
}

/// The pieces of the last builds, under both bodies' build keys.
#[derive(Default)]
pub(crate) struct Kept {
    pieces: Vec<(DroppedIn, [Shape; 2], Option<DroppedInMeasured>, u64)>,
    generation: u64,
}

impl Kept {
    pub(crate) fn measured(&mut self, part: &BuiltPart, doc: &parcad_core::graph::Doc) -> Vec<DroppedInMeasured> {
        let body = |name: &str| part.bodies.iter().find(|body| body.name == name).map(|body| &body.shape);
        let generation = self.generation;
        let mut out = Vec::new();
        let mut hosts: Vec<(DVec3, Host)> = Vec::new();
        for dropped in doc.dropped_in() {
            let (Some(host), Some(piece)) = (body(&dropped.host), body(&dropped.piece)) else { continue };
            let known = self.pieces.iter_mut().find(|(of, shapes, ..)| *of == dropped && shapes[0].is_same(host) && shapes[1].is_same(piece));
            if let Some((.., measured, used)) = known {
                *used = generation;
                out.extend(measured.clone());
                continue;
            }
            crate::protocol::breadcrumb(&format!("lifting {} out of {}", dropped.piece, dropped.host));
            let up = DVec3::from(dropped.up);
            let at = match hosts.iter().position(|(way, of)| *way == up && of.shape.is_same(host)) {
                Some(at) => Some(at),
                None => Host::of(host, up).map(|of| {
                    hosts.push((up, of));
                    hosts.len() - 1
                }),
            };
            let measured = at.and_then(|at| measure(&dropped, &mut hosts[at].1, piece));
            out.extend(measured.clone());
            self.pieces.push((dropped, [host.clone(), piece.clone()], measured, generation));
        }
        out
    }

    /// One document older: what the last `keep` have not asked for is gone.
    pub(crate) fn turn(&mut self, keep: u64) {
        self.generation += 1;
        let generation = self.generation;
        self.pieces.retain(|(.., used)| generation - used <= keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opencascade::adhoc::AdHocShape;

    fn block(from: [f64; 3], to: [f64; 3]) -> Shape {
        AdHocShape::make_box_point_point(DVec3::from(from), DVec3::from(to)).0
    }

    #[test]
    fn a_thin_lid_far_over_a_pocket_is_in_the_way() {
        let shaft = block([-5.2, -5.2, 5.0], [5.2, 5.2, 70.0]);
        let open = BooleanShape::cut_all(&block([-20.0, -20.0, 0.0], [20.0, 20.0, 60.0]), [&shaft]).shape;
        let lid = block([-6.0, -6.0, 20.0], [6.0, 6.0, 21.0]);
        let piece = block([-5.0, -5.0, 5.0], [5.0, 5.0, 8.0]);
        let dropped = DroppedIn { host: "host".into(), piece: "piece".into(), up: [0.0, 0.0, 1.0] };
        let out = measure(&dropped, &mut Host::of(&open, DVec3::Z).unwrap(), &piece).unwrap();
        assert!(out.blocked_mm3 == 0.0 && (out.room_mm.unwrap() - 0.2).abs() < 1e-6, "{out:?}");
        let lidded = BooleanShape::fuse_all(&open, [&lid]).shape;
        let caught = measure(&dropped, &mut Host::of(&lidded, DVec3::Z).unwrap(), &piece).unwrap();
        assert!((caught.blocked_mm3 - 100.0).abs() < 1e-3, "{caught:?}");
    }

    /// Asked of all the ways out at once, the most in the way is what asking each alone finds: nothing where all are
    /// clear, and the worst one's volume, to the bit, where some are not.
    #[test]
    fn ways_out_asked_together_find_what_each_finds_alone() {
        let ways: Vec<Shape> = (0..6).map(|i| f64::from(i) * 10.0).map(|x| block([x, 0.0, 5.0], [x + 5.0, 5.0, 60.0])).collect();
        let wall = block([-5.0, 8.0, 0.0], [60.0, 12.0, 60.0]);
        assert_eq!(most_shared(&ways, &wall), 0.0);
        assert_eq!(most_shared(&[], &wall), 0.0);
        let over_two = BooleanShape::fuse_all(&wall, [&block([21.0, -1.0, 20.0], [24.0, 9.0, 21.0]), &block([39.0, -1.0, 30.0], [46.0, 9.0, 33.0])]).shape;
        let alone = ways.iter().map(|way| shared(way, &over_two)).fold(0.0, f64::max);
        assert!((alone - 75.0).abs() < 1e-9, "{alone}");
        assert_eq!(most_shared(&ways, &over_two), alone);
    }

    /// Parts of one piece that touch, along an edge and along a whole wall, under a lid over one of them.
    #[test]
    fn ways_out_that_touch_each_other_still_find_the_lid() {
        let ways = [
            block([0.0, 0.0, 5.0], [5.0, 5.0, 60.0]),
            block([5.0, 5.0, 5.0], [10.0, 10.0, 60.0]),
            block([10.0, 5.0, 5.0], [15.0, 10.0, 60.0]),
        ];
        let wall = block([-5.0, 12.0, 0.0], [20.0, 16.0, 60.0]);
        assert_eq!(most_shared(&ways, &wall), 0.0);
        for (from, to, over) in [(1.0, 4.0, 12.0), (11.0, 14.0, 15.0), (6.0, 14.0, 20.0)] {
            let lidded = BooleanShape::fuse_all(&wall, [&block([from, 1.0, 20.0], [to, 13.0, 21.0])]).shape;
            let alone = ways.iter().map(|way| shared(way, &lidded)).fold(0.0, f64::max);
            assert!((alone - over).abs() < 1e-9, "{alone} over {from}..{to}");
            assert_eq!(most_shared(&ways, &lidded), alone);
        }
    }

    /// A height is read once per outline: four heights of a straight wall are one, and a step between two of them is
    /// read on both sides of it. A body that can change anywhere is read at every height.
    #[test]
    fn a_straight_wall_is_read_once_between_its_flats() {
        let heights = vec![1.0, 4.0, 2.0, 3.0];
        assert_eq!(outlines_apart(heights.clone(), Some(&[0.0, 5.0])), [1.0]);
        assert_eq!(outlines_apart(heights.clone(), Some(&[0.0, 2.5, 5.0])), [1.0, 3.0]);
        assert_eq!(outlines_apart(heights.clone(), Some(&[0.0, 2.0 - 1e-15, 5.0])), [1.0, 2.0, 3.0], "a height on a flat stands for neither side");
        assert_eq!(outlines_apart(heights, None), [1.0, 2.0, 3.0, 4.0]);

        let stepped = BooleanShape::fuse_all(&block([-5.0, -5.0, 0.0], [5.0, 5.0, 4.0]), [&block([-3.0, -3.0, 4.0], [3.0, 3.0, 6.0])]).shape;
        let mut flats = stepped.flats_across(DVec3::Z).expect("every wall of it stands straight up");
        flats.sort_by(f64::total_cmp);
        flats.dedup();
        assert_eq!(flats, [0.0, 4.0, 6.0]);
        let leaning = DVec3::new(0.1, 0.0, 1.0).normalize();
        assert_eq!(stepped.flats_across(leaning), None);
        assert_eq!(Shape::from(AdHocShape::make_sphere(DVec3::ZERO, 3.0)).flats_across(DVec3::Z), None);
    }
}
