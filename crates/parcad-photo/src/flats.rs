//! The faces of a print that lie flat, and how far into each a point is: a printer first follows the
//! outline of such a face and of every hole in it, then fills what is left with straight lines.

use crate::edges::Ordered;
use crate::layers::{self, Side, LINE_WIDE_MM};
use crate::{Body, Layers};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// Lines along the outline before the filling starts: what slicers are set to unless somebody changes it.
pub const OUTLINES: usize = 2;
/// Three texels a line: a distance is even between them, so a line's edge lands where it should.
const TEXEL_MM: f32 = LINE_WIDE_MM / 3.0;
const MOST_ACROSS: f32 = 2048.0;
/// Corners closer than this are one: faces that meet share an edge without sharing its corners.
const WELD_MM: f32 = 1e-3;

/// One flat face, or several that run into each other, laid out in the bed's own plane.
pub struct Flat {
    pub least: Vec2,
    pub texel: f32,
    pub width: usize,
    pub height: usize,
    /// From the middle of each texel to the nearest edge; no further than the outlines reach.
    pub inside: Vec<f32>,
}

impl Flat {
    pub fn most(&self) -> Vec2 {
        self.least + Vec2::new(self.width as f32, self.height as f32) * self.texel
    }

    /// How far `at` is from the edge, and the way that grows.
    pub fn inside_at(&self, at: Vec2) -> (f32, Vec2) {
        let place = ((at - self.least) / self.texel - 0.5).clamp(Vec2::ZERO, Vec2::new(self.width as f32 - 1.001, self.height as f32 - 1.001));
        let (i, j) = (place.x as usize, place.y as usize);
        let (u, v) = (place.x.fract(), place.y.fract());
        let corner = |di: usize, dj: usize| self.inside[(j + dj) * self.width + i + di];
        let (a, b, c, d) = (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1));
        let grows = Vec2::new((b - a) * (1.0 - v) + (d - c) * v, (c - a) * (1.0 - u) + (d - b) * u);
        ((a * (1.0 - u) + b * u) * (1.0 - v) + (c * (1.0 - u) + d * u) * v, grows.normalize_or_zero())
    }

    /// The normal's tilt at `at`, and how much of the gloss shows there: along the outline first, then `filling` across the rest.
    pub fn bead_at(&self, at: Vec2, filling: Vec2, beads: &[Vec2]) -> (Vec2, f32) {
        let (far, grows) = self.inside_at(at);
        let (way, along) = if far < OUTLINES as f32 * LINE_WIDE_MM { (grows, far) } else { (filling, at.dot(filling)) };
        let bead = layers::row(beads, along / LINE_WIDE_MM);
        (way * bead.x, bead.y)
    }
}

/// The flats of a body, and which of them each triangle belongs to.
pub fn of(body: &Body, laid: &Layers) -> (Vec<Flat>, Vec<Option<usize>>) {
    let at = |i: u32| Vec3::from_slice(&body.positions[3 * i as usize..][..3]);
    let up = Vec3::from(laid.up);
    let mut welded: HashMap<[i32; 3], u32> = HashMap::new();
    let mut weld = |p: Vec3| {
        let next = welded.len() as u32;
        *welded.entry((p / WELD_MM).round().as_ivec3().to_array()).or_insert(next)
    };

    let triangles: Vec<([Vec3; 3], [u32; 3], Side)> = body
        .indices
        .chunks_exact(3)
        .map(|t| {
            let corners = [at(t[0]), at(t[1]), at(t[2])];
            let facing = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero();
            (corners, corners.map(&mut weld), Side::of(facing, up))
        })
        .collect();

    let mut edges: Ordered<(u32, u32, Side), Vec<(usize, usize)>> = Ordered::default();
    for (t, (_, names, side)) in triangles.iter().enumerate().filter(|(_, (_, _, side))| *side != Side::Wall) {
        for k in 0..3 {
            let (a, b) = (names[k], names[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b), *side)).or_default().push((t, k));
        }
    }
    let mut leader: Vec<usize> = (0..triangles.len()).collect();
    for sharing in edges.values() {
        for &(t, _) in &sharing[1..] {
            let (one, other) = (lead(&mut leader, sharing[0].0), lead(&mut leader, t));
            leader[one] = other;
        }
    }

    let (x, y) = laid.plane();
    let flatten = |p: Vec3| Vec2::new(p.dot(x), p.dot(y));
    let mut numbered: HashMap<usize, usize> = HashMap::new();
    let mut extents: Vec<(Vec2, Vec2)> = Vec::new();
    let mut belongs = vec![None; triangles.len()];
    for (t, (corners, _, side)) in triangles.iter().enumerate() {
        if *side == Side::Wall {
            continue;
        }
        let flat = *numbered.entry(lead(&mut leader, t)).or_insert_with(|| {
            extents.push((Vec2::MAX, Vec2::MIN));
            extents.len() - 1
        });
        belongs[t] = Some(flat);
        for corner in corners.map(flatten) {
            extents[flat] = (extents[flat].0.min(corner), extents[flat].1.max(corner));
        }
    }
    let mut outlines: Vec<Vec<(Vec2, Vec2)>> = vec![Vec::new(); extents.len()];
    for sharing in edges.values().filter(|sharing| sharing.len() == 1) {
        let (t, k) = sharing[0];
        let corners = &triangles[t].0;
        if let Some(flat) = belongs[t] {
            outlines[flat].push((flatten(corners[k]), flatten(corners[(k + 1) % 3])));
        }
    }
    (extents.into_iter().zip(&outlines).map(|(extent, outline)| measured(extent, outline)).collect(), belongs)
}

fn lead(leader: &mut [usize], mut t: usize) -> usize {
    while leader[t] != t {
        leader[t] = leader[leader[t]];
        t = leader[t];
    }
    t
}

fn measured((least, most): (Vec2, Vec2), outline: &[(Vec2, Vec2)]) -> Flat {
    let texel = TEXEL_MM.max((most - least).max_element() / MOST_ACROSS);
    let size = ((most - least) / texel).ceil().max(Vec2::splat(2.0));
    let (width, height) = (size.x as usize, size.y as usize);
    let reach = OUTLINES as f32 * LINE_WIDE_MM + 2.0 * texel;
    let mut inside = vec![reach; width * height];
    for &(a, b) in outline {
        let along = b - a;
        let long = along.length_squared().max(1e-12);
        let first = ((a.min(b) - reach - least) / texel).floor().max(Vec2::ZERO);
        let last = ((a.max(b) + reach - least) / texel).ceil().min(size);
        for j in first.y as usize..last.y as usize {
            for i in first.x as usize..last.x as usize {
                let p = least + (Vec2::new(i as f32, j as f32) + 0.5) * texel;
                let nearest = a + along * ((p - a).dot(along) / long).clamp(0.0, 1.0);
                let far = &mut inside[j * width + i];
                *far = far.min(p.distance(nearest));
            }
        }
    }
    Flat { least, texel, width, height, inside }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 mm square plate 1 mm thick in two triangles a face, every face with corners of its own.
    fn plate() -> Body {
        let mut body = Body::default();
        let mut face = |corners: [[f32; 3]; 4]| {
            let first = body.positions.len() as u32 / 3;
            body.positions.extend(corners.as_flattened());
            body.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        };
        face([[0.0, 0.0, 1.0], [10.0, 0.0, 1.0], [10.0, 10.0, 1.0], [0.0, 10.0, 1.0]]);
        face([[0.0, 10.0, 0.0], [10.0, 10.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
        face([[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 1.0], [0.0, 0.0, 1.0]]);
        body
    }

    #[test]
    fn the_outline_is_the_edge_of_the_face_and_not_of_its_triangles() {
        let laid = Layers { up: [0.0, 0.0, 1.0], bed_mm: 0.0, height_mm: 0.2 };
        let (flats, belongs) = of(&plate(), &laid);
        assert_eq!(flats.len(), 2, "a top and an underside");
        assert_eq!(belongs[0], belongs[1]);
        assert_ne!(belongs[0], belongs[2]);
        assert_eq!(belongs[4], None, "a wall shows its layers");
        let top = &flats[belongs[0].unwrap()];
        let (near, way) = top.inside_at(Vec2::new(0.5, 5.0));
        assert!((near - 0.5).abs() < 0.02 && way.x > 0.99, "{near} {way}");
        let (middle, _) = top.inside_at(Vec2::new(5.0, 5.0));
        assert!(middle > OUTLINES as f32 * LINE_WIDE_MM, "the diagonal two triangles share is no edge: {middle}");
    }
}
