//! Triangles measured in closed form.

use glam::DVec3;

/// The least distance between two triangles and the points it is measured
/// between: zero where they cross. Two triangles that do not cross are
/// nearest at a vertex of one and a point of the other, or between two edges,
/// and that is everything checked.
pub(super) fn triangle_distance(a: [DVec3; 3], b: [DVec3; 3]) -> (f64, DVec3, DVec3) {
    let edges = |t: [DVec3; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    for (p, q) in edges(a) {
        if let Some(hit) = segment_crosses_triangle(p, q, b) {
            return (0.0, hit, hit);
        }
    }
    for (p, q) in edges(b) {
        if let Some(hit) = segment_crosses_triangle(p, q, a) {
            return (0.0, hit, hit);
        }
    }
    let mut best = (f64::INFINITY, DVec3::ZERO, DVec3::ZERO);
    let mut consider = |on_a: DVec3, on_b: DVec3| {
        let d = (on_a - on_b).length();
        if d < best.0 {
            best = (d, on_a, on_b);
        }
    };
    for v in a {
        consider(v, closest_on_triangle(v, b));
    }
    for v in b {
        consider(closest_on_triangle(v, a), v);
    }
    for (p, q) in edges(a) {
        for (r, s) in edges(b) {
            let (on_a, on_b) = closest_between_segments(p, q, r, s);
            consider(on_a, on_b);
        }
    }
    best
}

/// Where a segment passes through a triangle, if it does: Möller–Trumbore,
/// with the segment's own length as the ray's reach.
fn segment_crosses_triangle(p: DVec3, q: DVec3, [a, b, c]: [DVec3; 3]) -> Option<DVec3> {
    let dir = q - p;
    let (e1, e2) = (b - a, c - a);
    let h = dir.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-14 {
        return None;
    }
    let f = 1.0 / det;
    let s = p - a;
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qv = s.cross(e1);
    let v = f * dir.dot(qv);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * e2.dot(qv);
    (0.0..=1.0).contains(&t).then(|| p + dir * t)
}

/// The point of a triangle nearest `p` (Ericson, Real-Time Collision
/// Detection §5.1.5).
fn closest_on_triangle(p: DVec3, [a, b, c]: [DVec3; 3]) -> DVec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// The two nearest points of two segments (Ericson §5.1.9).
fn closest_between_segments(p1: DVec3, q1: DVec3, p2: DVec3, q2: DVec3) -> (DVec3, DVec3) {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let (mut s, mut t);
    if a <= 1e-18 && e <= 1e-18 {
        return (p1, p2);
    }
    if a <= 1e-18 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-18 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            s = if denom != 0.0 { ((b * f - c * e) / denom).clamp(0.0, 1.0) } else { 0.0 };
            t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// The closed-form distances the sweep rests on, against cases with a
    /// known answer: a vertex over a face, two edges crossing at a gap,
    /// coplanar triangles apart, and two that pass through each other.
    #[test]
    fn triangle_distances_are_exact() {
        let floor = [DVec3::new(0.0, 0.0, 0.0), DVec3::new(10.0, 0.0, 0.0), DVec3::new(0.0, 10.0, 0.0)];
        let hovering = [DVec3::new(2.0, 2.0, 1.5), DVec3::new(4.0, 2.0, 3.0), DVec3::new(2.0, 4.0, 3.0)];
        let (d, on_a, on_b) = triangle_distance(hovering, floor);
        assert!(close(d, 1.5), "{d}");
        assert!(close(on_a.z, 1.5) && close(on_b.z, 0.0));
        let (d, _, _) = triangle_distance(floor, hovering);
        assert!(close(d, 1.5));

        // An edge of one passes 0.25 above an edge of the other, crosswise.
        let bridge = [DVec3::new(5.0, -3.0, 0.25), DVec3::new(5.0, 3.0, 0.25), DVec3::new(9.0, 0.0, 4.0)];
        let (d, _, _) = triangle_distance(bridge, floor);
        assert!(close(d, 0.25), "{d}");

        let beside = [DVec3::new(12.0, 0.0, 0.0), DVec3::new(20.0, 0.0, 0.0), DVec3::new(12.0, 8.0, 0.0)];
        let (d, _, _) = triangle_distance(floor, beside);
        assert!(close(d, 2.0), "{d}");

        let through = [DVec3::new(3.0, 3.0, -1.0), DVec3::new(3.0, 3.0, 1.0), DVec3::new(6.0, 1.0, 1.0)];
        let (d, _, _) = triangle_distance(through, floor);
        assert!(close(d, 0.0), "{d}");
        let (d, _, _) = triangle_distance(floor, through);
        assert!(close(d, 0.0), "{d}");
    }
}
