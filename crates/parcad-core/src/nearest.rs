//! How far a point is from the part, off the triangles drawn for it.

use crate::graph::V3;
use crate::measure::Aabb;
use crate::render::Surface;
use nalgebra::Vector3;

/// The face nearest `at` and how far off it is.
pub fn nearest_face(surface: &Surface, at: V3) -> Option<(u32, f64)> {
    let at = Vector3::new(at.x, at.y, at.z);
    surface
        .indices
        .chunks_exact(3)
        .zip(surface.faces)
        .map(|(t, face)| (*face, off_triangle(at, corner(surface, t[0]), corner(surface, t[1]), corner(surface, t[2]))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// How far `at` is from the part, 0 where its faces are not numbered.
pub(crate) fn nearest_off(surface: &Surface, at: V3) -> f64 {
    nearest_face(surface, at).map_or(0.0, |(_, off)| off)
}

pub(crate) fn holds(bounds: Aabb, at: V3) -> bool {
    let within = |v: f64, low: f64, high: f64| (low..=high).contains(&v);
    within(at.x, bounds.min.x, bounds.max.x) && within(at.y, bounds.min.y, bounds.max.y) && within(at.z, bounds.min.z, bounds.max.z)
}

/// How far `at` is from the nearest of `faces`.
pub fn off_faces(surface: &Surface, at: V3, faces: &[u32]) -> f64 {
    let at = Vector3::new(at.x, at.y, at.z);
    let theirs = surface.indices.chunks_exact(3).zip(surface.faces).filter(|(_, face)| faces.contains(face));
    theirs.map(|(t, _)| off_triangle(at, corner(surface, t[0]), corner(surface, t[1]), corner(surface, t[2]))).fold(f64::INFINITY, f64::min)
}

pub(crate) fn corner(surface: &Surface, i: u32) -> Vector3<f64> {
    Vector3::from([0, 1, 2].map(|k| surface.positions[i as usize * 3 + k] as f64))
}

/// How far `p` is from the triangle `a b c`.
pub(crate) fn off_triangle(p: Vector3<f64>, a: Vector3<f64>, b: Vector3<f64>, c: Vector3<f64>) -> f64 {
    let normal = (b - a).cross(&(c - a));
    let inside = [(a, b), (b, c), (c, a)].iter().all(|(from, to)| (to - from).cross(&(p - from)).dot(&normal) >= 0.0);
    if inside && normal.norm() > 0.0 {
        return (p - a).dot(&normal).abs() / normal.norm();
    }
    let off_edge = |from: Vector3<f64>, to: Vector3<f64>| {
        let along = to - from;
        let t = ((p - from).dot(&along) / along.norm_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
        (p - from - along * t).norm()
    };
    off_edge(a, b).min(off_edge(b, c)).min(off_edge(c, a))
}
