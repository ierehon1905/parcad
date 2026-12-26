//! How a part stands on a printer's bed: which bodies print as one piece,
//! which way up each piece goes, whether the bed takes it, and where it is
//! drawn. The window's Print view and the 3MF both read this one answer.
//!
//! The places on the bed are for looking at. A slicer arranges better than we
//! do (docs/NEXT.md), so nothing here packs tightly or claims to; what is ours
//! is the piece, its way up and its size against the bed.
//!
//! docs/ARCHITECTURE.md, "On the bed".

use parcad_core::graph::{Doc, V3};
use parcad_core::measure::{self, BedFit};
use parcad_core::printers::{usual_bed, Bed};
use serde::Serialize;

use crate::{round_mm, BodyFit, BodyReport};

/// Between two pieces on one bed, and from a piece to the bed's edge.
const GAP_MM: f64 = 6.0;
/// Between two beds drawn beside each other.
const BEDS_APART_MM: f64 = 40.0;
/// Bodies drawn on one plane already lie side by side: the outline's own noise.
const ONE_PLANE_MM: f64 = 0.01;

/// A part as it prints: one or more beds, and every piece on them.
#[derive(Debug, Clone, Serialize)]
pub struct PrintLayout {
    pub bed: LaidBed,
    /// The middle of each bed's top, in the coordinates the poses land in.
    pub beds: Vec<[f64; 3]>,
    pub pieces: Vec<LaidPiece>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LaidBed {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Whether the brief names this printer; otherwise it is the usual size.
    pub stated: bool,
}

/// One thing a slicer places: a body, or bodies that print as one.
#[derive(Debug, Clone, Serialize)]
pub struct LaidPiece {
    pub name: String,
    /// Its bodies; empty for a part in one solid.
    pub bodies: Vec<String>,
    /// As it stands on the bed.
    pub size: [f64; 3],
    /// Row-major 4×4 from the part as drawn to the piece on the bed.
    pub pose: [f64; 16],
    /// Why the bed does not take it: `268.0 mm long against 256`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over_by: Option<String>,
    /// Where to cut it so every piece goes on this bed; absent when it fits,
    /// and for bodies printed as one, whose cut is not one plane through one shape.
    #[serde(skip)]
    pub cut: Option<String>,
    /// Whether it stands another way up than it is drawn.
    #[serde(skip)]
    pub turned: bool,
}

const UNMOVED: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

type Matrix = [[f64; 3]; 3];

const AS_DRAWN: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const QUARTER_TURN: Matrix = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

/// Bodies that print as one, turned the way they print.
#[derive(Debug, Clone)]
pub struct Piece {
    pub name: String,
    pub bodies: Vec<String>,
    turn: Matrix,
    min: [f64; 3],
    max: [f64; 3],
}

impl Piece {
    fn new(name: String, bodies: Vec<String>, up: V3, corners: impl Iterator<Item = [f64; 3]>) -> Self {
        let mut piece = Self { name, bodies, turn: standing(up), min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };
        for corner in corners {
            let at = times(&piece.turn, corner);
            for i in 0..3 {
                piece.min[i] = piece.min[i].min(at[i]);
                piece.max[i] = piece.max[i].max(at[i]);
            }
        }
        piece
    }

    pub fn size(&self) -> V3 {
        V3::new(self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2])
    }

    /// Planes across its longest overrun that leave pieces the bed takes along
    /// it. A cut only ever makes a piece smaller, so the sizes hold unbuilt.
    fn cut_for(&self, bed: &Bed) -> Option<String> {
        if self.bodies.len() > 1 {
            return None;
        }
        let size = [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]];
        // The long side lies along the bed's long side, whichever way it is drawn.
        let (long, wide) = (bed.x.max(bed.y), bed.x.min(bed.y));
        let room = if size[0] >= size[1] { [long, wide, bed.z] } else { [wide, long, bed.z] };
        let axis = (0..3).max_by(|a, b| (size[*a] / room[*a]).total_cmp(&(size[*b] / room[*b])))?;
        // A cut that stands up on the bed can follow a seam; one lying on it cannot.
        let knob = if axis == 2 { None } else { offered_knob_mm(size[1 - axis]) };
        let count = (size[axis] / (room[axis] - 2.0 * GAP_MM - knob.unwrap_or(0.0))).ceil() as usize;
        // The bed's axis as the script knows it, which `splitAt` takes as `up`.
        let along: [f64; 3] = std::array::from_fn(|col| self.turn[axis][col]);
        let up = crate::print::up_name(along);
        let up = if up.starts_with('[') { up } else { format!("\"{}\"", up.trim_start_matches('+')) };
        let step = size[axis] / count as f64;
        let calls: Vec<String> = (1..count).map(|i| format!("{}", round_mm(self.min[axis] + step * i as f64))).collect();
        let (that, seam) = if knob.is_some() { (" that lock", ", seam: \"puzzle\"") } else { ("", "") };
        Some(format!(
            "cut it into {count} of {:.0} mm{that}: shape.splitAt({}, {{ up: {up}{seam} }}){}",
            step,
            calls[0],
            if calls.len() > 1 { format!(", then the side over it at {}", calls[1..].join(" and ")) } else { String::new() }
        ))
    }

    /// The same piece turned a quarter on the bed.
    fn quarter_turned(&self) -> Self {
        let turn = std::array::from_fn(|row| std::array::from_fn(|col| (0..3).map(|k| QUARTER_TURN[row][k] * self.turn[k][col]).sum()));
        Self {
            turn,
            min: [-self.max[1], self.min[0], self.min[2]],
            max: [-self.min[1], self.max[0], self.max[2]],
            ..self.clone()
        }
    }

    /// The pose that puts the middle of its underside at `at`.
    fn standing_at(&self, at: [f64; 3]) -> [f64; 16] {
        let from = [(self.min[0] + self.max[0]) / 2.0, (self.min[1] + self.max[1]) / 2.0, self.min[2]];
        self.moved(std::array::from_fn(|i| at[i] - from[i]))
    }

    fn moved(&self, by: [f64; 3]) -> [f64; 16] {
        let mut pose = [0.0; 16];
        for row in 0..3 {
            pose[row * 4..row * 4 + 3].copy_from_slice(&self.turn[row]);
            pose[row * 4 + 3] = by[row];
        }
        pose[15] = 1.0;
        pose
    }
}

fn times(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|row| m[row][0] * v[0] + m[row][1] * v[1] + m[row][2] * v[2])
}

/// The shortest turn that takes `up` to +z.
fn standing(up: V3) -> Matrix {
    let length = (up.x * up.x + up.y * up.y + up.z * up.z).sqrt();
    let (x, y, z) = (up.x / length, up.y / length, up.z / length);
    if z > 1.0 - 1e-12 {
        return AS_DRAWN;
    }
    if z < -1.0 + 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
    }
    let k = 1.0 / (1.0 + z);
    [[1.0 - k * x * x, -k * x * y, -x], [-k * x * y, 1.0 - k * y * y, -y], [x, y, z]]
}

fn corners(min: [f64; 3], max: [f64; 3]) -> impl Iterator<Item = [f64; 3]> {
    (0..8).map(move |i| std::array::from_fn(|axis| if i >> axis & 1 == 0 { min[axis] } else { max[axis] }))
}

/// Whether a turned box is the turned body's own bounds, or only holds it.
fn square_to_an_axis(up: V3) -> bool {
    [up.x, up.y, up.z].iter().filter(|c| c.abs() > 1e-9).count() == 1
}

/// The pieces a printer would be given, in the script's order: each printed
/// body alone, but for bodies in one `printedTogether` and bodies printed in
/// place. Empty where nothing is printed.
pub fn pieces(doc: &Doc, s: &parcad_occt::Success, whole: ([f64; 3], [f64; 3]), reports: &[BodyReport], fits: &[BodyFit]) -> Vec<Piece> {
    let as_drawn = V3::new(0.0, 0.0, 1.0);
    let Some(declared) = doc.bodies().filter(|_| !reports.is_empty()) else {
        return vec![Piece::new("part".into(), Vec::new(), as_drawn, corners(whole.0, whole.1))];
    };
    let printed: Vec<(&parcad_core::graph::NamedBody, &BodyReport)> = declared
        .iter()
        .filter(|body| body.printed())
        .filter_map(|body| Some((body, reports.iter().find(|r| r.name == body.name && r.kind == "solid")?)))
        .collect();

    // Halves of one seam stand as close as a hinge printed in place, and are cut to print apart.
    let joined = doc.joined();
    let mut group: Vec<usize> = (0..printed.len()).collect();
    for i in 0..printed.len() {
        for j in 0..i {
            let ((a, at_a), (b, at_b)) = (printed[i], printed[j]);
            let one_object = a.printed_together.is_some() && a.printed_together == b.printed_together;
            let halves = joined.iter().any(|j| j.bodies.contains(&a.name) && j.bodies.contains(&b.name));
            if one_object || (!halves && a.printed_up.is_none() && b.printed_up.is_none() && printed_in_place(at_a, at_b, fits)) {
                let (from, to) = (group[i], group[j]);
                group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            }
        }
    }

    let tilted = printed.iter().any(|(body, _)| body.printed_up.is_some_and(|up| !square_to_an_axis(up)));
    let meshes = if tilted { parcad_occt::body_meshes(s) } else { Vec::new() };
    let mut order = group.clone();
    order.sort_unstable();
    order.dedup();
    order
        .into_iter()
        .map(|root| {
            let members: Vec<_> = printed.iter().zip(&group).filter(|(_, g)| **g == root).map(|(body, _)| *body).collect();
            let up = members[0].0.printed_up.unwrap_or(as_drawn);
            let names: Vec<String> = members.iter().map(|(body, _)| body.name.clone()).collect();
            let name = members[0].0.printed_together.clone().unwrap_or_else(|| names.join(" + "));
            let points: Vec<[f64; 3]> = members
                .iter()
                .flat_map(|(body, report)| match meshes.iter().find(|(name, _)| *name == body.name).filter(|_| !square_to_an_axis(up)) {
                    Some((_, mesh)) => mesh.vertices.iter().map(|v| v.map(f64::from)).collect::<Vec<_>>(),
                    None => corners(report.bounds_min, report.bounds_max).collect(),
                })
                .collect();
            Piece::new(name, names, up, points.into_iter())
        })
        .collect()
}

/// Whether two bodies with no print direction of their own were drawn to print
/// where they stand: both start on one bed, one reaches into the other's box
/// and nothing touches, as a hinge laid open does. A lid on its box or a cap on
/// its jar starts higher; a ball in a cage says so with `printedTogether`.
fn printed_in_place(a: &BodyReport, b: &BodyReport, fits: &[BodyFit]) -> bool {
    let reaches = (0..3).all(|i| a.bounds_min[i] < b.bounds_max[i] && b.bounds_min[i] < a.bounds_max[i]);
    let one_bed = (a.bounds_min[2] - b.bounds_min[2]).abs() <= ONE_PLANE_MM;
    reaches && one_bed && fits.iter().any(|f| f.verdict == "clear" && ((f.a == a.name && f.b == b.name) || (f.a == b.name && f.b == a.name)))
}

impl PrintLayout {
    /// The pose of the piece `body` is part of, where standing it on the bed moves it.
    pub fn pose_of(&self, body: &str) -> Option<[f64; 16]> {
        let piece = self.pieces.iter().find(|piece| piece.bodies.iter().any(|b| b == body))?;
        (piece.pose != UNMOVED).then_some(piece.pose)
    }

    /// What a file laid out this way says of itself; none where nothing moved.
    pub fn told(&self) -> Option<String> {
        let turned: Vec<String> = self.pieces.iter().filter(|p| p.turned).map(|p| format!("`{}`", p.name)).collect();
        if self.pieces.iter().all(|p| p.pose == UNMOVED) {
            return None;
        }
        let turned = if turned.is_empty() { String::new() } else { format!(", {} turned the way up it prints", turned.join(", ")) };
        Some(format!("each piece stands on the bed by itself{turned}; where it stands is for the slicer to arrange"))
    }
}

/// Whether every piece goes on `bed`, each by itself, and which is the first that does not.
pub fn fit(pieces: &[Piece], bed: &Bed) -> BedFit {
    let each: Vec<(&Piece, BedFit)> = pieces.iter().map(|piece| (piece, measure::fits_bed(piece.size(), bed))).collect();
    if let [(piece, only)] = each.as_slice() {
        let turned_over = piece.turn != AS_DRAWN && only.lying == Some("as drawn");
        return BedFit { lying: if turned_over { Some("the way up it prints") } else { only.lying }, ..only.clone() };
    }
    let over: Vec<String> =
        each.iter().filter_map(|(piece, fit)| Some(format!("`{}` {}", piece.name, fit.over_by.as_ref()?))).collect();
    const NAMED: usize = 3;
    let more = over.len().saturating_sub(NAMED);
    BedFit {
        bed: bed.name.clone(),
        fits: over.is_empty(),
        lying: over.is_empty().then_some("each piece by itself"),
        over_by: (!over.is_empty())
            .then(|| format!("{}{}", over[..over.len() - more].join(", "), if more > 0 { format!(", and {more} more") } else { String::new() })),
    }
}

/// Stand `pieces` on the bed the brief gives, or on the usual one.
pub fn lay(pieces: Vec<Piece>, stated: Option<Bed>) -> Option<PrintLayout> {
    if pieces.is_empty() {
        return None;
    }
    let is_stated = stated.is_some();
    let bed = &stated.unwrap_or_else(usual_bed);
    let laid = |piece: &Piece, pose| {
        let size = piece.size();
        LaidPiece {
            name: piece.name.clone(),
            bodies: piece.bodies.clone(),
            size: [round_mm(size.x), round_mm(size.y), round_mm(size.z)],
            pose,
            turned: piece.turn[2] != AS_DRAWN[2],
            cut: measure::fits_bed(size, bed).over_by.and_then(|_| piece.cut_for(bed)),
            over_by: measure::fits_bed(size, bed).over_by,
        }
    };
    let bed_out = LaidBed { name: bed.name.clone(), x: bed.x, y: bed.y, z: bed.z, stated: is_stated };

    if let Some(middle) = lying_already(&pieces, bed) {
        let pieces = pieces.iter().map(|piece| laid(piece, piece.moved([0.0; 3]))).collect();
        return Some(PrintLayout { bed: bed_out, beds: vec![middle], pieces });
    }

    // Rows from the back left corner; a piece no bed takes has one to itself.
    let pieces: Vec<Piece> = pieces
        .into_iter()
        .map(|piece| match measure::fits_bed(piece.size(), bed).lying {
            Some("turned 90°") => piece.quarter_turned(),
            _ => piece,
        })
        .collect();
    let mut plates: Vec<Plate> = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        let size = piece.size();
        let alone = measure::fits_bed(size, bed).over_by.is_some();
        let onto = if alone { None } else { plates.iter_mut().filter(|plate| !plate.taken).find_map(|plate| plate.take(i, size, bed)) };
        if onto.is_none() {
            let mut plate = Plate { taken: alone, ..Plate::default() };
            plate.put(i, size);
            plates.push(plate);
        }
    }
    let across = (plates.len() as f64).sqrt().ceil() as usize;
    let mut beds = Vec::new();
    let mut poses = vec![[0.0; 16]; pieces.len()];
    for (n, plate) in plates.iter().enumerate() {
        let middle = [(n % across) as f64 * (bed.x + BEDS_APART_MM), -((n / across) as f64) * (bed.y + BEDS_APART_MM), 0.0];
        let (width, depth) = plate.used;
        for (i, x, y) in &plate.spots {
            poses[*i] = pieces[*i].standing_at([middle[0] + x - width / 2.0, middle[1] + y - depth / 2.0, 0.0]);
        }
        beds.push(middle);
    }
    let pieces = pieces.iter().zip(poses).map(|(piece, pose)| laid(piece, pose)).collect();
    Some(PrintLayout { bed: bed_out, beds, pieces })
}

/// One bed being filled, row by row from its corner.
#[derive(Default)]
struct Plate {
    /// Held by a piece too big for it, which nothing joins.
    taken: bool,
    /// Which piece, and where its middle is from the corner of what is used.
    spots: Vec<(usize, f64, f64)>,
    row: (f64, f64),
    row_depth: f64,
    used: (f64, f64),
}

impl Plate {
    fn take(&mut self, i: usize, size: V3, bed: &Bed) -> Option<()> {
        let room = (bed.x - 2.0 * GAP_MM, bed.y - 2.0 * GAP_MM);
        if self.row.0 + size.x > room.0 {
            let next = self.row.1 + self.row_depth + GAP_MM;
            if next + size.y > room.1 {
                return None;
            }
            (self.row, self.row_depth) = ((0.0, next), 0.0);
        }
        if self.row.1 + size.y > room.1 || size.x > room.0 {
            return None;
        }
        self.put(i, size);
        Some(())
    }

    fn put(&mut self, i: usize, size: V3) {
        self.spots.push((i, self.row.0 + size.x / 2.0, self.row.1 + size.y / 2.0));
        self.used = (self.used.0.max(self.row.0 + size.x), self.used.1.max(self.row.1 + size.y));
        self.row.0 += size.x + GAP_MM;
        self.row_depth = self.row_depth.max(size.y);
    }
}

/// The middle of the bed under a part drawn as it prints: one piece, or pieces
/// side by side on one plane that go on the bed together. Nothing moves then.
fn lying_already(pieces: &[Piece], bed: &Bed) -> Option<[f64; 3]> {
    let needs_a_turn = |piece: &Piece| piece.turn != AS_DRAWN || measure::fits_bed(piece.size(), bed).lying == Some("turned 90°");
    if pieces.iter().any(needs_a_turn) {
        return None;
    }
    let floor = pieces[0].min[2];
    let min: [f64; 3] = std::array::from_fn(|i| pieces.iter().map(|p| p.min[i]).fold(f64::INFINITY, f64::min));
    let max: [f64; 3] = std::array::from_fn(|i| pieces.iter().map(|p| p.max[i]).fold(f64::NEG_INFINITY, f64::max));
    if pieces.len() > 1 {
        let apart = |a: &Piece, b: &Piece| (0..2).any(|i| a.max[i] <= b.min[i] || b.max[i] <= a.min[i]);
        let side_by_side = pieces.iter().enumerate().all(|(i, a)| pieces[..i].iter().all(|b| apart(a, b)));
        let together = V3::new(max[0] - min[0], max[1] - min[1], max[2] - min[2]);
        if !side_by_side || pieces.iter().any(|p| (p.min[2] - floor).abs() > ONE_PLANE_MM) || measure::fits_bed(together, bed).lying != Some("as drawn") {
            return None;
        }
    }
    Some([(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0, floor])
}

/// How far the knob of `seam: "puzzle"`, the one offered, stands past the cut
/// on a face up to `face_mm` across, or `None` where no part of it takes one.
fn offered_knob_mm(face_mm: f64) -> Option<f64> {
    const NARROWEST_FACE_MM: f64 = 10.0;
    const WIDEST_PITCH_MM: f64 = 1.5 * 55.0;
    // The finished curve rounds a little past its tip.
    const REACH: f64 = 19.6 / 51.0;
    (face_mm >= NARROWEST_FACE_MM).then_some(REACH * face_mm.min(WIDEST_PITCH_MM))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(name: &str, up: V3, min: [f64; 3], max: [f64; 3]) -> Piece {
        Piece::new(name.into(), vec![name.into()], up, corners(min, max))
    }
    const UP: V3 = V3 { x: 0.0, y: 0.0, z: 1.0 };

    fn printer(name: &str) -> Option<Bed> {
        parcad_core::printers::Printer::Named(name.into()).bed()
    }

    fn through(pose: &[f64; 16], v: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|r| pose[r * 4] * v[0] + pose[r * 4 + 1] * v[1] + pose[r * 4 + 2] * v[2] + pose[r * 4 + 3])
    }

    /// Where a posed piece ends up: its lowest and highest corner.
    fn stands(laid: &LaidPiece, min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        let at: Vec<[f64; 3]> = corners(min, max).map(|c| through(&laid.pose, c)).collect();
        (
            std::array::from_fn(|i| at.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min)),
            std::array::from_fn(|i| at.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max)),
        )
    }

    #[test]
    fn a_knob_stands_no_further_out_than_a_cut_is_planned_for() {
        let all: serde_json::Value = serde_json::from_str(include_str!("../../../eval/seams.json")).unwrap();
        let puzzle: parcad_core::seam::Seam = serde_json::from_value(all["puzzle"].clone()).unwrap();
        for face in (10..400).step_by(3).map(f64::from) {
            let region = puzzle.region(&[[-face / 2.0, face / 2.0]], face / 2.0, 50.0).unwrap();
            let (_, [out, _]) = region.under.bounds();
            let planned = offered_knob_mm(face).unwrap();
            assert!(out <= planned && (out > 0.99 * planned || face > 55.0), "{face} mm across: {out} past the cut, {planned} planned");
        }
        assert_eq!(offered_knob_mm(9.0), None);
    }

    #[test]
    fn a_turn_takes_its_way_up_to_the_top_and_mirrors_nothing() {
        for up in [UP, V3::new(0.0, 0.0, -1.0), V3::new(1.0, 0.0, 0.0), V3::new(0.0, -2.0, 0.0), V3::new(1.0, 2.0, -3.0)] {
            let m = standing(up);
            let length = (up.x * up.x + up.y * up.y + up.z * up.z).sqrt();
            let top = times(&m, [up.x / length, up.y / length, up.z / length]);
            assert!(top[0].abs() < 1e-12 && top[1].abs() < 1e-12 && (top[2] - 1.0).abs() < 1e-12, "{up:?} went to {top:?}");
            let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
            assert!((det - 1.0).abs() < 1e-12, "{up:?} has determinant {det}");
        }
    }

    #[test]
    fn a_lid_is_turned_over_and_stood_beside_its_box() {
        let (base, lid) = (([-30.0, -20.0, 0.0], [30.0, 20.0, 25.0]), ([-30.0, -20.0, 21.0], [30.0, 20.0, 28.0]));
        let laid = lay(vec![piece("base", UP, base.0, base.1), piece("lid", V3::new(0.0, 0.0, -1.0), lid.0, lid.1)], None).unwrap();
        assert_eq!((laid.bed.x, laid.bed.stated, laid.beds.len()), (256.0, false, 1));
        let (base, lid) = (stands(&laid.pieces[0], base.0, base.1), stands(&laid.pieces[1], lid.0, lid.1));
        assert!(base.0[2].abs() < 1e-9 && lid.0[2].abs() < 1e-9, "both stand on the bed");
        assert!((lid.0[0] - base.1[0] - GAP_MM).abs() < 1e-9, "side by side");
        // The plate's top, z = 28 as drawn, is what rests on the bed.
        assert!(through(&laid.pieces[1].pose, [0.0, 0.0, 28.0])[2].abs() < 1e-9);
    }

    #[test]
    fn a_part_drawn_as_it_prints_is_not_moved() {
        let apart = lay(vec![piece("a", UP, [0.0, 0.0, 0.0], [20.0, 20.0, 5.0]), piece("b", UP, [30.0, 0.0, 0.0], [50.0, 20.0, 9.0])], None).unwrap();
        assert!(apart.pieces.iter().all(|p| p.pose == piece("", UP, [0.0; 3], [1.0; 3]).moved([0.0; 3])));
        assert_eq!(apart.beds, [[25.0, 10.0, 0.0]]);
        let plate = lay(vec![piece("plate", UP, [0.0; 3], [300.0, 324.0, 5.0])], printer("H2D")).unwrap();
        let (min, max) = stands(&plate.pieces[0], [0.0; 3], [300.0, 324.0, 5.0]);
        assert!((max[0] - min[0] - 324.0).abs() < 1e-9 && (max[1] - min[1] - 300.0).abs() < 1e-9, "turned to lie on a bed deeper than wide");
        let centred = lay(vec![piece("part", UP, [-5.0; 3], [5.0; 3])], None).unwrap();
        assert_eq!(centred.beds, [[0.0, 0.0, -5.0]]);
    }

    #[test]
    fn each_piece_is_judged_by_itself() {
        let bar = |name: &str, from: f64, to: f64| piece(name, UP, [from, 0.0, 0.0], [to, 40.0, 20.0]);
        let usual = &usual_bed();
        assert!(fit(&[bar("left", 0.0, 200.0), bar("right", 200.0, 400.0)], usual).fits);
        let over = fit(&[bar("left", 0.0, 200.0), bar("right", 200.0, 468.0)], usual);
        assert_eq!((over.fits, over.over_by.as_deref()), (false, Some("`right` 268.0 mm long against 256")));

        // Two that do not go on one bed together get a bed each, and the one too big is marked.
        let laid = lay(vec![bar("left", 0.0, 200.0), bar("right", 200.0, 468.0)], printer("Bambu P1S")).unwrap();
        assert_eq!((laid.beds.len(), laid.bed.stated), (2, true));
        assert_eq!(laid.pieces[1].cut.as_deref(), Some("cut it into 2 of 134 mm that lock: shape.splitAt(334, { up: \"x\", seam: \"puzzle\" })"));
        // Two halves of 240 mm fit a 256 mm bed; with a knob on one of them they do not.
        let long = lay(vec![piece("long", UP, [0.0; 3], [480.0, 80.0, 20.0])], printer("Bambu P1S")).unwrap();
        assert_eq!(long.pieces[0].cut.as_deref(), Some("cut it into 3 of 160 mm that lock: shape.splitAt(160, { up: \"x\", seam: \"puzzle\" }), then the side over it at 320"));
        let rod = lay(vec![piece("rod", UP, [0.0; 3], [300.0, 8.0, 8.0])], printer("Bambu P1S")).unwrap();
        assert_eq!(rod.pieces[0].cut.as_deref(), Some("cut it into 2 of 150 mm: shape.splitAt(150, { up: \"x\" })"), "no room for a knob");
        let mast = lay(vec![piece("mast", V3::new(0.0, -1.0, 0.0), [0.0; 3], [10.0, 600.0, 10.0])], None).unwrap();
        assert_eq!(mast.pieces[0].cut.as_deref(), Some("cut it into 3 of 200 mm: shape.splitAt(-400, { up: \"-y\" }), then the side over it at -200"));
        assert_eq!(laid.pieces.iter().map(|p| p.over_by.is_some()).collect::<Vec<_>>(), [false, true]);
    }

    #[test]
    fn a_full_bed_starts_another() {
        let many: Vec<Piece> = (0..10).map(|i| piece(&format!("p{i}"), V3::new(0.0, 0.0, -1.0), [0.0; 3], [100.0, 100.0, 10.0])).collect();
        let laid = lay(many, printer("A1 mini")).unwrap();
        assert_eq!((laid.bed.x, laid.beds.len()), (180.0, 10));
        let small: Vec<Piece> = (0..10).map(|i| piece(&format!("p{i}"), V3::new(0.0, 0.0, -1.0), [0.0; 3], [50.0, 50.0, 10.0])).collect();
        let laid = lay(small, printer("A1 mini")).unwrap();
        assert_eq!(laid.beds.len(), 2);
        let on_first: Vec<_> = laid.pieces[..9].iter().map(|p| stands(p, [0.0; 3], [50.0, 50.0, 10.0])).collect();
        assert!(on_first.iter().all(|(min, max)| min[0] >= -90.0 && max[0] <= 90.0 && min[1] >= -90.0 && max[1] <= 90.0), "{on_first:?}");
    }
}
