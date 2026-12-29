//! Per-body caching for `perceive::thickness` and `perceive::holes`.
//!
//! Each solid body is swept against its own extent, sample share and edge
//! spacing so an edit to one body of an assembly re-sweeps only that body.
//! Tags are applied on read from the current `Body`, so tag renames hit cache
//! and always report the new names.

use super::holes::find_holes_of_body;
use super::sweep::{assemble, sweep_body_base, sweep_body_pairs};
use super::{describe_faces, swept_copy, Body, FacesOf, DEFLECTION_MM};
use crate::protocol::{FaceSummary, HoleMeasure, ThicknessResult, ThicknessSample, ThicknessSpec};
use anyhow::Result;
use glam::DVec3;
use opencascade::mesh::Mesh;
use opencascade::primitives::{NearestBoundary, Shape};
use std::collections::HashMap;

/// Per-body cached perception results held across requests in `MeasureCache`.
#[derive(Default)]
pub struct PerceiveCache {
    thickness: HashMap<(Option<String>, String), KeptThickness>,
    holes: HashMap<(Option<String>, String), KeptHoles>,
    meta: HashMap<(Option<String>, String), KeptMeta>,
    generation: u64,
    #[cfg(test)]
    pub(crate) thickness_sweeps: Vec<Option<String>>,
    #[cfg(test)]
    pub(crate) thickness_hits: usize,
    #[cfg(test)]
    pub(crate) pair_sweeps: Vec<Option<String>>,
    #[cfg(test)]
    pub(crate) hole_sweeps: Vec<Option<String>>,
    #[cfg(test)]
    pub(crate) hole_hits: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct BaseKey {
    pub(super) body_max: usize,
    pub(super) threshold_bits: Option<u64>,
}

#[derive(Clone)]
pub(super) struct KeptBase {
    pub(super) key: BaseKey,
    pub(super) spacing: f64,
    pub(super) limit: f64,
    pub(super) surface_samples: Vec<ThicknessSample>,
    pub(super) discarded: usize,
    pub(super) feathers: Vec<ThicknessSample>,
    pub(super) edges_checked: usize,
    pub(super) sampled_min: Option<f64>,
}

#[derive(Clone)]
pub(super) struct KeptPairs {
    pub(super) reach_bits: u64,
    pub(super) face_pairs_checked: usize,
    /// Per-body samples (`surface_samples` + `feathers` + `pair_samples`) with
    /// `drawn` and `drawn_tips` applied; tags are refreshed on read.
    pub(super) combined: Vec<ThicknessSample>,
    pub(super) has_tips: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct DownhillKey {
    pub(super) face: usize,
    pub(super) at_bits: [u64; 3],
    pub(super) inward_bits: [u64; 3],
    pub(super) thickness_bits: u64,
    pub(super) spacing_bits: u64,
    pub(super) limit_bits: u64,
}

struct KeptThickness {
    shape: Shape,
    base: KeptBase,
    pairs: Option<KeptPairs>,
    downhill: Vec<(DownhillKey, Option<ThicknessSample>)>,
    used: u64,
}

struct KeptHoles {
    shape: Shape,
    holes: Vec<HoleMeasure>,
    used: u64,
}

struct KeptMeta {
    shape: Shape,
    extent: Option<Option<(DVec3, DVec3)>>,
    described: Option<Vec<FaceSummary>>,
    checked_ok: bool,
    used: u64,
}

/// Transfer an owned `NearestBoundary` between worker and calling threads.
/// `NearestBoundary` holds owned heap allocations and an immutable `TopoDS_Shape`
/// handle with no thread-local state, and is only mutated via `&mut`.
struct SendNearest(NearestBoundary);
unsafe impl Send for SendNearest {}

/// Read-only bundle of swept body shapes and face summaries for parallel phases.
struct SyncRef<'a, T>(&'a [T]);
unsafe impl<T> Sync for SyncRef<'_, T> {}

impl<T> SyncRef<'_, T> {
    fn get(&self, index: usize) -> &T {
        &self.0[index]
    }
}

impl PerceiveCache {
    /// One document older: drop entries not asked for in the last `keep` documents.
    pub(crate) fn turn(&mut self, keep: u64) {
        self.generation += 1;
        let generation = self.generation;
        self.thickness.retain(|_, kept| generation - kept.used <= keep);
        self.holes.retain(|_, kept| generation - kept.used <= keep);
        self.meta.retain(|_, kept| generation - kept.used <= keep);
    }

    /// Run `backend::check_finished` once per unique `(name, key, shape)`.
    pub(crate) fn check_finished(
        &mut self,
        name: Option<&str>,
        shape: &Shape,
        key: Option<&String>,
        who: &str,
    ) -> Result<()> {
        if let Some(key) = key {
            let map_key = (name.map(str::to_owned), key.clone());
            if let Some(kept) = self.meta.get_mut(&map_key).filter(|k| k.shape.is_same(shape)) {
                kept.used = self.generation;
                if kept.checked_ok {
                    return Ok(());
                }
                crate::backend::check_finished(shape, who)?;
                kept.checked_ok = true;
                return Ok(());
            }
            crate::backend::check_finished(shape, who)?;
            self.meta.insert(
                map_key,
                KeptMeta {
                    shape: shape.clone(),
                    extent: None,
                    described: None,
                    checked_ok: true,
                    used: self.generation,
                },
            );
            return Ok(());
        }
        crate::backend::check_finished(shape, who)
    }

    pub(super) fn get_downhill(
        &self,
        body: &Body,
        key: Option<&String>,
        dkey: &DownhillKey,
    ) -> Option<Option<ThicknessSample>> {
        let k = (body.name.map(str::to_owned), key?.clone());
        self.thickness
            .get(&k)
            .filter(|kept| kept.shape.is_same(body.shape))
            .and_then(|kept| kept.downhill.iter().find(|(dk, _)| dk == dkey).map(|(_, res)| res.clone()))
    }

    pub(super) fn put_downhill(
        &mut self,
        body: &Body,
        key: Option<&String>,
        dkey: DownhillKey,
        found: Option<ThicknessSample>,
    ) {
        let Some(key) = key else { return };
        let k = (body.name.map(str::to_owned), key.clone());
        if let Some(kept) = self.thickness.get_mut(&k).filter(|kept| kept.shape.is_same(body.shape)) {
            kept.downhill.push((dkey, found));
        }
    }

    /// Tight bounds of `body`, from `body.extent`, the meta cache, or the kernel.
    pub(super) fn extent_of(&mut self, body: &Body, key: Option<&String>) -> Option<(DVec3, DVec3)> {
        if let Some(extent) = body.extent {
            return extent;
        }
        if let Some(key) = key {
            let map_key = (body.name.map(str::to_owned), key.clone());
            if let Some(kept) = self.meta.get_mut(&map_key).filter(|k| k.shape.is_same(body.shape)) {
                kept.used = self.generation;
                if let Some(extent) = kept.extent {
                    return extent;
                }
                let extent = body.shape.bounds_optimal();
                kept.extent = Some(extent);
                return extent;
            }
            let extent = body.shape.bounds_optimal();
            self.meta.insert(
                map_key,
                KeptMeta {
                    shape: body.shape.clone(),
                    extent: Some(extent),
                    described: None,
                    checked_ok: false,
                    used: self.generation,
                },
            );
            return extent;
        }
        body.shape.bounds_optimal()
    }

    fn described_of(&mut self, body: &Body, key: Option<&String>) -> Vec<FaceSummary> {
        if let Some(described) = &body.described {
            return described.clone();
        }
        if let Some(key) = key {
            let map_key = (body.name.map(str::to_owned), key.clone());
            if let Some(kept) = self.meta.get_mut(&map_key).filter(|k| k.shape.is_same(body.shape)) {
                kept.used = self.generation;
                if let Some(described) = &kept.described {
                    return described.clone();
                }
                let described = describe_faces(body.shape);
                kept.described = Some(described.clone());
                return described;
            }
            let described = describe_faces(body.shape);
            self.meta.insert(
                map_key,
                KeptMeta {
                    shape: body.shape.clone(),
                    extent: None,
                    described: Some(described.clone()),
                    checked_ok: false,
                    used: self.generation,
                },
            );
            return described;
        }
        describe_faces(body.shape)
    }

    /// Round holes across all solid bodies, reading unchanged bodies from cache.
    pub(super) fn holes(&mut self, bodies: &[Body], keys: &[Option<String>]) -> Result<Vec<HoleMeasure>> {
        let mut out = Vec::new();
        let generation = self.generation;
        for (body, key) in bodies.iter().zip(keys) {
            if body.surface {
                continue;
            }
            let cache_key = key.as_ref().map(|k| (body.name.map(str::to_owned), k.clone()));
            if let Some(kept) = cache_key
                .as_ref()
                .and_then(|k| self.holes.get_mut(k))
                .filter(|k| k.shape.is_same(body.shape))
            {
                kept.used = generation;
                #[cfg(test)]
                {
                    self.hole_hits += 1;
                }
                out.extend(kept.holes.iter().cloned());
                continue;
            }
            let found = find_holes_of_body(body)?;
            #[cfg(test)]
            self.hole_sweeps.push(body.name.map(str::to_owned));
            if let Some(k) = cache_key {
                self.holes.insert(
                    k,
                    KeptHoles { shape: body.shape.clone(), holes: found.clone(), used: generation },
                );
            }
            out.extend(found);
        }
        Ok(out)
    }

    /// Wall thickness across all solid bodies, caching per body so edits only
    /// re-sweep the body that changed.
    pub(super) fn thickness(
        &mut self,
        bodies: &[Body],
        keys: &[Option<String>],
        body_extents: &[Option<(DVec3, DVec3)>],
        spec: &ThicknessSpec,
        diagonal: f64,
    ) -> ThicknessResult {
        let n = bodies.len();
        let solid_count = bodies.iter().filter(|b| !b.surface).count().max(1);
        let body_max = (spec.max_samples.max(1) / solid_count).max(1);
        let base_key = BaseKey {
            body_max,
            threshold_bits: spec.threshold_mm.map(f64::to_bits),
        };
        let generation = self.generation;

        let faces: Vec<FacesOf> = bodies
            .iter()
            .zip(keys)
            .map(|(body, key)| {
                if body.surface {
                    FacesOf::from_summaries(Vec::new())
                } else {
                    FacesOf::from_summaries(self.described_of(body, key.as_ref()))
                }
            })
            .collect();

        // Phase 1: check per-body base cache (surface sweep + feathers).
        let mut bases: Vec<Option<KeptBase>> = vec![None; n];
        let mut uncached_base: Vec<usize> = Vec::new();
        for b in 0..n {
            if bodies[b].surface {
                continue;
            }
            if let Some(k) = keys[b].as_ref().map(|k| (bodies[b].name.map(str::to_owned), k.clone())) {
                if let Some(kept) = self
                    .thickness
                    .get_mut(&k)
                    .filter(|k| k.shape.is_same(bodies[b].shape) && k.base.key == base_key)
                {
                    kept.used = generation;
                    bases[b] = Some(kept.base.clone());
                    #[cfg(test)]
                    {
                        self.thickness_hits += 1;
                    }
                    continue;
                }
            }
            uncached_base.push(b);
        }

        let mut copies: Vec<Option<(Shape, f64)>> = (0..n).map(|_| None).collect();
        let mut meshes_for: Vec<Option<(Mesh, f64)>> = (0..n).map(|_| None).collect();
        let mut body_diags: Vec<f64> = vec![diagonal; n];
        for &b in &uncached_base {
            let d = body_extents[b].map_or(diagonal, |(lo, hi)| (hi - lo).length());
            body_diags[b] = if d.is_finite() && d > 0.0 { d } else { diagonal };
            copies[b] = swept_copy(&bodies[b]);
            meshes_for[b] = Some(match &copies[b] {
                Some((copy, deflection)) => (Mesh::read(copy), *deflection),
                None => (bodies[b].shape.mesh(), DEFLECTION_MM),
            });
        }

        let mut live_nearest: Vec<Option<NearestBoundary>> = (0..n).map(|_| None).collect();
        if uncached_base.len() > 1 {
            let mut order = uncached_base.clone();
            order.sort_by_key(|&b| std::cmp::Reverse(faces[b].summaries.len()));
            let swept_bodies: Vec<Body> = bodies
                .iter()
                .zip(&copies)
                .map(|(body, copy)| copy.as_ref().map_or_else(|| body.on(body.shape), |(shape, _)| body.on(shape)))
                .collect();
            let bodies_ref = &SyncRef(&swept_bodies);
            let faces_ref = &SyncRef(&faces);
            let meshes_ref = &SyncRef(&meshes_for);
            let diags_ref = &body_diags;
            let results: Vec<(usize, KeptBase, SendNearest)> = parcad_core::par::map_with(
                &order,
                || (),
                |(), &b| {
                    let (mesh, sag) = meshes_ref.get(b).as_ref().expect("mesh prepared for uncached body");
                    let (base, nearest) = sweep_body_base(
                        bodies_ref.get(b),
                        faces_ref.get(b),
                        mesh,
                        *sag,
                        diags_ref[b],
                        &base_key,
                        spec.threshold_mm,
                        false,
                    );
                    (b, base, SendNearest(nearest))
                },
            );
            for (b, base, SendNearest(nearest)) in results {
                bases[b] = Some(base);
                live_nearest[b] = Some(nearest);
            }
        } else if let Some(&b) = uncached_base.first() {
            let swept_body = copies[b]
                .as_ref()
                .map_or_else(|| bodies[b].on(bodies[b].shape), |(shape, _)| bodies[b].on(shape));
            let (mesh, sag) = meshes_for[b].as_ref().expect("mesh prepared for uncached body");
            let (base, nearest) = sweep_body_base(
                &swept_body,
                &faces[b],
                mesh,
                *sag,
                body_diags[b],
                &base_key,
                spec.threshold_mm,
                true,
            );
            bases[b] = Some(base);
            live_nearest[b] = Some(nearest);
        }

        for &b in &uncached_base {
            #[cfg(test)]
            self.thickness_sweeps.push(bodies[b].name.map(str::to_owned));
            if let (Some(k), Some(base)) = (
                keys[b].as_ref().map(|k| (bodies[b].name.map(str::to_owned), k.clone())),
                bases[b].as_ref(),
            ) {
                self.thickness.insert(
                    k,
                    KeptThickness {
                        shape: bodies[b].shape.clone(),
                        base: base.clone(),
                        pairs: None,
                        downhill: Vec::new(),
                        used: generation,
                    },
                );
            }
        }

        let sampled_min = bases
            .iter()
            .filter_map(|base| base.as_ref().and_then(|base| base.sampled_min))
            .reduce(f64::min);
        let reach = spec.threshold_mm.unwrap_or(0.0).max(sampled_min.unwrap_or(0.0));
        let reach_bits = reach.to_bits();

        // Phase 2: check per-body pair cache (close_pairs + wall_between + drawn/drawn_tips).
        let mut pairs_out: Vec<Option<KeptPairs>> = vec![None; n];
        let mut uncached_pairs: Vec<usize> = Vec::new();
        for b in 0..n {
            if bodies[b].surface {
                continue;
            }
            if let Some(k) = keys[b].as_ref().map(|k| (bodies[b].name.map(str::to_owned), k.clone())) {
                if let Some(kept) = self
                    .thickness
                    .get_mut(&k)
                    .filter(|k| k.shape.is_same(bodies[b].shape) && k.base.key == base_key)
                {
                    if let Some(kept_pairs) = kept.pairs.as_ref().filter(|p| p.reach_bits == reach_bits) {
                        kept.used = generation;
                        pairs_out[b] = Some(kept_pairs.clone());
                        continue;
                    }
                }
            }
            uncached_pairs.push(b);
        }

        for &b in &uncached_pairs {
            if copies[b].is_none() && live_nearest[b].is_none() {
                copies[b] = swept_copy(&bodies[b]);
            }
        }

        if uncached_pairs.len() > 1 {
            let mut order = uncached_pairs.clone();
            order.sort_by_key(|&b| std::cmp::Reverse(faces[b].summaries.len()));
            let swept_bodies: Vec<Body> = bodies
                .iter()
                .zip(&copies)
                .map(|(body, copy)| copy.as_ref().map_or_else(|| body.on(body.shape), |(shape, _)| body.on(shape)))
                .collect();
            let taken: Vec<std::sync::Mutex<Option<SendNearest>>> = order
                .iter()
                .map(|&b| std::sync::Mutex::new(live_nearest[b].take().map(SendNearest)))
                .collect();
            let bodies_ref = &SyncRef(&swept_bodies);
            let faces_ref = &SyncRef(&faces);
            let bases_ref = &bases;
            let indices: Vec<usize> = (0..order.len()).collect();
            let results: Vec<(usize, KeptPairs, Option<SendNearest>)> = parcad_core::par::map_with(
                &indices,
                || (),
                |(), &idx| {
                    let b = order[idx];
                    let mut nearest = taken[idx].lock().unwrap().take().map(|s| s.0);
                    let base = bases_ref[b].as_ref().expect("solid body has base");
                    let kept_pairs = sweep_body_pairs(
                        bodies_ref.get(b),
                        faces_ref.get(b),
                        base,
                        &mut nearest,
                        reach,
                        spec.threshold_mm,
                        false,
                    );
                    (b, kept_pairs, nearest.map(SendNearest))
                },
            );
            for (b, kept_pairs, nearest) in results {
                pairs_out[b] = Some(kept_pairs);
                live_nearest[b] = nearest.map(|s| s.0);
            }
        } else if let Some(&b) = uncached_pairs.first() {
            let swept_body = copies[b]
                .as_ref()
                .map_or_else(|| bodies[b].on(bodies[b].shape), |(shape, _)| bodies[b].on(shape));
            let base = bases[b].as_ref().expect("solid body has base");
            let kept_pairs = sweep_body_pairs(
                &swept_body,
                &faces[b],
                base,
                &mut live_nearest[b],
                reach,
                spec.threshold_mm,
                true,
            );
            pairs_out[b] = Some(kept_pairs);
        }

        for &b in &uncached_pairs {
            #[cfg(test)]
            self.pair_sweeps.push(bodies[b].name.map(str::to_owned));
            if let (Some(k), Some(kept_pairs)) = (
                keys[b].as_ref().map(|k| (bodies[b].name.map(str::to_owned), k.clone())),
                pairs_out[b].as_ref(),
            ) {
                if let Some(kept) = self.thickness.get_mut(&k).filter(|k| k.shape.is_same(bodies[b].shape)) {
                    kept.pairs = Some(kept_pairs.clone());
                    kept.used = generation;
                }
            }
        }

        assemble(
            self,
            bodies,
            keys,
            &faces,
            &bases,
            &pairs_out,
            &mut copies,
            &mut live_nearest,
            spec,
            diagonal,
        )
    }
}
