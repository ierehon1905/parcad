//! How a part stands on a printer's bed: which bodies print as one piece,
//! which way up each piece goes, whether the bed takes it, and where it is
//! drawn. The window's Print view and the 3MF both read this one answer.
//!
//! The places on the bed are for looking at. A slicer arranges better than we
//! do, so nothing here packs tightly or claims to; what is ours is the piece, its way up and its size against the bed.
//! A way up is the author's to give. A piece with none is stood as drawn; where
//! that is on an edge it is laid on a flat side, and said to have none.
//!
//! docs/ARCHITECTURE.md, "On the bed".

use std::cell::LazyCell;

use parcad_core::graph::{Doc, NamedBody, V3};
use parcad_core::measure::{self, BedFit};
use parcad_core::printers::{usual_bed, Bed};
use parcad_core::PartReport;
use serde::Serialize;

use crate::{round_mm, BodyFit, BodyReport};

mod arrange;
#[cfg(test)]
mod build_tests;
mod drawn;
mod outline;
use arrange::{arrange, turn_alike, Arranged};
use drawn::Drawn;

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
    /// Set where its script leaves nothing flat of it on the bed: `laid_flat`
    /// where it has no `.printedUp()` and lies on its largest flat side,
    /// `on_edge` where it has one that does that, or no flat side the bed takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_edge: Option<OnEdge>,
}

/// A piece with nothing flat on the bed, and what of it could be.
#[derive(Debug, Clone, PartialEq)]
pub struct OnEdge {
    /// The way up its script gives, where it gives one.
    pub given: Option<[f64; 3]>,
    /// The widest first, and only those the bed takes where it takes any. Never
    /// empty: a ball has no better way to stand, and its overhang is what to say of it.
    pub ways: Vec<Way>,
    /// The way it is laid for want of one given: the first of `ways`. None where
    /// the bed takes it as drawn and on no flat side.
    pub laid: Option<Way>,
}

impl Serialize for OnEdge {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(if self.laid.is_some() { "laid_flat" } else { "on_edge" })
    }
}

/// A way up that rests a piece on a flat face of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Way {
    pub up: [f64; 3],
    pub area_mm2: f64,
    pub tall_mm: f64,
}

impl Way {
    /// The call that gives it. A direction is written fine enough that the face lies flat.
    pub fn call(&self) -> String {
        format!(".printedUp({})", written(self.up))
    }
}

/// A direction as a script writes it: `"-y"`, or `[0, -0.20791, 0.97815]`.
pub fn written(up: [f64; 3]) -> String {
    let named = crate::print::up_name(up);
    if !named.starts_with('[') {
        return format!("\"{named}\"");
    }
    let [x, y, z] = up.map(|c| (c * 1e5).round() / 1e5 + 0.0);
    format!("[{x}, {y}, {z}]")
}

const UNMOVED: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

type Matrix = [[f64; 3]; 3];

const AS_DRAWN: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const QUARTER_TURN: Matrix = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

/// A piece turned one way, and the box round it then.
#[derive(Debug, Clone, Copy)]
struct Stand {
    turn: Matrix,
    min: [f64; 3],
    max: [f64; 3],
}

/// Bodies that print as one, turned the way they print.
#[derive(Debug, Clone)]
pub struct Piece {
    pub name: String,
    pub bodies: Vec<String>,
    /// The way up it prints, and turned no further than that takes.
    given: Stand,
    /// Turned on the bed as well, square to it. None for a part that is one piece as drawn.
    squared: Option<Stand>,
    /// Its centre of mass as drawn.
    middle: [f64; 3],
    volume_mm3: f64,
    /// The first piece it is like, by its place among them; its own where it is the first.
    like: usize,
    on_edge: Option<OnEdge>,
}

impl Piece {
    /// The bodies between `corners`, stood `up` and turned no further.
    fn standing(name: String, bodies: Vec<String>, up: V3, corners: &[[f64; 3]]) -> Self {
        let given = Stand::of(standing([up.x, up.y, up.z]), corners);
        let middle = std::array::from_fn(|i| corners.iter().map(|p| p[i]).sum::<f64>() / corners.len() as f64);
        Self { name, bodies, given, squared: None, middle, volume_mm3: 0.0, like: 0, on_edge: None }
    }

    /// Its way up settled: the one `given`, as drawn, or a flat side where that is an edge.
    fn settled(self, drawn: &Drawn, points: &LazyCell<Vec<[f64; 3]>, impl FnOnce() -> Vec<[f64; 3]>>, given: Option<V3>, bed: &Bed) -> Self {
        let on_edge = OnEdge::of(&self, drawn, points, given, bed);
        let laid = on_edge.as_ref().and_then(|edge| edge.laid);
        let piece = laid.map(|way| self.stood(way.up, drawn, points)).unwrap_or(self);
        Self { on_edge, ..piece }
    }

    /// The same piece stood `up` instead, square to the bed.
    fn stood(&self, up: [f64; 3], drawn: &Drawn, points: &[[f64; 3]]) -> Self {
        let mut piece = Self { given: Stand::of(standing(up), points), ..self.clone() };
        piece.set_square(drawn, points);
        piece
    }

    /// Turn it on the bed so its straight sides run along the bed's.
    fn set_square(&mut self, drawn: &Drawn, points: &[[f64; 3]]) {
        let Stand { turn, .. } = self.given;
        let from_above = |p: [f64; 3]| {
            let [x, y, _] = times(&turn, p);
            [x, y]
        };
        let sides: Vec<(f64, f64)> = drawn
            .sides(turn[2])
            .map(|(out, area)| {
                let [x, y] = from_above(out);
                (y.atan2(x).to_degrees(), area)
            })
            .collect();
        let degrees = outline::square(&outline::hull(points.iter().map(|p| from_above(*p))), self.given.size().z, &sides);
        self.squared = Some(if degrees.abs() < 1e-6 { self.given } else { Stand::of(after(&about_z(degrees), &turn), points) });
    }

    /// How it stands on `bed`: square to it, unless only the way it is drawn goes on it.
    fn on(&self, bed: &Bed) -> Stand {
        let square = self.squared.unwrap_or(self.given);
        if square.goes_on(bed) || !self.given.goes_on(bed) { square } else { self.given }
    }

    /// This piece turned a quarter, a half or neither so it lies as `other`
    /// does, where the two are as good as alike. A mirrored pair lies with the same end back.
    fn turned_like(&self, other: &Piece) -> Option<Stand> {
        let (mine, theirs) = (self.squared?, other.squared?);
        let same_mm = |a: f64, b: f64| (a - b).abs() <= (0.01 * a.max(b)).max(0.5);
        // An outer key and a middle one differ by a cut-out, and are laid as one row.
        if (self.volume_mm3 - other.volume_mm3).abs() > 0.1 * other.volume_mm3 {
            return None;
        }
        let size = theirs.size();
        // Along its length one end differs from the other; across it a mirrored twin's do too.
        let weights = if size.x > size.y { [1.0, 0.01] } else { [0.01, 1.0] };
        let heavy = theirs.heavy_side(other.middle);
        let turns = [mine, mine.quarter_turned(), mine.quarter_turned().quarter_turned().quarter_turned(), mine.quarter_turned().quarter_turned()];
        let off = |stand: &Stand| {
            let side = stand.heavy_side(self.middle);
            let miss: f64 = (0..2).map(|i| weights[i] * (side[i] - heavy[i]).powi(2)).sum();
            // Hundredths apart are the same: the least turn is kept.
            (miss * 100.0).round()
        };
        let fits = |stand: &&Stand| {
            let own = stand.size();
            same_mm(own.x, size.x) && same_mm(own.y, size.y) && same_mm(own.z, size.z)
        };
        turns.iter().filter(fits).min_by(|a, b| off(a).total_cmp(&off(b))).copied()
    }
}

impl Stand {
    fn of(turn: Matrix, points: &[[f64; 3]]) -> Self {
        let mut stand = Self { turn, min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };
        for point in points {
            let at = times(&turn, *point);
            for i in 0..3 {
                stand.min[i] = stand.min[i].min(at[i]);
                stand.max[i] = stand.max[i].max(at[i]);
            }
        }
        stand
    }

    fn size(&self) -> V3 {
        V3::new(self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2])
    }

    fn goes_on(&self, bed: &Bed) -> bool {
        measure::fits_bed(self.size(), bed).fits
    }

    /// From the middle of its box to its weight, across the bed.
    fn heavy_side(&self, middle: [f64; 3]) -> [f64; 2] {
        let at = times(&self.turn, middle);
        std::array::from_fn(|i| at[i] - (self.min[i] + self.max[i]) / 2.0)
    }

    /// Planes across its longest overrun that leave pieces the bed takes along
    /// it. A cut only ever makes a piece smaller, so the sizes hold unbuilt.
    fn cut_for(&self, bed: &Bed) -> Option<String> {
        let size = [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]];
        // The long side lies along the bed's long side, whichever way it is drawn.
        let (long, wide) = (bed.x.max(bed.y), bed.x.min(bed.y));
        let room = if size[0] >= size[1] { [long, wide, bed.z] } else { [wide, long, bed.z] };
        let axis = (0..3).max_by(|a, b| (size[*a] / room[*a]).total_cmp(&(size[*b] / room[*b])))?;
        // A cut that stands up on the bed can follow a seam; one lying on it cannot.
        let knob = if axis == 2 { None } else { offered_knob_mm(size[1 - axis]) };
        let count = (size[axis] / (room[axis] - 2.0 * GAP_MM - knob.unwrap_or(0.0))).ceil() as usize;
        // The bed's axis as the script knows it, which `splitAt` takes as `up`.
        let up = written(self.turn[axis]).replace('+', "");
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

    /// The same turned a quarter on the bed.
    fn quarter_turned(&self) -> Self {
        Self {
            turn: after(&QUARTER_TURN, &self.turn),
            min: [-self.max[1], self.min[0], self.min[2]],
            max: [-self.min[1], self.max[0], self.max[2]],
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

/// `first`, then `then`.
fn after(then: &Matrix, first: &Matrix) -> Matrix {
    std::array::from_fn(|row| std::array::from_fn(|col| (0..3).map(|k| then[row][k] * first[k][col]).sum()))
}

fn about_z(degrees: f64) -> Matrix {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [[cos, -sin, 0.0], [sin, cos, 0.0], [0.0, 0.0, 1.0]]
}

fn times(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|row| m[row][0] * v[0] + m[row][1] * v[1] + m[row][2] * v[2])
}

/// The shortest turn that takes `up` to +z.
fn standing(up: [f64; 3]) -> Matrix {
    let length = drawn::dot(up, up).sqrt();
    let [x, y, z] = up.map(|c| c / length);
    if z > 1.0 - 1e-12 {
        return AS_DRAWN;
    }
    if z < -1.0 + 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
    }
    let k = 1.0 / (1.0 + z);
    [[1.0 - k * x * x, -k * x * y, -x], [-k * x * y, 1.0 - k * y * y, -y], [x, y, z]]
}

fn corners(min: [f64; 3], max: [f64; 3]) -> [[f64; 3]; 8] {
    std::array::from_fn(|i| std::array::from_fn(|axis| if i >> axis & 1 == 0 { min[axis] } else { max[axis] }))
}

/// Whether a turned box is the turned body's own bounds, or only holds it.
fn square_to_an_axis(up: V3) -> bool {
    [up.x, up.y, up.z].iter().filter(|c| c.abs() > 1e-9).count() == 1
}

/// The pieces a printer would be given, in the script's order: each printed
/// body alone, but for bodies in one `printedTogether` and bodies printed in
/// place. Empty where nothing is printed.
pub fn pieces(doc: &Doc, s: &parcad_occt::Success, whole: &PartReport, reports: &[BodyReport], fits: &[BodyFit]) -> Vec<Piece> {
    let as_drawn = V3::new(0.0, 0.0, 1.0);
    let bed = &doc.brief.as_ref().and_then(|brief| brief.bed()).unwrap_or_else(usual_bed);
    let Some(declared) = doc.bodies().filter(|_| !reports.is_empty()) else {
        let [min, max, middle] = [whole.bounds.min, whole.bounds.max, whole.mass.centroid].map(|v| [v.x, v.y, v.z]);
        let mut part = Piece { middle, ..Piece::standing("part".into(), Vec::new(), as_drawn, &corners(min, max)) };
        let drawn = Drawn::of(s, &[]);
        let points = LazyCell::new(|| drawn.points());
        if !part.given.goes_on(bed) {
            part.set_square(&drawn, &points);
        }
        return vec![part.settled(&drawn, &points, None, bed)];
    };
    let printed: Vec<(&NamedBody, &BodyReport)> = declared
        .iter()
        .filter(|body| body.printed())
        .filter_map(|body| Some((body, reports.iter().find(|r| r.name == body.name && r.kind == "solid")?)))
        .collect();

    // Halves of one seam stand as close as a hinge printed in place, and are cut to print apart.
    let joined = doc.joined();
    let one_object = |a: &NamedBody, b: &NamedBody| a.printed_together.is_some() && a.printed_together == b.printed_together;
    let mut group: Vec<usize> = (0..printed.len()).collect();
    for i in 0..printed.len() {
        for j in 0..i {
            let ((a, at_a), (b, at_b)) = (printed[i], printed[j]);
            let halves = joined.iter().any(|j| j.bodies.contains(&a.name) && j.bodies.contains(&b.name));
            if one_object(a, b) || (!halves && a.printed_up.is_none() && b.printed_up.is_none() && printed_in_place(at_a, at_b, fits)) {
                let (from, to) = (group[i], group[j]);
                group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            }
        }
    }

    let mut order = group.clone();
    order.sort_unstable();
    order.dedup();
    let alone = order.len() == 1;
    let supports = doc.brief.as_ref().and_then(|brief| brief.supports).unwrap_or(false);
    order
        .into_iter()
        .map(|root| {
            let members: Vec<_> = printed.iter().zip(&group).filter(|(_, g)| **g == root).map(|(body, _)| *body).collect();
            let given = members[0].0.printed_up;
            let up = given.unwrap_or(as_drawn);
            let names: Vec<String> = members.iter().map(|(body, _)| body.name.clone()).collect();
            let name = members[0].0.printed_together.clone().unwrap_or_else(|| names.join(" + "));
            let drawn = Drawn::of(s, &names);
            // A part that is one piece as drawn is not moved where the bed takes it, and needs no point of its mesh.
            let points = LazyCell::new(|| drawn.points());
            let boxes: Vec<[f64; 3]> = members.iter().flat_map(|(_, report)| corners(report.bounds_min, report.bounds_max)).collect();
            let mut piece = Piece::standing(name, names.clone(), up, if square_to_an_axis(up) { &boxes } else { &points });
            piece.volume_mm3 = members.iter().filter_map(|(_, report)| report.volume_mm3).sum();
            piece.middle = std::array::from_fn(|i| members.iter().map(|(_, r)| r.centroid[i] * r.volume_mm3.unwrap_or(0.0)).sum::<f64>() / piece.volume_mm3.max(1e-9));
            if !alone || given.is_some() || !piece.given.goes_on(bed) {
                piece.set_square(&drawn, &points);
            }
            // Drawn as they print, and a way up of their own would take them apart.
            let in_place = members[1..].iter().any(|(body, _)| !one_object(members[0].0, body));
            // On supports, an edge the script gives is one it means.
            if in_place || (supports && given.is_some()) { piece } else { piece.settled(&drawn, &points, given, bed) }
        })
        .collect()
}

impl OnEdge {
    /// `None` for a piece that lies flat, or has no flat face it could lie on.
    fn of(piece: &Piece, drawn: &Drawn, points: &LazyCell<Vec<[f64; 3]>, impl FnOnce() -> Vec<[f64; 3]>>, given: Option<V3>, bed: &Bed) -> Option<Self> {
        if drawn.lies_flat(piece.given.turn[2], piece.given.min[2]) {
            return None;
        }
        let goes = |up: [f64; 3]| Stand::of(standing(up), points).goes_on(bed) || piece.stood(up, drawn, points).on(bed).goes_on(bed);
        let (on_the_bed, over_it): (Vec<Way>, Vec<Way>) = drawn.ways_up(points, piece.middle).into_iter().partition(|way| goes(way.up));
        // One too big for the bed any way up is laid all the same: that is said by itself.
        let lays = given.is_none() && (!on_the_bed.is_empty() || !piece.on(bed).goes_on(bed));
        let ways = if on_the_bed.is_empty() { over_it } else { on_the_bed };
        let laid = ways.first().copied().filter(|_| lays);
        (!ways.is_empty()).then(|| Self { given: given.map(|up| [up.x, up.y, up.z]), ways, laid })
    }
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
        let piece = self.pieces.iter().find(|piece| piece.bodies.is_empty() || piece.bodies.iter().any(|b| b == body))?;
        (piece.pose != UNMOVED).then_some(piece.pose)
    }

    /// What a file laid out this way says of itself; none where nothing moved
    /// and every piece lies flat.
    pub fn told(&self) -> Option<String> {
        let named = |some: &mut dyn Iterator<Item = &LaidPiece>| some.map(|p| format!("`{}`", p.name)).collect::<Vec<_>>().join(", ");
        let laid = |p: &LaidPiece| p.on_edge.as_ref().is_some_and(|edge| edge.laid.is_some());
        let turned = named(&mut self.pieces.iter().filter(|p| p.turned && !laid(p)));
        let flat = named(&mut self.pieces.iter().filter(|p| laid(p)));
        let on_edge = named(&mut self.pieces.iter().filter(|p| p.on_edge.is_some() && !laid(p)));
        let mut told = Vec::new();
        if self.pieces.iter().any(|p| p.pose != UNMOVED) {
            let turned = if turned.is_empty() { String::new() } else { format!(", {turned} turned the way up it prints") };
            told.push(format!("each piece stands on the bed by itself{turned}; where it stands is for the slicer to arrange"));
        }
        if !flat.is_empty() {
            told.push(format!("{flat} would stand on an edge as drawn and has no .printedUp(), so it lies on its largest flat side: print_check has the call that settles it"));
        }
        if !on_edge.is_empty() {
            told.push(format!("nothing flat of {on_edge} is on the bed: print_check has the .printedUp() that lays it flat"));
        }
        (!told.is_empty()).then(|| told.join(". "))
    }
}

/// Whether every piece goes on `bed`, each by itself, and which is the first that does not.
pub fn fit(pieces: &[Piece], bed: &Bed) -> BedFit {
    if let [piece] = pieces {
        let as_drawn = measure::fits_bed(piece.given.size(), bed);
        let turned_over = piece.given.turn != AS_DRAWN;
        // Where the bed takes it as drawn, `lay` does not move it.
        if as_drawn.fits && !turned_over {
            return as_drawn;
        }
        let only = measure::fits_bed(piece.on(bed).size(), bed);
        let lying = only.lying.map(|lying| match (turned_over, lying) {
            (true, "as drawn") => "the way up it prints",
            (true, lying) => lying,
            (false, _) => "turned square to the bed",
        });
        return BedFit { lying, ..only };
    }
    let each: Vec<(&Piece, BedFit)> = pieces.iter().map(|piece| (piece, measure::fits_bed(piece.on(bed).size(), bed))).collect();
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
pub fn lay(mut pieces: Vec<Piece>, stated: Option<Bed>) -> Option<PrintLayout> {
    if pieces.is_empty() {
        return None;
    }
    let is_stated = stated.is_some();
    let bed = &stated.unwrap_or_else(usual_bed);
    let laid = |piece: &Piece, stand: &Stand, pose| {
        let size = stand.size();
        let over_by = measure::fits_bed(size, bed).over_by;
        LaidPiece {
            name: piece.name.clone(),
            bodies: piece.bodies.clone(),
            size: [round_mm(size.x), round_mm(size.y), round_mm(size.z)],
            pose,
            turned: stand.turn[2] != AS_DRAWN[2],
            cut: over_by.as_ref().filter(|_| piece.bodies.len() < 2).and_then(|_| stand.cut_for(bed)),
            over_by,
            on_edge: piece.on_edge.clone(),
        }
    };
    let bed_out = LaidBed { name: bed.name.clone(), x: bed.x, y: bed.y, z: bed.z, stated: is_stated };

    if let Some(middle) = lying_already(&pieces, bed) {
        let pieces = pieces.iter().map(|piece| laid(piece, &piece.given, piece.given.moved([0.0; 3]))).collect();
        return Some(PrintLayout { bed: bed_out, beds: vec![middle], pieces });
    }

    turn_alike(&mut pieces);
    let stands: Vec<Stand> = pieces
        .iter()
        .map(|piece| {
            let stand = piece.on(bed);
            if measure::fits_bed(stand.size(), bed).lying == Some("turned 90°") { stand.quarter_turned() } else { stand }
        })
        .collect();
    let to_place: Vec<Arranged> = pieces
        .iter()
        .zip(&stands)
        .map(|(piece, stand)| {
            let size = stand.size();
            Arranged { size: [size.x, size.y, size.z], like: piece.like, alone: !measure::fits_bed(size, bed).fits }
        })
        .collect();
    let (count, places) = arrange(&to_place, bed);
    let across = (count as f64).sqrt().ceil() as usize;
    let beds: Vec<[f64; 3]> =
        (0..count).map(|n| [(n % across) as f64 * (bed.x + BEDS_APART_MM), -((n / across) as f64) * (bed.y + BEDS_APART_MM), 0.0]).collect();
    let pieces = pieces
        .iter()
        .zip(&stands)
        .zip(places)
        .map(|((piece, stand), (n, [x, y]))| laid(piece, stand, stand.standing_at([beds[n][0] + x, beds[n][1] + y, 0.0])))
        .collect();
    Some(PrintLayout { bed: bed_out, beds, pieces })
}

/// The middle of the bed under a part drawn as it prints: one piece, or pieces
/// side by side on one plane that go on the bed together. Nothing moves then.
fn lying_already(pieces: &[Piece], bed: &Bed) -> Option<[f64; 3]> {
    let needs_a_turn = |piece: &Piece| match measure::fits_bed(piece.given.size(), bed).lying {
        Some(lying) => piece.given.turn != AS_DRAWN || lying == "turned 90°",
        None => piece.on(bed).turn != AS_DRAWN,
    };
    if pieces.iter().any(needs_a_turn) {
        return None;
    }
    let floor = pieces[0].given.min[2];
    let min: [f64; 3] = std::array::from_fn(|i| pieces.iter().map(|p| p.given.min[i]).fold(f64::INFINITY, f64::min));
    let max: [f64; 3] = std::array::from_fn(|i| pieces.iter().map(|p| p.given.max[i]).fold(f64::NEG_INFINITY, f64::max));
    if pieces.len() > 1 {
        let apart = |a: &Piece, b: &Piece| (0..2).any(|i| a.given.max[i] <= b.given.min[i] || b.given.max[i] <= a.given.min[i]);
        let side_by_side = pieces.iter().enumerate().all(|(i, a)| pieces[..i].iter().all(|b| apart(a, b)));
        let together = V3::new(max[0] - min[0], max[1] - min[1], max[2] - min[2]);
        if !side_by_side || pieces.iter().any(|p| (p.given.min[2] - floor).abs() > ONE_PLANE_MM) || measure::fits_bed(together, bed).lying != Some("as drawn") {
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
pub(crate) mod tests {
    use super::*;

    /// A cube under each name, printed on its side, so that the bed turns every one.
    pub(crate) fn cubes(names: &[&str]) -> Vec<Piece> {
        names.iter().map(|name| piece(name, V3::new(1.0, 0.0, 0.0), [-5.0; 3], [5.0; 3])).collect()
    }

    fn piece(name: &str, up: V3, min: [f64; 3], max: [f64; 3]) -> Piece {
        Piece::standing(name.into(), vec![name.into()], up, &corners(min, max))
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
        let at = corners(min, max).map(|c| through(&laid.pose, c));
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
            let m = standing([up.x, up.y, up.z]);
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
        assert!(apart.pieces.iter().all(|p| p.pose == UNMOVED));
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
