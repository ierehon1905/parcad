//! Whether a place thin in one body is thin in what gets printed.
//!
//! Bodies printed together are one object in several colours. Where a colour
//! runs out against its neighbour — the point of a wing, a stripe's tapering
//! end — the sweep reads it as a wall of nothing, and the nozzle does lay no
//! line of that colour there. It lays the neighbour's, and the object is whole.
//! So from each side of a thin place in such a body the question is whether,
//! going out of that side and never into air, there is room for a line in
//! another body of the object within [`AWAY_MM`].
//!
//! Going out of a side is what keeps real defects. A fin standing on a plate
//! has air on both sides, two thin lips back to back have no room in either,
//! and a fin a tenth of a millimetre off a wall is past a gap. The way starts
//! [`RIM_MM`] clear of the side's own rims, or the plate at the fin's foot
//! would be beside it, and a knife edge is asked all along it. A piece thin throughout is never excused either,
//! however well carried: that colour would not be printed at all.
//!
//! docs/GOTCHAS.md, "A colour running out failed the print check".

use super::*;
use crate::protocol::{Beside, BESIDE_LOOK_MM};
use opencascade::primitives::SolidProbe;

/// Two bodies this near are in contact. A drawing's colours share a border to
/// rounding, but where one's point was squared off a few hundredths stay open,
/// and a slicer closes a gap of up to 0.098 mm itself (PrusaSlicer's and
/// Bambu Studio's closing radius, 0.049).
const TOUCHING_MM: f64 = 0.03;
/// A reading no wider than this is a knife edge's own.
const EDGE_MM: f64 = 1e-3;
/// How far in from a knife edge its two sides are looked at: at the edge
/// itself nothing has a width to stand beside.
const IN_FROM_EDGE_MM: [f64; 5] = [0.02, 0.05, 0.1, 0.2, 0.3];
/// How far from its own rims a side is left: what meets it only there is under
/// it or over it.
const RIM_MM: f64 = 0.1;
/// The same for a side with no room for that, a hair under 0.2 mm one way.
const HAIR_RIM_MM: f64 = 0.02;
/// How far along its side a place is moved to be clear of a rim, in rims.
const ALONG: [f64; 2] = [1.2, 2.5];
/// How near the body's boundary a point counts as on this side of it, and the
/// least that boundary faces the side's own way there: a curved side is one.
const ON_SIDE_MM: f64 = 0.02;
const FACING_COS: f64 = 0.7;
/// Spots a seam is asked at, evenly along its sharp stretch.
const SEAM_SPOTS: usize = 24;
/// Starts looked out from, a side.
const STARTS: usize = 3;
/// How far out of a side the middle of a line is looked for.
const AWAY_MM: [f64; 4] = [0.17, 0.3, 0.45, 0.6];
/// Past any part: a body's boundary is looked for however far it is.
const ANYWHERE_MM: f64 = 1e6;
/// How many faces are asked which side a point is on before the solid is: past
/// an edge, then a vertex.
const FACE_TRIES: usize = 6;
/// How far from straight out of the side, in degrees.
const ASIDE_DEG: [f64; 2] = [30.0, 60.0];
/// A piece no longer than this that is thin throughout is a speck: nobody
/// misses it.
const SPECK_MM: f64 = 1.0;

/// One free-standing piece of a body: its faces, and how long it is.
struct Piece {
    faces: std::ops::Range<usize>,
    longest_mm: f64,
}

fn pieces_of(shape: &Shape) -> Vec<Piece> {
    let mut first = 0;
    let pieces: Vec<Piece> = shape
        .solids()
        .iter()
        .map(|solid| {
            let count = solid.faces().count();
            let longest_mm = solid.bounds_enclosing().map_or(f64::INFINITY, |(lo, hi)| (hi - lo).max_element());
            first += count;
            Piece { faces: first - count..first, longest_mm }
        })
        .collect();
    // Faces that are in no one solid leave their piece unknown, and nothing excused.
    if first == shape.faces().count() { pieces } else { Vec::new() }
}

/// A point on one side of a thin place, and which way is out of the body there.
type Side = (DVec3, DVec3);

/// Where to look out from, spot by spot: the place's two sides, clear of
/// their rims. A wall reading is one spot; a seam is one reading for a whole
/// edge, and each spot along it is asked for itself.
fn spots(nearest: &mut NearestBoundary, s: &ThicknessSample) -> Vec<Vec<Side>> {
    if s.thickness_mm > EDGE_MM {
        let (at, opposite, inward) = (DVec3::from_array(s.at), DVec3::from_array(s.opposite), DVec3::from_array(s.inward));
        let centre = at + inward * (s.thickness_mm / 2.0);
        let sides = [(at, -inward), (opposite, (opposite - centre).normalize_or_zero())];
        return vec![sides.into_iter().flat_map(|side| clear_of_rims(nearest, side)).collect()];
    }
    let points: Vec<(DVec3, DVec3)> = s.seam.iter().map(|(p, into)| (DVec3::from_array(*p), DVec3::from_array(*into))).collect();
    let spots: Vec<Vec<Side>> = (0..points.len().min(SEAM_SPOTS))
        .map(|k| {
            let i = if points.len() <= SEAM_SPOTS { k } else { k * (points.len() - 1) / (SEAM_SPOTS - 1) };
            let way = (points[(i + 1).min(points.len() - 1)].0 - points[i.saturating_sub(1)].0).normalize_or_zero();
            beside_seam(nearest, s.faces, points[i], way)
        })
        .collect();
    // The seam's own ends are rims: nothing is looked out from there.
    spots.into_iter().filter(|spot| !spot.is_empty()).collect()
}

/// The two sides of a seam at one point of it, a little in from the edge,
/// where the same side goes on [`RIM_MM`] both ways along it.
fn beside_seam(nearest: &mut NearestBoundary, faces: (usize, usize), (at, into): (DVec3, DVec3), way: DVec3) -> Vec<Side> {
    let mut found = Vec::new();
    for step in IN_FROM_EDGE_MM {
        for face in [faces.0, faces.1] {
            let inside = at + into * step;
            let Some(side) = nearest.project(face, inside).filter(|(p, _)| (*p - inside).length() <= step) else { continue };
            if [RIM_MM, -RIM_MM].into_iter().all(|rim| on_side(nearest, side, side.0 + way * rim).is_some()) {
                found.push(side);
            }
        }
    }
    found
}

/// Two directions in the plane square to `out`.
fn square_to(out: DVec3) -> Option<(DVec3, DVec3)> {
    let across = [DVec3::Z, DVec3::X].into_iter().find_map(|axis| (axis - out * axis.dot(out)).try_normalize().filter(|a| a.dot(axis) > 0.5))?;
    Some((across, out.cross(across)))
}

/// The boundary at `q`, where that is still this side.
fn on_side(nearest: &mut NearestBoundary, (_, out): Side, q: DVec3) -> Option<Side> {
    let touch = nearest.nearest_within(q, ON_SIDE_MM)?;
    nearest.project(touch.face, touch.point).filter(|(_, outward)| outward.dot(out) > FACING_COS)
}

/// The place itself or points a little way along its side, those that have the
/// same side [`RIM_MM`] further on every way.
fn clear_of_rims(nearest: &mut NearestBoundary, side: Side) -> Vec<Side> {
    let Some((across, along)) = square_to(side.1) else { return Vec::new() };
    let ways: Vec<DVec3> = [across, along, (across + along).normalize(), (across - along).normalize()].into_iter().flat_map(|way| [way, -way]).collect();
    let mut clear_by = |rim: f64| -> Vec<Side> {
        std::iter::once(side.0)
            .chain(ALONG.iter().flat_map(|rims| ways.iter().map(move |way| side.0 + *way * *rims * rim)))
            .filter_map(|q| {
                let start = on_side(nearest, side, q)?;
                ways[..4].iter().all(|way| on_side(nearest, side, start.0 + *way * rim).is_some()).then_some(start)
            })
            .take(STARTS)
            .collect()
    };
    let clear = clear_by(RIM_MM);
    if clear.is_empty() { clear_by(HAIR_RIM_MM) } else { clear }
}

/// The object's bodies, as this thread looks them up.
struct Object<'a, 'b> {
    bodies: &'a [Body<'b>],
    boxes: &'a [Option<(DVec3, DVec3)>],
    nearest: &'a mut [NearestBoundary],
    /// Loaded on the first question about a body, which is most of its cost.
    probes: Vec<Option<SolidProbe>>,
}

impl Object<'_, '_> {
    fn holds(&self, b: usize, p: DVec3) -> bool {
        let slack = DVec3::splat(TOUCHING_MM);
        self.boxes[b].is_some_and(|(lo, hi)| p.cmpge(lo - slack).all() && p.cmple(hi + slack).all())
    }

    /// Whether `p`, which is not on a boundary, is inside the body, where a
    /// face can say. Square across from its nearest boundary point nothing
    /// lies between the two, so the face's own outward says. Where that point
    /// is on an edge, `p` is moved to stand square across from the face beside
    /// the edge — off that face's own plane first, where it is in it — each
    /// time less far than the boundary is, so on the same side still.
    fn inside_by_face(&mut self, b: usize, mut p: DVec3) -> Option<bool> {
        for _ in 0..FACE_TRIES {
            let touch = self.nearest[b].nearest_within(p, ANYWHERE_MM)?;
            let (_, out) = self.nearest[b].project(touch.face, touch.point)?;
            let above = (p - touch.point).dot(out);
            if above.abs() > touch.distance * (1.0 - 1e-6) {
                return Some(above < 0.0);
            }
            if above.abs() < 0.25 * touch.distance {
                p += out * 0.5 * touch.distance;
                continue;
            }
            let aside = touch.point + out * above - p;
            p += aside.normalize_or_zero() * (aside.length() + touch.distance) / 2.0;
        }
        None
    }

    /// The body `p` is in, and how far in. The bodies of one object share no
    /// material, so the solids themselves, four hundred times as dear to ask,
    /// are asked only where no face claims the point.
    fn around(&mut self, others: &[usize], p: DVec3, reach: f64) -> Option<(usize, f64)> {
        let mut unsure = Vec::new();
        let mut found = None;
        for &b in others {
            if !self.holds(b, p) {
                continue;
            }
            match self.inside_by_face(b, p) {
                Some(true) => {
                    found = Some(b);
                    break;
                }
                Some(false) => {}
                None => unsure.push(b),
            }
        }
        let found = found.or_else(|| {
            unsure.into_iter().find(|&b| {
                let shape = self.bodies[b].shape;
                self.probes[b].get_or_insert_with(|| shape.solid_probe()).classify_points(&[p], SURFACE_TOLERANCE_MM) == [PointState::Inside]
            })
        })?;
        Some((found, self.nearest[found].nearest_within(p, reach).map_or(reach, |touch| touch.distance)))
    }

    /// Whether the way from `from` to `to` stays in the other bodies' material,
    /// gaps a slicer closes aside. From a point this far inside a body the next so
    /// far are inside it too, so the way is walked by that much at a time.
    fn solid_way(&mut self, others: &[usize], from: DVec3, to: DVec3) -> bool {
        let length = (to - from).length();
        let way = (to - from) / length;
        let mut gone = TOUCHING_MM;
        while gone < length {
            let p = from + way * gone;
            let touching = others.iter().any(|&b| self.holds(b, p) && self.nearest[b].nearest_within(p, TOUCHING_MM).is_some());
            let Some(clear) = (if touching { Some(TOUCHING_MM) } else { self.around(others, p, length).map(|(_, depth)| depth) }) else { return false };
            gone += clear;
        }
        true
    }

    /// The body with the most room for a line out of `side`, and how thick it
    /// is there: the first of [`BESIDE_LOOK_MM`], or the thickest found.
    fn line_beside(&mut self, others: &[usize], (p, out): Side) -> Option<(usize, f64)> {
        let (across, along) = square_to(out)?;
        let aside = ASIDE_DEG.iter().flat_map(|deg| {
            let (sin, cos) = deg.to_radians().sin_cos();
            (0..8).map(move |k| {
                let (s, c) = (f64::from(k) * std::f64::consts::FRAC_PI_4).sin_cos();
                out * cos + (across * c + along * s) * sin
            })
        });
        let mut best: Option<(usize, f64)> = None;
        for way in std::iter::once(out).chain(aside) {
            for away in AWAY_MM {
                let middle = p + way * away;
                let Some((b, depth)) = self.around(others, middle, BESIDE_LOOK_MM / 2.0) else { continue };
                let room = 2.0 * depth;
                let least = best.map_or(CORNER_TIP_WIDTH_MM * (1.0 - 1e-6), |(_, most)| most);
                if room <= least || !self.solid_way(others, p, middle) {
                    continue;
                }
                best = Some((b, room));
                if room >= BESIDE_LOOK_MM {
                    return best;
                }
            }
        }
        best
    }
}

/// Mark every reading at or under the threshold where the object printed is
/// not thin, with the body that has room for a line beside it. A reading past
/// [`BESIDE_LOOK_MM`] is left alone: nothing thicker than that is looked for.
pub(super) fn mark_beside(bodies: &[Body], nearest: &mut [NearestBoundary], samples: &mut [ThicknessSample], threshold: Option<f64>) {
    let threshold = threshold.unwrap_or(BESIDE_LOOK_MM).min(BESIDE_LOOK_MM);
    if bodies.iter().all(|b| b.together.is_none()) {
        return;
    }
    let boxes: Vec<Option<(DVec3, DVec3)>> = bodies.iter().map(|b| b.together.and_then(|_| b.shape.bounds_enclosing())).collect();
    let body_of: Vec<Option<usize>> = samples
        .iter()
        .map(|s| bodies.iter().position(|body| body.name.map(str::to_owned) == s.body).filter(|&b| bodies[b].together.is_some()))
        .collect();

    let pieces: Vec<Vec<Piece>> = bodies.iter().map(|b| if b.together.is_some() { pieces_of(b.shape) } else { Vec::new() }).collect();
    let piece_of = |b: usize, face: usize| pieces[b].iter().position(|piece| piece.faces.contains(&face));
    let mut thickest: HashMap<(usize, usize), f64> = HashMap::new();
    for (s, b) in samples.iter().zip(&body_of) {
        let Some(b) = *b else { continue };
        if let Some(piece) = piece_of(b, s.faces.0) {
            let most = thickest.entry((b, piece)).or_insert(0.0);
            *most = most.max(s.thickness_mm);
        }
    }
    let is_printed = |b: usize, face: usize| {
        piece_of(b, face).is_some_and(|piece| {
            pieces[b][piece].longest_mm <= SPECK_MM || thickest.get(&(b, piece)).is_some_and(|&most| most >= CORNER_TIP_WIDTH_MM)
        })
    };

    let mut object = Object { bodies, boxes: &boxes, nearest, probes: bodies.iter().map(|_| None).collect() };
    for (s, b) in samples.iter_mut().zip(&body_of) {
        let Some(b) = *b else { continue };
        if s.kind == ThinKind::Edge || s.thickness_mm > threshold || !is_printed(b, s.faces.0) {
            continue;
        }
        let others: Vec<usize> = (0..bodies.len()).filter(|&o| o != b && !bodies[o].surface && bodies[o].together == bodies[b].together).collect();
        // Carried where every spot of it is, and as well as the worst of them.
        let mut worst: Option<(usize, f64)> = None;
        for spot in spots(&mut object.nearest[b], s) {
            let mut best: Option<(usize, f64)> = None;
            for start in spot {
                let found = object.line_beside(&others, start);
                best = [best, found].into_iter().flatten().max_by(|x, y| x.1.total_cmp(&y.1));
                if best.is_some_and(|(_, most)| most >= BESIDE_LOOK_MM) {
                    break;
                }
            }
            worst = [worst, best].into_iter().flatten().min_by(|x, y| x.1.total_cmp(&y.1));
            if best.is_none() {
                worst = None;
                break;
            }
        }
        s.beside = worst.and_then(|(other, thickness_mm)| Some(Beside { body: bodies[other].name?.to_owned(), thickness_mm }));
    }
}
