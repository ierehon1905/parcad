//! A nozzle leaves no sharp edge. Beside each one the surface is cut along a narrow strip, and across
//! that strip its normals turn halfway to the face on the other side: the light rolls over the edge,
//! while the outline stays as designed.

use crate::Body;
use glam::Vec3;
use std::collections::hash_map::{DefaultHasher, HashMap};
use std::hash::BuildHasherDefault;

/// Gone through in the same order every time: a photo asked for again is the same to the byte, so a page keeps the pieces it has.
pub(crate) type Ordered<K, V> = HashMap<K, V, BuildHasherDefault<DefaultHasher>>;

/// How far from the edge the rounding starts: about the half of an extruded line that has nothing beside it.
pub const ROUND_MM: f32 = 0.3;
/// Faces that meet at less than 30° are one surface to a nozzle.
const ONE_SURFACE: f32 = 0.866;
const WELD_MM: f32 = 1e-3;

/// One side of a sharp edge.
struct Strip {
    a: Vec3,
    b: Vec3,
    /// In the face, away from the edge.
    inward: Vec3,
    /// The way the face on the other side looks.
    other: Vec3,
}

impl Strip {
    /// Along the face from the edge's line, and to the edge itself.
    fn reach(&self, p: Vec3) -> (f32, f32) {
        let along = self.b - self.a;
        let nearest = self.a + along * ((p - self.a).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
        ((p - self.a).dot(self.inward), p.distance(nearest))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Corner {
    pub at: Vec3,
    pub normal: Vec3,
}

/// The body with its sharp outer edges softened, and which triangle each of its own came from.
pub fn rounded(body: &Body) -> (Body, Vec<usize>) {
    let at = |values: &[f32], i: u32| Vec3::from_slice(&values[3 * i as usize..][..3]);
    let triangles: Vec<[Corner; 3]> =
        body.indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]].map(|i| Corner { at: at(&body.positions, i), normal: at(&body.normals, i) })).collect();
    let strips = strips(&triangles);

    let mut out = Body { name: body.name.clone(), finish: body.finish, layers: body.layers, ..Body::default() };
    let mut from = Vec::with_capacity(triangles.len());
    for (t, corners) in triangles.iter().enumerate() {
        let (least, most) = extent(&corners.map(|c| c.at));
        let near: Vec<&Strip> = strips.of(t).near(least - ROUND_MM, most + ROUND_MM);
        let mut pieces = vec![corners.to_vec()];
        for strip in &near {
            pieces = pieces.into_iter().flat_map(|piece| cut(piece, strip)).collect();
        }
        for piece in pieces {
            let first = out.positions.len() as u32 / 3;
            for corner in &piece {
                out.positions.extend(corner.at.to_array());
                out.normals.extend(turned(corner, &near).to_array());
            }
            for k in 1..piece.len() as u32 - 1 {
                out.indices.extend([first, first + k, first + k + 1]);
                from.push(t);
            }
        }
    }
    (out, from)
}

/// The piece in two where the strip ends, or whole where it does not reach.
fn cut(piece: Vec<Corner>, strip: &Strip) -> Vec<Vec<Corner>> {
    let past: Vec<f32> = piece.iter().map(|c| strip.reach(c.at).0 - ROUND_MM).collect();
    let slack = ROUND_MM * 0.02;
    let (nearest, furthest) = past.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    if nearest > -slack || furthest < slack {
        return vec![piece];
    }
    let along = (strip.b - strip.a).normalize_or_zero();
    let (first, last) = piece.iter().zip(&past).filter(|(_, &p)| p < slack).fold((f32::MAX, f32::MIN), |(lo, hi), (c, _)| {
        let s = (c.at - strip.a).dot(along);
        (lo.min(s), hi.max(s))
    });
    if last < -ROUND_MM || first > strip.a.distance(strip.b) + ROUND_MM {
        return vec![piece];
    }
    divide(&piece, &past).into_iter().filter(|part| part.len() >= 3).collect()
}

/// A flat piece in two along the line where `past`, a value at each corner, is nothing.
pub(crate) fn divide(piece: &[Corner], past: &[f32]) -> [Vec<Corner>; 2] {
    let (mut inside, mut beyond) = (Vec::new(), Vec::new());
    for k in 0..piece.len() {
        let next = (k + 1) % piece.len();
        let (here, there) = (piece[k], piece[next]);
        if past[k] <= 0.0 {
            inside.push(here);
        }
        if past[k] >= 0.0 {
            beyond.push(here);
        }
        if past[k] * past[next] < 0.0 {
            let share = past[k] / (past[k] - past[next]);
            let between = Corner { at: here.at.lerp(there.at, share), normal: here.normal.lerp(there.normal, share) };
            inside.push(between);
            beyond.push(between);
        }
    }
    [inside, beyond]
}

/// Halfway to the other face on the edge, not at all where the strip ends.
fn turned(corner: &Corner, near: &[&Strip]) -> Vec3 {
    let mut by: Vec<(f32, Vec3)> = near.iter().map(|s| (s.reach(corner.at).1, s.other)).filter(|(far, _)| *far < ROUND_MM * 0.98).collect();
    by.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut met: Vec<Vec3> = Vec::new();
    let mut normal = corner.normal;
    for (far, other) in by {
        // The next length of the same edge has turned it already.
        if met.iter().all(|done| done.dot(other) < ONE_SURFACE) {
            normal += other * (1.0 - far / ROUND_MM);
            met.push(other);
        }
    }
    normal.normalize_or(corner.normal)
}

/// Each smooth stretch of surface with the strips along its own edges.
struct Strips {
    stretch: Vec<usize>,
    along: HashMap<usize, Sorted>,
    none: Sorted,
}

impl Strips {
    fn of(&self, triangle: usize) -> &Sorted {
        self.along.get(&self.stretch[triangle]).unwrap_or(&self.none)
    }
}

/// By where they start along the stretch's longest side.
#[derive(Default)]
struct Sorted {
    axis: usize,
    longest: f32,
    strips: Vec<(f32, Strip)>,
}

impl Sorted {
    fn new(strips: Vec<Strip>) -> Sorted {
        let ends: Vec<Vec3> = strips.iter().flat_map(|s| [s.a, s.b]).collect();
        let (least, most) = extent(&ends);
        let axis = (most - least).max_position();
        let mut strips: Vec<_> = strips.into_iter().map(|s| (s.a[axis].min(s.b[axis]), s)).collect();
        strips.sort_by(|a, b| a.0.total_cmp(&b.0));
        let longest = strips.iter().map(|(_, s)| (s.a[axis] - s.b[axis]).abs()).fold(0.0, f32::max);
        Sorted { axis, longest, strips }
    }

    fn near(&self, least: Vec3, most: Vec3) -> Vec<&Strip> {
        let first = self.strips.partition_point(|(starts, _)| *starts < least[self.axis] - self.longest);
        self.strips[first..]
            .iter()
            .take_while(|(starts, _)| *starts <= most[self.axis])
            .map(|(_, strip)| strip)
            .filter(|s| s.a.min(s.b).cmple(most).all() && s.a.max(s.b).cmpge(least).all())
            .collect()
    }
}

fn extent(points: &[Vec3]) -> (Vec3, Vec3) {
    points.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

fn strips(triangles: &[[Corner; 3]]) -> Strips {
    let mut welded: HashMap<[i32; 3], u32> = HashMap::new();
    let mut weld = |p: Vec3| {
        let next = welded.len() as u32;
        *welded.entry((p / WELD_MM).round().as_ivec3().to_array()).or_insert(next)
    };
    let names: Vec<[u32; 3]> = triangles.iter().map(|t| t.map(|c| weld(c.at))).collect();
    let facing: Vec<Vec3> = triangles.iter().map(|[a, b, c]| (b.at - a.at).cross(c.at - a.at).normalize_or_zero()).collect();
    let mut edges: Ordered<(u32, u32), Vec<(usize, usize)>> = Ordered::default();
    for (t, names) in names.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (names[k], names[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push((t, k));
        }
    }

    let mut leader: Vec<usize> = (0..triangles.len()).collect();
    let mut sharp = Vec::new();
    for sharing in edges.values() {
        let &[(one, k), (other, j)] = &sharing[..] else { continue };
        if facing[one].dot(facing[other]) >= ONE_SURFACE {
            let (a, b) = (lead(&mut leader, one), lead(&mut leader, other));
            leader[a] = b;
            continue;
        }
        let on_edge = triangles[one][k].at;
        let outer = facing[one].dot(triangles[other][(j + 2) % 3].at - on_edge) < 0.0;
        if outer && facing[one] != Vec3::ZERO && facing[other] != Vec3::ZERO {
            sharp.push([(one, k, other), (other, j, one)]);
        }
    }
    let mut along: HashMap<usize, Vec<Strip>> = HashMap::new();
    for (own, k, other) in sharp.into_iter().flatten() {
        let (a, b) = (triangles[own][k].at, triangles[own][(k + 1) % 3].at);
        along.entry(lead(&mut leader, own)).or_default().push(Strip {
            a,
            b,
            inward: facing[own].cross(b - a).normalize_or_zero(),
            other: facing[other],
        });
    }
    Strips {
        stretch: (0..triangles.len()).map(|t| lead(&mut leader, t)).collect(),
        along: along.into_iter().map(|(stretch, strips)| (stretch, Sorted::new(strips))).collect(),
        none: Sorted::default(),
    }
}

fn lead(leader: &mut [usize], mut t: usize) -> usize {
    while leader[t] != t {
        leader[t] = leader[leader[t]];
        t = leader[t];
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(side: f32) -> Body {
        let mut body = Body::default();
        for (n, u) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X), (Vec3::NEG_X, Vec3::Z), (Vec3::NEG_Y, Vec3::X), (Vec3::NEG_Z, Vec3::Y)] {
            let v = n.cross(u);
            let first = body.positions.len() as u32 / 3;
            for (s, t) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                body.positions.extend(((n + u * s + v * t) * side / 2.0).to_array());
                body.normals.extend(n.to_array());
            }
            body.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        }
        body
    }

    fn area_and_volume(body: &Body) -> (f32, f32) {
        let at = |i: u32| Vec3::from_slice(&body.positions[3 * i as usize..][..3]);
        body.indices.chunks_exact(3).fold((0.0, 0.0), |(area, volume), t| {
            let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
            (area + (b - a).cross(c - a).length() / 2.0, volume + a.dot(b.cross(c)) / 6.0)
        })
    }

    #[test]
    fn the_shape_stays_and_only_the_light_turns() {
        let (soft, from) = rounded(&cube(10.0));
        let (area, volume) = area_and_volume(&soft);
        assert!((area - 600.0).abs() < 0.01 && (volume - 1000.0).abs() < 0.05, "{area} {volume}");
        assert_eq!(from.len() * 3, soft.indices.len());
        for (p, n) in soft.positions.chunks_exact(3).zip(soft.normals.chunks_exact(3)) {
            let (p, n) = (Vec3::from_slice(p), Vec3::from_slice(n));
            let faces = p.abs().to_array().iter().filter(|c| **c > 5.0 - 1e-3).count();
            let way = Vec3::from(p.to_array().map(|c| if c.abs() > 5.0 - 1e-3 { c.signum() } else { 0.0 })).normalize();
            let inner = p.abs().to_array().iter().filter(|c| **c > 5.0 - ROUND_MM * 0.97).count();
            // On a face well inside, straight out; on an edge or a corner, between the faces that meet there.
            if faces > 1 || inner == 1 {
                assert!(n.dot(way) > 0.99, "{p} {n}");
            }
        }
    }

    #[test]
    fn the_same_body_is_cut_the_same_way_every_time() {
        let cut = || (0..8).map(|i| rounded(&cube(4.0 + i as f32)).0).map(|b| (b.positions, b.normals, b.indices)).collect::<Vec<_>>();
        assert!(cut() == cut());
    }

    #[test]
    fn an_inner_corner_is_left_alone() {
        let mut hollow = cube(10.0);
        hollow.indices.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
        hollow.normals.iter_mut().for_each(|n| *n = -*n);
        let (same, from) = rounded(&hollow);
        assert_eq!(from.len(), 12);
        assert!(same.normals.chunks_exact(3).all(|n| n.iter().filter(|c| c.abs() > 1e-6).count() == 1));
    }
}
