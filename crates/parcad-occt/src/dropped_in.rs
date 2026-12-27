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
    let shared = |swept: &Shape| {
        let met = BooleanShape::common(swept, host.shape).shape;
        if met.faces().count() == 0 { 0.0 } else { met.signed_volume().abs() }
    };
    let ends = [low.z + JUST_INSIDE_MM, high.z - JUST_INSIDE_MM];
    let heights: Vec<f64> = sliced_at.into_iter().chain(ends).collect();
    let mut blocked_mm3 = shared(piece);
    for height in outlines_apart(heights, flats.as_deref()).into_iter().filter(|height| host_high.z - height > JUST_INSIDE_MM) {
        let sheet = opencascade::surfacing::plane_face(up * height, up, reach).ok()?;
        for outline in BooleanShape::common(&sheet, piece).shape.faces() {
            let way_out = crate::stepped::outward(Shape::from(outline.extrude(up * (host_high.z - height))));
            blocked_mm3 = blocked_mm3.max(shared(&way_out));
        }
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
