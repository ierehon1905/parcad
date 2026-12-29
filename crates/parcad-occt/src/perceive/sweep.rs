//! Per-body thickness sweep phases and final assembly.

use super::beside::mark_beside;
use super::cache::{BaseKey, DownhillKey, KeptBase, KeptPairs, PerceiveCache};
use super::corners::drawn_tips;
use super::{
    distinct, downhill, feathers, places, plan_spacing, surface_samples, swept_copy,
    thread_reading, wall_between, Body, FacesOf, Finished, Start, DEFLECTION_MM,
    EDGE_SAMPLES_PER_DIAGONAL, MAX_EDGE_SPOTS, MAX_THIN_SPOTS, POLISHED_WALLS, SIDE_BY_SIDE,
};
use crate::protocol::{
    DrawnCorner, ThicknessResult, ThicknessSample, ThicknessSpec, ThinKind, CORNER_TIP_WIDTH_MM,
};
use glam::DVec3;
use opencascade::mesh::Mesh;
use opencascade::primitives::{ClosePair, NearestBoundary, Shape};
use std::collections::HashMap;

pub(super) fn retag(sample: &mut ThicknessSample, body: &Body) {
    sample.tags = body.tags_of(sample.faces.0);
    sample.opposite_tags = body.tags_of(sample.faces.1);
    sample.body = body.name.map(str::to_owned);
    sample.surface = None;
    sample.opposite_surface = None;
    sample.thread = None;
    sample.beside = None;
}

/// Phase 1 for one solid body: surface sampling sweep + feather seam search.
#[allow(clippy::too_many_arguments)]
pub(super) fn sweep_body_base(
    body: &Body,
    faces: &FacesOf,
    mesh: &Mesh,
    sag: f64,
    body_diagonal: f64,
    key: &BaseKey,
    threshold_mm: Option<f64>,
    parallel_faces: bool,
) -> (KeptBase, NearestBoundary) {
    let limit = body_diagonal * 0.5 + 1.0;
    let finest = (body_diagonal / 96.0).max(1e-3);
    let meshes = std::slice::from_ref(mesh);
    let sags = [sag];
    let spacing = plan_spacing(meshes, key.body_max, finest, body_diagonal);
    let starts = surface_samples(meshes, &sags, spacing);
    let step = threshold_mm.map_or(0.5 * spacing, |t| 0.55 * t);

    let mut by_face: Vec<Vec<(usize, Start)>> = Vec::new();
    let mut place: HashMap<usize, usize> = HashMap::new();
    for (i, start) in starts.into_iter().enumerate() {
        let at = *place.entry(start.face).or_insert(by_face.len());
        if at == by_face.len() {
            by_face.push(Vec::new());
        }
        by_face[at].push((i, start));
    }
    by_face.sort_by_key(|face| std::cmp::Reverse(face.len()));

    let bodies_one = std::slice::from_ref(body);
    let faces_one = std::slice::from_ref(faces);
    let shared = Finished { bodies: bodies_one, faces: faces_one, sags: &sags };

    let mut readings: Vec<(usize, ThicknessSample)> = Vec::new();
    let mut discarded = 0usize;
    let mut nearest = if parallel_faces && by_face.len() > 2 {
        let swept = parcad_core::par::map_with(
            &by_face,
            || -> Vec<Option<NearestBoundary>> { vec![None] },
            |nearest, starts| shared.sweep_face(nearest, starts, finest, step, limit),
        );
        for (found, lost) in swept {
            readings.extend(found);
            discarded += lost;
        }
        body.shape.nearest_boundary()
    } else {
        let mut slot = vec![Some(body.shape.nearest_boundary())];
        for starts in &by_face {
            let (found, lost) = shared.sweep_face(&mut slot, starts, finest, step, limit);
            readings.extend(found);
            discarded += lost;
        }
        slot.pop().flatten().unwrap_or_else(|| body.shape.nearest_boundary())
    };

    readings.sort_by_key(|(i, _)| *i);
    let surface_samples: Vec<ThicknessSample> = readings.into_iter().map(|(_, sample)| sample).collect();
    let sampled_min = surface_samples
        .iter()
        .filter(|s| s.kind == ThinKind::Wall)
        .map(|s| s.thickness_mm)
        .reduce(f64::min);

    let edge_spacing = (body_diagonal / EDGE_SAMPLES_PER_DIAGONAL).max(1e-3);
    let (feathers_found, edges_checked) = feathers(body, &mut nearest, edge_spacing);

    (
        KeptBase {
            key: key.clone(),
            spacing,
            limit,
            surface_samples,
            discarded,
            feathers: feathers_found,
            edges_checked,
            sampled_min,
        },
        nearest,
    )
}

/// Phase 2 for one solid body: `close_pairs` + `wall_between`, then per-body
/// `drawn` corner propagation and `drawn_tips`.
pub(super) fn sweep_body_pairs(
    body: &Body,
    faces: &FacesOf,
    base: &KeptBase,
    nearest_slot: &mut Option<NearestBoundary>,
    reach: f64,
    threshold_mm: Option<f64>,
    parallel_walls: bool,
) -> KeptPairs {
    let mut combined = Vec::with_capacity(base.surface_samples.len() + base.feathers.len());
    combined.extend(base.surface_samples.iter().cloned());
    combined.extend(base.feathers.iter().cloned());

    let mut face_pairs_checked = 0usize;
    if reach > 0.0 {
        let mut sampled_walls: HashMap<(usize, usize), (f64, DVec3, DVec3)> = HashMap::new();
        for s in base.surface_samples.iter().filter(|s| s.kind == ThinKind::Wall) {
            let (f, g) = s.faces;
            let (key, at) = if f < g {
                ((f, g), (DVec3::from_array(s.at), DVec3::from_array(s.opposite)))
            } else {
                ((g, f), (DVec3::from_array(s.opposite), DVec3::from_array(s.at)))
            };
            let entry = sampled_walls.entry(key).or_insert((f64::INFINITY, at.0, at.1));
            if s.thickness_mm < entry.0 {
                *entry = (s.thickness_mm, at.0, at.1);
            }
        }
        let nearest = nearest_slot.get_or_insert_with(|| body.shape.nearest_boundary());
        let pairs = nearest.close_pairs(reach);
        face_pairs_checked = pairs.len();
        let boundaries_below = threshold_mm.unwrap_or(reach);
        let walls: Vec<(ClosePair, Option<(DVec3, DVec3)>)> = pairs
            .into_iter()
            .filter(|p| p.inside || p.distance < boundaries_below)
            .map(|pair| (pair, sampled_walls.get(&(pair.faces.0, pair.faces.1)).map(|w| (w.1, w.2))))
            .collect();
        if !parallel_walls || walls.len() < SIDE_BY_SIDE {
            for (pair, sampled) in &walls {
                combined.extend(wall_between(body, faces, nearest, pair, *sampled, base.limit));
            }
        } else {
            let bodies_one = std::slice::from_ref(body);
            let faces_one = std::slice::from_ref(faces);
            let sags = [DEFLECTION_MM];
            let shared = Finished { bodies: bodies_one, faces: faces_one, sags: &sags };
            let found = parcad_core::par::map_with(
                &walls,
                || None,
                |nearest, (pair, sampled)| shared.wall(0, nearest, pair, *sampled, base.limit),
            );
            combined.extend(found.into_iter().flatten());
        }
    }

    // Propagate drawn-corner seam readings and detect drawn tips within this body.
    let drawn: HashMap<(usize, usize), DrawnCorner> = combined
        .iter()
        .filter_map(|s| s.corner.map(|c| ((s.faces.0.min(s.faces.1), s.faces.0.max(s.faces.1)), c)))
        .collect();
    for s in combined.iter_mut().filter(|s| s.kind == ThinKind::Feather && s.corner.is_none()) {
        s.corner = drawn.get(&(s.faces.0.min(s.faces.1), s.faces.0.max(s.faces.1))).copied();
    }
    drawn_tips(std::slice::from_ref(body), &mut combined);
    let has_tips = combined.iter().any(|s| s.corner.is_some());

    KeptPairs {
        reach_bits: reach.to_bits(),
        face_pairs_checked,
        combined,
        has_tips,
    }
}

/// Phase 3: combine per-body sweeps, polish top walls downhill (memoized),
/// classify threads & multi-color `together` support, and group thin spots.
#[allow(clippy::too_many_arguments)]
pub(super) fn assemble(
    cache: &mut PerceiveCache,
    bodies: &[Body],
    keys: &[Option<String>],
    faces: &[FacesOf],
    bases: &[Option<KeptBase>],
    pairs_out: &[Option<KeptPairs>],
    copies: &mut [Option<(Shape, f64)>],
    live_nearest: &mut [Option<NearestBoundary>],
    spec: &ThicknessSpec,
    diagonal: f64,
) -> ThicknessResult {
    let n = bodies.len();
    let mut samples: Vec<ThicknessSample> = Vec::new();
    let mut sample_bodies: Vec<usize> = Vec::new();
    let mut discarded = 0usize;
    let mut edges_checked = 0usize;
    let mut face_pairs_checked = 0usize;
    let mut max_spacing = 0.0f64;
    for b in 0..n {
        let (Some(base), Some(pairs)) = (bases[b].as_ref(), pairs_out[b].as_ref()) else {
            continue;
        };
        discarded += base.discarded;
        edges_checked += base.edges_checked;
        face_pairs_checked += pairs.face_pairs_checked;
        max_spacing = max_spacing.max(base.spacing);
        for mut s in pairs.combined.iter().cloned() {
            retag(&mut s, &bodies[b]);
            samples.push(s);
            sample_bodies.push(b);
        }
    }

    // Follow the top `POLISHED_WALLS` thinnest walls downhill (memoized per body).
    let mut wall_indices: Vec<usize> = samples
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == ThinKind::Wall)
        .map(|(i, _)| i)
        .collect();
    wall_indices.sort_by(|&a, &b| samples[a].thickness_mm.total_cmp(&samples[b].thickness_mm));
    let mut seeds: Vec<(usize, ThicknessSample)> = Vec::new();
    for idx in wall_indices {
        if seeds.len() == POLISHED_WALLS {
            break;
        }
        let w = &samples[idx];
        let apart = |(_, s): &(usize, ThicknessSample)| {
            (DVec3::from_array(s.at) - DVec3::from_array(w.at)).length() > 2.5 * max_spacing
        };
        if seeds.iter().all(apart) {
            seeds.push((sample_bodies[idx], w.clone()));
        }
    }
    let mut touched_for_tips: Vec<usize> = Vec::new();
    for (b, seed) in seeds {
        let base = bases[b].as_ref().expect("seed belongs to solid body");
        let dkey = DownhillKey {
            face: seed.faces.0,
            at_bits: seed.at.map(f64::to_bits),
            inward_bits: seed.inward.map(f64::to_bits),
            thickness_bits: seed.thickness_mm.to_bits(),
            spacing_bits: base.spacing.to_bits(),
            limit_bits: base.limit.to_bits(),
        };
        let better = match cache.get_downhill(&bodies[b], keys[b].as_ref(), &dkey) {
            Some(hit) => hit,
            None => {
                if copies[b].is_none() && live_nearest[b].is_none() {
                    copies[b] = swept_copy(&bodies[b]);
                }
                let swept_body = copies[b]
                    .as_ref()
                    .map_or_else(|| bodies[b].on(bodies[b].shape), |(shape, _)| bodies[b].on(shape));
                let nearest = live_nearest[b].get_or_insert_with(|| swept_body.shape.nearest_boundary());
                let found = downhill(&swept_body, &faces[b], nearest, &seed, base.spacing, base.limit);
                cache.put_downhill(&bodies[b], keys[b].as_ref(), dkey, found.clone());
                found
            }
        };
        if let Some(mut better) = better {
            retag(&mut better, &bodies[b]);
            let needs_tip_refresh = better.thickness_mm < CORNER_TIP_WIDTH_MM
                || pairs_out[b].as_ref().is_some_and(|p| p.has_tips);
            samples.push(better);
            sample_bodies.push(b);
            if needs_tip_refresh && !touched_for_tips.contains(&b) {
                touched_for_tips.push(b);
            }
        }
    }

    for b in touched_for_tips {
        if copies[b].is_none() {
            copies[b] = swept_copy(&bodies[b]);
        }
        let swept_body = copies[b]
            .as_ref()
            .map_or_else(|| bodies[b].on(bodies[b].shape), |(shape, _)| bodies[b].on(shape));
        let idxs: Vec<usize> = sample_bodies
            .iter()
            .enumerate()
            .filter_map(|(i, &sb)| (sb == b).then_some(i))
            .collect();
        let mut slice: Vec<ThicknessSample> = idxs
            .iter()
            .map(|&i| {
                let mut s = samples[i].clone();
                if s.kind != ThinKind::Feather {
                    s.corner = None;
                }
                s
            })
            .collect();
        drawn_tips(&[swept_body], &mut slice);
        for (i, updated) in idxs.into_iter().zip(slice) {
            samples[i].corner = updated.corner;
        }
    }

    for (s, &b) in samples.iter_mut().zip(&sample_bodies) {
        if s.corner.is_none() {
            s.thread = thread_reading(&bodies[b], &faces[b], s);
        }
    }

    if bodies.iter().any(|b| b.together.is_some()) {
        for b in 0..n {
            if !bodies[b].surface && copies[b].is_none() && live_nearest[b].is_none() {
                copies[b] = swept_copy(&bodies[b]);
            }
        }
        let swept_bodies: Vec<Body> = bodies
            .iter()
            .zip(copies.iter())
            .map(|(body, copy)| copy.as_ref().map_or_else(|| body.on(body.shape), |(shape, _)| body.on(shape)))
            .collect();
        let mut nearest_all: Vec<NearestBoundary> = swept_bodies
            .iter()
            .zip(live_nearest.iter_mut())
            .map(|(b, existing)| existing.take().unwrap_or_else(|| b.shape.nearest_boundary()))
            .collect();
        mark_beside(&swept_bodies, &mut nearest_all, &mut samples, spec.threshold_mm);
    }

    samples.sort_by(|a, b| a.thickness_mm.total_cmp(&b.thickness_mm));
    let (edges, rest): (Vec<&ThicknessSample>, Vec<&ThicknessSample>) =
        samples.iter().partition(|s| s.kind == ThinKind::Edge);
    let (beside, bare): (Vec<&ThicknessSample>, Vec<&ThicknessSample>) =
        rest.iter().copied().partition(|s| s.beside.is_some());
    let below = |group: &[&ThicknessSample]| {
        spec.threshold_mm
            .map(|t| group.iter().filter(|s| s.thickness_mm <= t).count())
            .unwrap_or(0)
    };
    let mut thin_spots = match spec.threshold_mm {
        Some(t) => {
            let link = max_spacing * 2.5;
            let mut found = places(&bare, t, link);
            found.truncate(MAX_THIN_SPOTS);
            let mut borne = places(&beside, t, link);
            borne.truncate(MAX_THIN_SPOTS);
            found.extend(borne);
            let mut at_edges = places(&edges, t, link);
            at_edges.truncate(MAX_EDGE_SPOTS);
            found.extend(at_edges);
            found
        }
        None => distinct(&rest, diagonal),
    };
    let mut min = bare.first().or(rest.first()).or(edges.first()).map(|s| (*s).clone());
    for spot in thin_spots.iter_mut().chain(min.iter_mut()) {
        let b = bodies
            .iter()
            .position(|body| body.name.map(str::to_owned) == spot.body)
            .unwrap_or(0);
        spot.surface = Some(faces[b].describe(spot.faces.0));
        spot.opposite_surface = Some(faces[b].describe(spot.faces.1));
    }
    ThicknessResult {
        samples: samples.len(),
        discarded,
        min,
        below_threshold: below(&rest),
        below_threshold_at_edges: below(&edges),
        thin_spots,
        spacing_mm: max_spacing,
        edges_checked,
        face_pairs_checked,
        surfaces_skipped: Vec::new(),
    }
}
