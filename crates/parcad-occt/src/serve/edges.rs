//! A part's edges as the lines a window draws.

use crate::backend;
use crate::protocol::{edge_curve, EdgeCurve};

/// The part's edges as polylines to draw: [`backend::logical_edges`], the
/// same edges selection counts. A seam, a split between faces of one surface
/// and a sphere's degenerate pole are bookkeeping, not features of the part —
/// drawing a seam puts a crack down every bore — and a curve only such a line
/// cut is drawn whole. An edge no face borders belongs to no surface drawn
/// here; one face makes it a free edge.
///
/// Each line runs through the nodes the shape's mesh put on its edge, so it
/// lies on the triangles beside it; where no face's mesh carries the edge it
/// is the exact curve's samples. Keys, length and centre come from those
/// samples either way, and each edge is returned with its key, which
/// numbers it, and the keys of the kernel edges it is drawn from, which
/// say whose treatment made it. See docs/DEV_GOTCHAS.md, "An edge drawn from
/// its own samples dashes on a curved face".
pub(super) fn edge_curves(shape: &opencascade::primitives::Shape, logical: &[backend::LogicalEdge]) -> anyhow::Result<Vec<(KeyedEdge, Vec<EdgeKey>)>> {
    use std::collections::{HashMap, HashSet};

    let samples = |edge: &opencascade::primitives::Edge| -> Vec<[f32; 3]> {
        edge.approximation_segments().map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect()
    };
    let mut faces_bordering: HashMap<Vec<[i64; 3]>, usize> = HashMap::new();
    let mut meshed: HashMap<Vec<[i64; 3]>, Vec<glam::DVec3>> = HashMap::new();
    for face in shape.faces() {
        let mut seen_here = HashSet::new();
        for edge in face.edges() {
            let key = edge_key(&samples(&edge));
            if !meshed.contains_key(&key) {
                if let Some(nodes) = edge.polygon_on(&face).map_err(|e| anyhow::anyhow!(e))? {
                    meshed.insert(key.clone(), nodes);
                }
            }
            if seen_here.insert(key.clone()) {
                *faces_bordering.entry(key).or_default() += 1;
            }
        }
    }

    let mut edges = Vec::new();
    for logical in logical {
        let runs: Vec<Vec<[f32; 3]>> = logical.pieces.iter().map(samples).collect();
        let keys: Vec<Vec<[i64; 3]>> = runs.iter().map(|run| edge_key(run)).collect();
        let faces: Vec<usize> = keys.iter().map(|key| faces_bordering.get(key).copied().unwrap_or(0)).collect();
        if faces.contains(&0) {
            continue;
        }
        let exact: Vec<[f32; 3]> = match &logical.points {
            Some(joined) => joined.iter().map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect(),
            None => runs.into_iter().next().unwrap_or_default(),
        };
        let drawn = keys
            .iter()
            .map(|key| meshed.get(key).cloned())
            .collect::<Option<Vec<_>>>()
            .and_then(backend::joined_end_to_end)
            .filter(|nodes| nodes.len() >= 2);
        let order = edge_key(&exact);
        let Some(mut curve) = edge_curve(exact) else {
            continue;
        };
        if curve.length_mm <= 1e-6 {
            continue;
        }
        if let Some(nodes) = drawn {
            curve.points = nodes.iter().map(|p| [p.x as f32, p.y as f32, p.z as f32]).collect();
        }
        curve.free = faces.iter().all(|&count| count == 1);
        curve.tangent = logical.tangent;
        edges.push(((order, curve), keys));
    }
    Ok(edges)
}

/// A curve as [`edge_key`] writes it.
pub(super) type EdgeKey = Vec<[i64; 3]>;

/// An edge and the [`edge_key`] of its exact curve's samples.
pub(super) type KeyedEdge = (EdgeKey, EdgeCurve);

/// Same stable key used to deduplicate an edge, independent of its curve
/// direction. The visible ID is intentionally stable within one result only.
fn edge_key(points: &[[f32; 3]]) -> Vec<[i64; 3]> {
    let forward: Vec<[i64; 3]> = points
        .iter()
        .map(|p| {
            [
                (p[0] as f64 * 1000.0).round() as i64,
                (p[1] as f64 * 1000.0).round() as i64,
                (p[2] as f64 * 1000.0).round() as i64,
            ]
        })
        .collect();
    let backward: Vec<[i64; 3]> = forward.iter().rev().copied().collect();
    forward.min(backward)
}
