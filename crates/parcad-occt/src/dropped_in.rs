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

fn measure(dropped: &DroppedIn, host: &Shape, piece: &Shape) -> Option<DroppedInMeasured> {
    let up = DVec3::from(dropped.up);
    let (x, y) = up.any_orthonormal_pair();
    let frame = if x.cross(y).dot(up) > 0.0 { [x, y, up] } else { [y, x, up] };
    let extent = |shape: &Shape| crate::stepped::in_frame(shape, frame[0], frame[1], up).bounds_optimal();
    let ((low, high), (host_low, host_high)) = (extent(piece)?, extent(host)?);
    let reach = [low, high, host_low, host_high].into_iter().map(|p| p.abs().max_element()).fold(0.0, f64::max) * 2.0 + 10.0;
    let room_mm = SLICED_AT
        .iter()
        .map(|share| low.z + share * (high.z - low.z))
        .map(|height| Slice::within(CHORD_MM, piece, frame, height, reach).apart(&Slice::within(CHORD_MM, host, frame, height, reach)))
        .fold(f64::INFINITY, f64::min);
    // What is in its way where it is, and over each of its outlines all the way out.
    let shared = |swept: &Shape| {
        let met = BooleanShape::common(swept, host).shape;
        if met.faces().count() == 0 { 0.0 } else { met.signed_volume().abs() }
    };
    let ends = [low.z + JUST_INSIDE_MM, high.z - JUST_INSIDE_MM];
    let heights = SLICED_AT.iter().map(|share| low.z + share * (high.z - low.z)).chain(ends);
    let mut blocked_mm3 = shared(piece);
    for height in heights.filter(|height| host_high.z - height > JUST_INSIDE_MM) {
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
        for dropped in doc.dropped_in() {
            let (Some(host), Some(piece)) = (body(&dropped.host), body(&dropped.piece)) else { continue };
            let known = self.pieces.iter_mut().find(|(of, shapes, ..)| *of == dropped && shapes[0].is_same(host) && shapes[1].is_same(piece));
            if let Some((.., measured, used)) = known {
                *used = generation;
                out.extend(measured.clone());
                continue;
            }
            crate::protocol::breadcrumb(&format!("lifting {} out of {}", dropped.piece, dropped.host));
            let measured = measure(&dropped, host, piece);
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

    #[test]
    fn a_thin_lid_far_over_a_pocket_is_in_the_way() {
        let block = |from: [f64; 3], to: [f64; 3]| AdHocShape::make_box_point_point(DVec3::from(from), DVec3::from(to)).0;
        let shaft = block([-5.2, -5.2, 5.0], [5.2, 5.2, 70.0]);
        let open = BooleanShape::cut_all(&block([-20.0, -20.0, 0.0], [20.0, 20.0, 60.0]), [&shaft]).shape;
        let lid = block([-6.0, -6.0, 20.0], [6.0, 6.0, 21.0]);
        let piece = block([-5.0, -5.0, 5.0], [5.0, 5.0, 8.0]);
        let dropped = DroppedIn { host: "host".into(), piece: "piece".into(), up: [0.0, 0.0, 1.0] };
        let out = measure(&dropped, &open, &piece).unwrap();
        assert!(out.blocked_mm3 == 0.0 && (out.room_mm.unwrap() - 0.2).abs() < 1e-6, "{out:?}");
        let lidded = BooleanShape::fuse_all(&open, [&lid]).shape;
        let caught = measure(&dropped, &lidded, &piece).unwrap();
        assert!((caught.blocked_mm3 - 100.0).abs() < 1e-3, "{caught:?}");
    }
}
