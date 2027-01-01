//! Sharp corners an outline drew: told apart from a cut that grazed a feature,
//! and measured for how much of the point a slicer leaves off.
//!
//! docs/GOTCHAS.md, "A sharp corner drawn in an outline failed the print check".

use super::*;

/// Whether one node drew both faces, the same instance of it: a chain of
/// makers from the face to the root that the two share. Two copies of one
/// shape share the maker and not the chain, so copies that touch are not one
/// outline.
fn one_outline(body: &Body, faces: (usize, usize)) -> bool {
    let (Some(a), Some(b)) = (body.made_by.get(faces.0), body.made_by.get(faces.1)) else { return false };
    a.iter().any(|chain| !chain.is_empty() && b.contains(chain))
}

/// How finely a drawn tip's width is walked along it.
const TIP_STEP_MM: f64 = 0.02;

/// Readings under [`CORNER_TIP_WIDTH_MM`] that are the point of a wedge one
/// outline drew without its two sides meeting at an edge — the notch where an
/// arch or a diagonal meets a stem, engraved, leaves such a sliver of plate.
/// Each is read across, square to the edge its two walls stand along, at
/// steps along the sliver both ways: a tip ends in a point one way and widens
/// to [`CORNER_TIP_WIDTH_MM`] the other, within [`CORNER_TIP_SEARCH_MM`]. A
/// web between two spaces widens both ways and is not one; nor is a wall of
/// two outlines ([`one_outline`]), or two walls that are parallel. Any other reading inside a
/// tip's narrow stretch — a ball under its foot that touches the floor beside
/// it — is that tip too.
pub(super) fn drawn_tips(bodies: &[Body], samples: &mut [ThicknessSample]) {
    let mut casters: Vec<Option<RayCaster>> = bodies.iter().map(|_| None).collect();
    let mut tips: Vec<(Option<String>, DVec3, DVec3, DrawnCorner)> = Vec::new();
    for s in samples.iter_mut() {
        if s.corner.is_some() || s.kind == ThinKind::Edge || s.thickness_mm >= CORNER_TIP_WIDTH_MM || s.thickness_mm <= 0.0 {
            continue;
        }
        let Some(b) = bodies.iter().position(|body| body.name.map(str::to_owned) == s.body) else { continue };
        let body = &bodies[b];
        if !one_outline(body, s.faces) {
            continue;
        }
        let (p, q) = (DVec3::from_array(s.at), DVec3::from_array(s.opposite));
        let centre = p + DVec3::from_array(s.inward) * (s.thickness_mm / 2.0);
        let (Some(np), Some(nq)) = (DVec3::from_array(s.inward).try_normalize(), (centre - q).try_normalize()) else { continue };
        let Some(edge) = np.cross(nq).try_normalize() else { continue };
        if np.cross(nq).length() < 3f64.to_radians().sin() {
            continue;
        }
        let axis = (0..3).max_by(|&i, &j| edge[i].abs().total_cmp(&edge[j].abs())).unwrap_or(2);
        if edge[axis].abs() < 0.9995 {
            continue;
        }
        let mut along = DVec3::ZERO;
        along[axis] = 1.0;
        let Some(across) = ((q - p) - along * (q - p).dot(along)).try_normalize() else { continue };
        let length = along.cross(across);
        let caster = casters[b].get_or_insert_with(|| body.shape.ray_caster(SURFACE_TOLERANCE_MM));
        // The width across at `t` along the sliver, or `None` once the line
        // there runs outside the material: past its point.
        let mut width = |t: f64| -> Option<f64> {
            let o = centre + length * t;
            let (mut ahead, mut behind) = (None::<RayHit>, None::<RayHit>);
            for hit in caster.cast(o, across) {
                if hit.distance > SURFACE_TOLERANCE_MM && ahead.as_ref().is_none_or(|a| hit.distance < a.distance) {
                    ahead = Some(hit);
                } else if hit.distance < -SURFACE_TOLERANCE_MM && behind.as_ref().is_none_or(|b| hit.distance > b.distance) {
                    behind = Some(hit);
                }
            }
            match (ahead, behind) {
                (Some(a), Some(b)) if a.crossing == Crossing::Leaving && b.crossing == Crossing::Entering => Some(a.distance - b.distance),
                _ => None,
            }
        };
        // Each way: coarse steps until the sliver ends in a point or reaches
        // the floor's width, then halving between the last two steps.
        let mut settle = |sign: f64| -> Option<(bool, f64)> {
            let coarse = 5.0 * TIP_STEP_MM;
            let reached = |w: Option<f64>| match w {
                None => Some(true),
                Some(w) if w < TIP_STEP_MM => Some(true),
                Some(w) if w >= CORNER_TIP_WIDTH_MM => Some(false),
                _ => None,
            };
            let mut before = 0.0;
            let mut t = coarse;
            while t <= CORNER_TIP_SEARCH_MM + 1e-9 {
                if let Some(point) = reached(width(sign * t)) {
                    let (mut lo, mut hi) = (before, t);
                    for _ in 0..8 {
                        let mid = (lo + hi) / 2.0;
                        if reached(width(sign * mid)) == Some(point) {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    return Some((point, sign * hi));
                }
                before = t;
                t += coarse;
            }
            None
        };
        let (Some(forward), Some(back)) = (settle(1.0), settle(-1.0)) else { continue };
        let (point, widens) = match (forward, back) {
            ((true, tip), (false, wide)) | ((false, wide), (true, tip)) => (tip, wide),
            _ => continue,
        };
        let tip_mm = (point - widens).abs();
        if tip_mm > CORNER_TIP_SEARCH_MM {
            continue;
        }
        let corner = DrawnCorner { along: along.to_array(), tip_mm };
        s.corner = Some(corner);
        tips.push((s.body.clone(), centre + length * point, centre + length * widens, corner));
    }
    // A reading inside a tip's narrow stretch, seen along its edge, is that tip.
    for s in samples.iter_mut().filter(|s| s.corner.is_none() && s.kind != ThinKind::Edge) {
        let at = DVec3::from_array(s.at);
        for (body, point, widens, corner) in &tips {
            if *body != s.body {
                continue;
            }
            let flat = |v: DVec3| v - DVec3::from_array(corner.along) * v.dot(DVec3::from_array(corner.along));
            let (a, b, x) = (flat(*point), flat(*widens), flat(at));
            let t = ((x - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0.0, 1.0);
            if (a + (b - a) * t - x).length() <= CORNER_TIP_WIDTH_MM {
                s.corner = Some(*corner);
                break;
            }
        }
    }
}

/// A sharp seam as a corner one outline drew, when one instance of one node
/// made both of its faces ([`one_outline`]) and its sharp stretch runs
/// straight along an axis: the axis, and how
/// far from the point the corner is narrower than [`CORNER_TIP_WIDTH_MM`],
/// read by lines across it square to the edge. A grazing cut joins faces of
/// two makers and is never one; nor is a seam sharp at a single point.
pub(super) fn drawn_corner(body: &Body, caster: &mut Option<RayCaster>, faces: (usize, usize), point: DVec3, into: DVec3, span: (DVec3, DVec3)) -> Option<DrawnCorner> {
    if !one_outline(body, faces) {
        return None;
    }
    let extent = span.1 - span.0;
    let axis = (0..3).max_by(|&i, &j| extent[i].total_cmp(&extent[j]))?;
    let lateral = (0..3).filter(|&i| i != axis).map(|i| extent[i]).fold(0.0, f64::max);
    if extent[axis] < 10.0 * SURFACE_TOLERANCE_MM || lateral > SURFACE_TOLERANCE_MM {
        return None;
    }
    let mut along = DVec3::ZERO;
    along[axis] = 1.0;
    let inward = (into - along * into.dot(along)).try_normalize()?;
    let across = along.cross(inward);
    let caster = caster.get_or_insert_with(|| body.shape.ray_caster(SURFACE_TOLERANCE_MM));
    let mut width = |t: f64| -> f64 {
        let q = point + inward * t;
        let (mut ahead, mut behind) = (f64::INFINITY, f64::NEG_INFINITY);
        for hit in caster.cast(q, across) {
            if hit.distance > SURFACE_TOLERANCE_MM {
                ahead = ahead.min(hit.distance);
            } else if hit.distance < -SURFACE_TOLERANCE_MM {
                behind = behind.max(hit.distance);
            }
        }
        if ahead.is_finite() && behind.is_finite() { ahead - behind } else { 0.0 }
    };
    if width(CORNER_TIP_SEARCH_MM) < CORNER_TIP_WIDTH_MM {
        return None;
    }
    // The wedge widens from its point, so where it reaches the width is found by halving.
    let (mut narrow, mut wide) = (0.0, CORNER_TIP_SEARCH_MM);
    for _ in 0..14 {
        let mid = (narrow + wide) / 2.0;
        if width(mid) < CORNER_TIP_WIDTH_MM {
            narrow = mid;
        } else {
            wide = mid;
        }
    }
    Some(DrawnCorner { along: along.to_array(), tip_mm: wide })
}
