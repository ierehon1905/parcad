//! A font file read into the glyph table `text()` lays out.
//!
//! The table is the shape `app/src/glyphs.ts` has, so the DSL takes a part's
//! own font exactly as it takes the built-in one: a string per glyph — its
//! advance, its thinnest stroke, and its contours with their nesting depth —
//! and kerning as classes. `app/fonts/glyph-table.ts` writes the built-in table
//! from Overpass at build time; this reads any TrueType or CFF font at run
//! time, measuring each stroke with the same disk, and a test holds the two to
//! the same bytes on Overpass.
//!
//! Each runner hands the DSL what this returns: the sandbox through
//! `readFont`, the window and ParCAD web through the host's `/api/font` route,
//! and `tools/run.ts` through the `parcad-font` binary.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// The font's own measures, in its units: what `FONT` is in `glyphs.ts`.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub name: String,
    pub version: String,
    pub units_per_em: u16,
    /// OS/2's capital height, or the top of `H` in a font that does not say.
    pub cap_height: i32,
    pub x_height: i32,
    pub ascender: i32,
    pub descender: i32,
    pub line_gap: i32,
}

/// The characters asked for, as `text()` reads them.
#[derive(Clone, Debug, Serialize)]
pub struct Table {
    pub font: Metrics,
    /// Characters the font has no glyph for, of those asked for.
    pub missing: String,
    /// Characters whose outlines cross each other or themselves, which no solid is built from.
    pub overlapping: String,
    /// One per glyph: `"<character>advance thinnestStroke|depth:contour|…"`.
    pub glyphs: Vec<String>,
    pub kerning: Kerning,
}

/// Kerning as classes: `pairs` is `"leftClass rightClass adjustment"`, comma-separated.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Kerning {
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub pairs: String,
}

/// A font's SHA-256, in hex: what a table is cached under and a read is recorded as.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The table for `characters`, read from scratch. [`Cache::table`] keeps each
/// glyph's measurement for the next call.
pub fn table(bytes: &[u8], characters: &str) -> Result<Table, String> {
    Cache::default().table(&digest(bytes), bytes, characters).map(|(table, _)| table)
}

/// How many fonts a cache keeps measured glyphs of.
const FONTS_KEPT: usize = 16;

/// Measured glyphs by font, keyed by the font's bytes, so a second call for
/// the same file measures nothing it measured before.
#[derive(Default)]
pub struct Cache {
    fonts: HashMap<String, HashMap<char, Option<Glyph>>>,
    order: VecDeque<String>,
}

#[derive(Clone)]
struct Glyph {
    /// The table line without its character.
    line: String,
    overlapping: bool,
    /// The work measuring it took, charged again on every read so a script's
    /// budget does not depend on what an earlier script measured.
    work: u64,
}

impl Cache {
    /// The table for `characters` of the font `bytes`, whose [`digest`] is
    /// `key`, and the work measuring them takes, counted the same whether or
    /// not this cache already held them.
    pub fn table(&mut self, key: &str, bytes: &[u8], characters: &str) -> Result<(Table, u64), String> {
        let face = Face::parse(bytes, 0).map_err(|e| {
            format!("is not a TrueType or OpenType font ({e}); give a .ttf or .otf file, not a web font (.woff, .woff2) or a collection's container")
        })?;
        let key = key.to_string();
        if !self.fonts.contains_key(&key) {
            if self.order.len() >= FONTS_KEPT {
                if let Some(oldest) = self.order.pop_front() {
                    self.fonts.remove(&oldest);
                }
            }
            self.order.push_back(key.clone());
        }
        let measured = self.fonts.entry(key).or_default();

        let cubic = face.tables().cff.is_some() || face.tables().cff2.is_some();
        let mut kept: Vec<(char, GlyphId)> = Vec::new();
        let mut missing = String::new();
        let mut overlapping = String::new();
        let mut glyphs = Vec::new();
        let mut work = 0;
        let mut seen = std::collections::HashSet::new();
        for ch in characters.chars().filter(|ch| seen.insert(*ch)) {
            let id = face.glyph_index(ch).filter(|id| id.0 != 0);
            let glyph = measured.entry(ch).or_insert_with(|| id.map(|id| measure(&face, id, cubic)));
            match (id, glyph) {
                (Some(id), Some(glyph)) => {
                    kept.push((ch, id));
                    work += glyph.work;
                    if glyph.overlapping {
                        overlapping.push(ch);
                    }
                    glyphs.push(format!("{ch}{}", glyph.line));
                }
                _ => missing.push(ch),
            }
        }
        let kerning = kerning(&face, &kept);
        work += (kept.len() * kept.len()) as u64;
        Ok((Table { font: metrics(&face), missing, overlapping, glyphs, kerning }, work))
    }
}

fn metrics(face: &Face) -> Metrics {
    let named = |id: u16| {
        face.names()
            .into_iter()
            .filter(|name| name.name_id == id && name.is_unicode())
            .find_map(|name| name.to_string())
            .unwrap_or_default()
    };
    let top_of = |ch: char| {
        face.glyph_index(ch).and_then(|id| face.glyph_bounding_box(id)).map(|bbox| i32::from(bbox.y_max))
    };
    let hhea = face.tables().hhea;
    let ascender = i32::from(hhea.ascender);
    let cap_height = face.capital_height().filter(|h| *h > 0).map(i32::from).or_else(|| top_of('H')).unwrap_or(ascender);
    Metrics {
        name: named(ttf_parser::name_id::FULL_NAME),
        version: named(ttf_parser::name_id::VERSION).split(';').next().unwrap_or_default().to_string(),
        units_per_em: face.units_per_em(),
        cap_height,
        x_height: face.x_height().filter(|h| *h > 0).map(i32::from).or_else(|| top_of('x')).unwrap_or(cap_height * 2 / 3),
        ascender,
        descender: i32::from(hhea.descender),
        line_gap: i32::from(hhea.line_gap),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    On,
    /// The control of a quadratic segment.
    Quad,
    /// One of a cubic segment's two controls.
    Cubic,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    x: f64,
    y: f64,
    kind: Kind,
}

type P = [f64; 2];

/// Contours as the table stores them, from the outline ttf-parser walks.
///
/// TrueType contours are rotated to start where `opentype.js` starts them —
/// at a contour's last point when that is on the curve — so a table read here
/// is the built-in one byte for byte; the outline is the same either way.
struct Contours {
    done: Vec<Vec<Point>>,
    current: Vec<Point>,
    /// The contour closed with a straight line back to its start, which only
    /// a TrueType contour that starts and ends on the curve does.
    closed_by_line: bool,
    truetype: bool,
}

impl Contours {
    fn same(a: &Point, x: f64, y: f64) -> bool {
        a.x == x && a.y == y
    }

    fn finish(&mut self) {
        let mut contour = std::mem::take(&mut self.current);
        if contour.is_empty() {
            return;
        }
        // The outline repeats the first point to close; the table closes implicitly.
        let last = contour[contour.len() - 1];
        let repeated = contour.len() > 1 && last.kind == Kind::On && Self::same(&contour[0], last.x, last.y);
        if repeated {
            contour.pop();
        }
        if self.truetype && repeated && self.closed_by_line && contour.len() > 1 {
            contour.rotate_right(1);
        }
        self.done.push(contour);
        self.closed_by_line = false;
    }
}

impl OutlineBuilder for Contours {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.current.push(Point { x: f64::from(x), y: f64::from(y), kind: Kind::On });
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = (f64::from(x), f64::from(y));
        let moved = self.current.last().is_none_or(|last| !Self::same(last, x, y));
        if moved {
            self.current.push(Point { x, y, kind: Kind::On });
        }
        self.closed_by_line = moved;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.current.push(Point { x: f64::from(x1), y: f64::from(y1), kind: Kind::Quad });
        self.current.push(Point { x: f64::from(x), y: f64::from(y), kind: Kind::On });
        self.closed_by_line = false;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.current.push(Point { x: f64::from(x1), y: f64::from(y1), kind: Kind::Cubic });
        self.current.push(Point { x: f64::from(x2), y: f64::from(y2), kind: Kind::Cubic });
        self.current.push(Point { x: f64::from(x), y: f64::from(y), kind: Kind::On });
        self.closed_by_line = false;
    }

    fn close(&mut self) {
        self.finish();
    }
}

fn outline(face: &Face, id: GlyphId, cubic: bool) -> Vec<Vec<Point>> {
    let mut contours = Contours { done: Vec::new(), current: Vec::new(), closed_by_line: false, truetype: !cubic };
    face.outline_glyph(id, &mut contours);
    contours.finish();
    contours
        .done
        .into_iter()
        .filter(|contour| contour.iter().filter(|p| p.kind == Kind::On).count() + contour.len() > 2)
        .collect()
}

fn measure(face: &Face, id: GlyphId, cubic: bool) -> Glyph {
    let shape = outline(face, id, cubic);
    let polys: Vec<Vec<P>> = shape.iter().map(|c| flatten(c, 16)).collect();
    let depth = depths(&polys);
    let mut work = 1;
    let overlapping = crosses(&polys);
    // A glyph whose outlines cross is refused whenever it is used, so its stroke is never read.
    let stroke = if shape.is_empty() || overlapping {
        0.0
    } else {
        let solid: Vec<bool> = depth.iter().map(|d| d % 2 == 0).collect();
        thinnest_stroke(&polys, &solid, &mut work)
    };
    let stroke = if stroke.is_finite() { (stroke + 0.5).floor() } else { 0.0 };
    // TrueType coordinates are whole units and the halves between them; CFF's may be fractions.
    let step = if cubic { 1000.0 } else { 2.0 };
    let encoded: Vec<String> = shape
        .iter()
        .zip(&depth)
        .map(|(contour, depth)| {
            let points: Vec<String> = contour
                .iter()
                .map(|p| {
                    let mark = match p.kind {
                        Kind::On => "",
                        Kind::Quad => "~",
                        Kind::Cubic => "^",
                    };
                    format!("{mark}{},{}", number(p.x, step), number(p.y, step))
                })
                .collect();
            format!("{depth}:{}", points.join(" "))
        })
        .collect();
    let advance = face.glyph_hor_advance(id).unwrap_or(0);
    let line = if encoded.is_empty() {
        format!("{advance} {stroke}")
    } else {
        format!("{advance} {stroke}|{}", encoded.join("|"))
    };
    Glyph { line, overlapping, work }
}

/// `n` to the nearest `1 / step`, as JavaScript's `String` writes a number.
fn number(n: f64, step: f64) -> String {
    let rounded = (n * step + 0.5).floor() / step;
    if rounded == 0.0 {
        "0".to_string()
    } else {
        format!("{rounded}")
    }
}

/// The contour flattened into a closed polyline, each curve in `steps` chords.
fn flatten(contour: &[Point], steps: usize) -> Vec<P> {
    let mut out = Vec::new();
    let n = contour.len();
    for i in 0..n {
        let p = contour[i];
        if p.kind != Kind::On {
            continue;
        }
        out.push([p.x, p.y]);
        let next = contour[(i + 1) % n];
        match next.kind {
            Kind::On => {}
            Kind::Quad => {
                let end = contour[(i + 2) % n];
                for s in 1..steps {
                    let t = s as f64 / steps as f64;
                    let u = 1.0 - t;
                    out.push([
                        u * u * p.x + 2.0 * u * t * next.x + t * t * end.x,
                        u * u * p.y + 2.0 * u * t * next.y + t * t * end.y,
                    ]);
                }
            }
            Kind::Cubic => {
                let c2 = contour[(i + 2) % n];
                let end = contour[(i + 3) % n];
                for s in 1..steps {
                    let t = s as f64 / steps as f64;
                    let u = 1.0 - t;
                    out.push([
                        u * u * u * p.x + 3.0 * u * u * t * next.x + 3.0 * u * t * t * c2.x + t * t * t * end.x,
                        u * u * u * p.y + 3.0 * u * u * t * next.y + 3.0 * u * t * t * c2.y + t * t * t * end.y,
                    ]);
                }
            }
        }
    }
    out
}

fn signed_area(poly: &[P]) -> f64 {
    let mut a = 0.0;
    for i in 0..poly.len() {
        let [x0, y0] = poly[i];
        let [x1, y1] = poly[(i + 1) % poly.len()];
        a += x0 * y1 - x1 * y0;
    }
    a / 2.0
}

fn inside(point: P, poly: &[P]) -> bool {
    let mut hit = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        if (yi > point[1]) != (yj > point[1]) && point[0] < ((xj - xi) * (point[1] - yi)) / (yj - yi) + xi {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// How many other contours enclose each one: even is material, odd is a hole.
fn depths(polys: &[Vec<P>]) -> Vec<usize> {
    polys
        .iter()
        .enumerate()
        .map(|(i, poly)| {
            // A point a hair inside the contour's own first chord, off every vertex.
            let (a, b) = (poly[0], poly[1 % poly.len()]);
            let probe = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            polys.iter().enumerate().filter(|(j, other)| *j != i && inside(probe, other)).count()
        })
        .collect()
}

/// Whether any two chords of the outline cross: two contours overlapping, or
/// one crossing itself, which nesting cannot read as material and hole.
fn crosses(polys: &[Vec<P>]) -> bool {
    let mut chords: Vec<(P, P)> = polys
        .iter()
        .flat_map(|poly| (0..poly.len()).map(move |i| (poly[i], poly[(i + 1) % poly.len()])))
        .collect();
    // Swept left to right: a chord is only compared with those that start before it ends.
    chords.sort_by(|p, q| p.0[0].min(p.1[0]).total_cmp(&q.0[0].min(q.1[0])));
    let side = |a: P, b: P, c: P| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    for (i, &(a, b)) in chords.iter().enumerate() {
        let right = a[0].max(b[0]);
        for &(c, d) in &chords[i + 1..] {
            if c[0].min(d[0]) > right {
                break;
            }
            if a[1].max(b[1]) < c[1].min(d[1]) || c[1].max(d[1]) < a[1].min(b[1]) {
                continue;
            }
            // Strictly on opposite sides, both ways: chords that only meet at an end do not cross.
            let (abc, abd) = (side(a, b, c), side(a, b, d));
            let (cda, cdb) = (side(c, d, a), side(c, d, b));
            if abc * abd < 0.0 && cda * cdb < 0.0 {
                return true;
            }
        }
    }
    false
}

struct Seg {
    a: P,
    b: P,
    n: P,
    corner_a: bool,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

impl Seg {
    fn box_distance_squared(&self, p: P) -> f64 {
        let gx = (self.min_x - p[0]).max(0.0).max(p[0] - self.max_x);
        let gy = (self.min_y - p[1]).max(0.0).max(p[1] - self.max_y);
        gx * gx + gy * gy
    }

    /// The least |q − p|² / (2 n·(q − p)) over points q of this segment with
    /// n·(q − p) > 0 — a quadratic over a linear function of where q is
    /// along it — and that q; the first of equal ones in the order tried.
    fn reach(&self, p: P, n: P) -> Option<(f64, P)> {
        let d = [self.b[0] - self.a[0], self.b[1] - self.a[1]];
        let w = [self.a[0] - p[0], self.a[1] - p[1]];
        let a = d[0] * d[0] + d[1] * d[1];
        let b = 2.0 * (w[0] * d[0] + w[1] * d[1]);
        let c = w[0] * w[0] + w[1] * w[1];
        let dn = n[0] * d[0] + n[1] * d[1];
        let e = n[0] * w[0] + n[1] * w[1];
        let mut candidates = [0.0, 1.0, f64::NAN, f64::NAN];
        // Where the derivative of (A t² + B t + C) / (D t + E) vanishes: A D t² + 2 A E t + (B E − D C) = 0.
        let qa = a * dn;
        let qb = 2.0 * a * e;
        let qc = b * e - dn * c;
        if qa.abs() > 1e-12 {
            let disc = qb * qb - 4.0 * qa * qc;
            if disc >= 0.0 {
                candidates[2] = (-qb + disc.sqrt()) / (2.0 * qa);
                candidates[3] = (-qb - disc.sqrt()) / (2.0 * qa);
            }
        } else if qb.abs() > 1e-12 {
            candidates[2] = -qc / qb;
        }
        let mut best: Option<(f64, P)> = None;
        for t in candidates {
            if !(t >= 0.0 && t <= 1.0) {
                continue;
            }
            let along = dn * t + e;
            if along <= 1e-9 {
                continue;
            }
            let r = (a * t * t + b * t + c) / (2.0 * along);
            if best.is_none_or(|(least, _)| r < least) {
                best = Some((r, [self.a[0] + t * d[0], self.a[1] + t * d[1]]));
            }
        }
        best
    }
}

/// The segments by square cell, so a disk's search reads the few near it
/// rather than every segment of a glyph drawn in ten thousand.
struct Grid {
    origin: P,
    cell: f64,
    columns: usize,
    rows: usize,
    cells: Vec<Vec<usize>>,
}

impl Grid {
    fn of(segs: &[Seg]) -> Grid {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for seg in segs {
            lo = [lo[0].min(seg.min_x), lo[1].min(seg.min_y)];
            hi = [hi[0].max(seg.max_x), hi[1].max(seg.max_y)];
        }
        let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0);
        // About one segment a cell along the outline.
        let side = (segs.len() as f64).sqrt().clamp(1.0, 256.0);
        let cell = extent / side;
        let columns = ((hi[0] - lo[0]) / cell).floor() as usize + 1;
        let rows = ((hi[1] - lo[1]) / cell).floor() as usize + 1;
        let mut grid = Grid { origin: lo, cell, columns, rows, cells: vec![Vec::new(); columns * rows] };
        for (index, seg) in segs.iter().enumerate() {
            let (c0, r0) = grid.at([seg.min_x, seg.min_y]);
            let (c1, r1) = grid.at([seg.max_x, seg.max_y]);
            for row in r0..=r1 {
                for column in c0..=c1 {
                    grid.cells[row * columns + column].push(index);
                }
            }
        }
        grid
    }

    fn at(&self, p: P) -> (usize, usize) {
        let column = ((p[0] - self.origin[0]) / self.cell).floor().clamp(0.0, (self.columns - 1) as f64) as usize;
        let row = ((p[1] - self.origin[1]) / self.cell).floor().clamp(0.0, (self.rows - 1) as f64) as usize;
        (column, row)
    }

    /// Some disk's radius at `p`, from the nearest cells that give one: at
    /// least the least, which bounds where the least can be.
    fn nearby_bound(&self, segs: &[Seg], p: P, n: P, work: &mut u64) -> Option<f64> {
        let (column, row) = self.at(p);
        let reach = self.columns.max(self.rows);
        for ring in 0..=reach {
            let mut bound: Option<f64> = None;
            let (c0, c1) = (column.saturating_sub(ring), (column + ring).min(self.columns - 1));
            let (r0, r1) = (row.saturating_sub(ring), (row + ring).min(self.rows - 1));
            for r in r0..=r1 {
                for c in c0..=c1 {
                    if r != r0 && r != r1 && c != c0 && c != c1 {
                        continue;
                    }
                    for &index in &self.cells[r * self.columns + c] {
                        *work += 1;
                        if let Some((radius, _)) = segs[index].reach(p, n) {
                            bound = Some(bound.map_or(radius, |b: f64| b.min(radius)));
                        }
                    }
                }
            }
            if bound.is_some() {
                return bound;
            }
        }
        None
    }

    /// Every segment whose cell lies within `distance` of `p`, in outline order.
    fn within(&self, p: P, distance: f64) -> Vec<usize> {
        let (c0, r0) = self.at([p[0] - distance, p[1] - distance]);
        let (c1, r1) = self.at([p[0] + distance, p[1] + distance]);
        let mut found: Vec<usize> = (r0..=r1)
            .flat_map(|row| (c0..=c1).map(move |column| row * self.columns + column))
            .flat_map(|cell| self.cells[cell].iter().copied())
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// The thinnest stroke of a glyph, in font units: the smallest disk, over
/// points sampled along the outline, that touches the outline at the point
/// and again on the far side of the stroke, the two sides facing each other.
/// A disk that reaches a corner on either side measures a junction, not a
/// stroke. A line-for-line port of `thinnestStroke` in app/fonts/glyph-table.ts.
fn thinnest_stroke(polys: &[Vec<P>], solid: &[bool], work: &mut u64) -> f64 {
    let corner_cos = (25.0 * std::f64::consts::PI / 180.0).cos();
    let mut segs: Vec<Seg> = Vec::new();
    for (k, poly) in polys.iter().enumerate() {
        // Material is left of an anticlockwise solid contour and right of an anticlockwise hole.
        let ccw = signed_area(poly) > 0.0;
        let left = ccw == solid[k];
        let m = poly.len();
        let direction = |i: usize| -> P {
            let a = poly[i % m];
            let b = poly[(i + 1) % m];
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let len = if len == 0.0 { 1.0 } else { len };
            [(b[0] - a[0]) / len, (b[1] - a[1]) / len]
        };
        let corner = |i: usize| {
            let before = direction((i + m - 1) % m);
            let after = direction(i);
            before[0] * after[0] + before[1] * after[1] < corner_cos
        };
        for i in 0..m {
            let a = poly[i];
            let b = poly[(i + 1) % m];
            let [dx, dy] = direction(i);
            if a[0] == b[0] && a[1] == b[1] {
                continue;
            }
            segs.push(Seg {
                a,
                b,
                n: if left { [-dy, dx] } else { [dy, -dx] },
                corner_a: corner(i),
                min_x: a[0].min(b[0]),
                max_x: a[0].max(b[0]),
                min_y: a[1].min(b[1]),
                max_y: a[1].max(b[1]),
            });
        }
    }
    let corners: Vec<P> = segs.iter().filter(|seg| seg.corner_a).map(|seg| seg.a).collect();
    let near_corner = |point: P, within: f64| corners.iter().any(|c| (c[0] - point[0]).hypot(c[1] - point[1]) < within);
    let grid = Grid::of(&segs);
    // The largest disk tangent at `p` on the material side, `n` pointing in,
    // that holds no point of the outline: the least over every segment, the
    // first in outline order on a tie, as the JavaScript scans them. The grid
    // only skips segments too far to be that least.
    let touching = |p: P, n: P, work: &mut u64| -> Option<(f64, P, usize)> {
        let bound = grid.nearby_bound(&segs, p, n, work)?;
        let mut best: Option<(f64, P, usize)> = None;
        for index in grid.within(p, 2.0 * bound * (1.0 + 1e-9) + 1e-9) {
            let seg = &segs[index];
            // r ≥ |q − p| / 2, so a segment whose box is 2r away cannot beat the best so far.
            if let Some((r, _, _)) = best {
                if seg.box_distance_squared(p) >= 4.0 * r * r {
                    continue;
                }
            }
            *work += 1;
            if let Some((r, q)) = seg.reach(p, n) {
                if best.is_none_or(|(least, _, _)| r < least) {
                    best = Some((r, q, index));
                }
            }
        }
        best
    };
    let mut thinnest = f64::INFINITY;
    for seg in &segs {
        let length = (seg.b[0] - seg.a[0]).hypot(seg.b[1] - seg.a[1]);
        let samples = (length / 16.0).ceil().max(1.0) as usize;
        for s in 0..samples {
            let f = (s as f64 + 0.5) / samples as f64;
            let p = [seg.a[0] + f * (seg.b[0] - seg.a[0]), seg.a[1] + f * (seg.b[1] - seg.a[1])];
            let Some((r, q, other)) = touching(p, seg.n, work) else { continue };
            if near_corner(p, r) || near_corner(q, r) {
                continue;
            }
            let facing = segs[other].n[0] * seg.n[0] + segs[other].n[1] * seg.n[1];
            // Within 25° of facing each other: two sides of one stroke, not the two sides of a corner.
            if facing < -corner_cos {
                thinnest = thinnest.min(2.0 * r);
            }
        }
    }
    thinnest
}

/// The horizontal kerning between two glyphs, read as `opentype.js` reads it:
/// GPOS pair adjustments under `kern` for the default script, else the `kern` table.
fn pair_kerning(face: &Face, lookups: &[ttf_parser::opentype_layout::Lookup], left: GlyphId, right: GlyphId) -> i32 {
    use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
    if face.tables().gpos.is_some() {
        for lookup in lookups {
            for subtable in lookup.subtables.into_iter::<PositioningSubtable>() {
                let PositioningSubtable::Pair(pair) = subtable else { continue };
                let Some(index) = pair.coverage().get(left) else { continue };
                match pair {
                    PairAdjustment::Format1 { sets, .. } => {
                        if let Some((first, _)) = sets.get(index).and_then(|set| set.get(right)) {
                            return i32::from(first.x_advance);
                        }
                    }
                    PairAdjustment::Format2 { classes, matrix, .. } => {
                        return matrix
                            .get((classes.0.get(left), classes.1.get(right)))
                            .map_or(0, |(first, _)| i32::from(first.x_advance));
                    }
                }
            }
        }
        return 0;
    }
    face.tables()
        .kern
        .and_then(|kern| {
            kern.subtables
                .into_iter()
                .filter(|s| s.horizontal && !s.variable && !s.has_cross_stream)
                .find_map(|s| s.glyphs_kerning(left, right))
        })
        .map_or(0, i32::from)
}

/// The `kern` feature's pair-adjustment lookups for the script `opentype.js` defaults to.
fn kerning_lookups<'a>(face: &Face<'a>) -> Vec<ttf_parser::opentype_layout::Lookup<'a>> {
    let Some(gpos) = face.tables().gpos else { return Vec::new() };
    let script = gpos
        .scripts
        .find(ttf_parser::Tag::from_bytes(b"DFLT"))
        .or_else(|| gpos.scripts.find(ttf_parser::Tag::from_bytes(b"latn")));
    let Some(language) = script.and_then(|s| s.default_language) else { return Vec::new() };
    let kern = ttf_parser::Tag::from_bytes(b"kern");
    language
        .feature_indices
        .into_iter()
        .filter_map(|index| gpos.features.get(index))
        .filter(|feature| feature.tag == kern)
        .take(1)
        .flat_map(|feature| feature.lookup_indices.into_iter())
        .filter_map(|index| gpos.lookups.get(index))
        .collect()
}

/// Characters with the same row (as a left neighbour) share a left class, and
/// with the same column a right class; one value per pair of classes that kern.
fn kerning(face: &Face, kept: &[(char, GlyphId)]) -> Kerning {
    let lookups = kerning_lookups(face);
    struct Left {
        chars: String,
        row: Vec<i32>,
    }
    let mut lefts: Vec<Left> = Vec::new();
    let mut by_row: HashMap<Vec<i32>, usize> = HashMap::new();
    for &(ch, left) in kept {
        let row: Vec<i32> = kept.iter().map(|&(_, right)| pair_kerning(face, &lookups, left, right)).collect();
        if row.iter().all(|k| *k == 0) {
            continue;
        }
        match by_row.get(&row) {
            Some(&at) => lefts[at].chars.push(ch),
            None => {
                by_row.insert(row.clone(), lefts.len());
                lefts.push(Left { chars: ch.to_string(), row });
            }
        }
    }
    struct Right {
        chars: String,
        column: Vec<i32>,
    }
    let mut rights: Vec<Right> = Vec::new();
    let mut by_column: HashMap<Vec<i32>, usize> = HashMap::new();
    for (j, &(ch, _)) in kept.iter().enumerate() {
        let column: Vec<i32> = lefts.iter().map(|l| l.row[j]).collect();
        if column.iter().all(|k| *k == 0) {
            continue;
        }
        match by_column.get(&column) {
            Some(&at) => rights[at].chars.push(ch),
            None => {
                by_column.insert(column.clone(), rights.len());
                rights.push(Right { chars: ch.to_string(), column });
            }
        }
    }
    let mut values = Vec::new();
    for i in 0..lefts.len() {
        for (j, r) in rights.iter().enumerate() {
            if r.column[i] != 0 {
                values.push(format!("{i} {j} {}", r.column[i]));
            }
        }
    }
    Kerning {
        left: lefts.into_iter().map(|l| l.chars).collect(),
        right: rights.into_iter().map(|r| r.chars).collect(),
        pairs: values.join(","),
    }
}
