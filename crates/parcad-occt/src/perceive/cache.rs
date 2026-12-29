//! Per-body caching for `perceive::thickness` and `perceive::holes`.
//!
//! Each solid body is swept against its own extent and edge spacing, at the one
//! sample spacing the whole part has (`spacing.rs`), so an edit to one body of
//! an assembly re-sweeps only that body unless it moves the part to another
//! step of the ladder. Tags are applied on read from the current `Body`, so tag
//! renames hit cache and always report the new names.

use super::holes::find_holes_of_body;
use super::spacing::{count_at, finest_step, spacing_at, Share};
use super::sweep::{assemble, sweep_body_base, sweep_body_pairs};
use super::{describe_faces, swept_copy, Body, FacesOf, DEFLECTION_MM};
use crate::protocol::{FaceSummary, HoleMeasure, ThicknessResult, ThicknessSample, ThicknessSpec};
use crate::threads::{alone_and_beside, side_by_side};
use anyhow::Result;
use glam::DVec3;
use opencascade::mesh::Mesh;
use opencascade::primitives::{NearestBoundary, Shape};
use std::collections::HashMap;

/// How many sweeps of one body are kept: a reply sweeps for the print check
/// and again for each minimum its `wall` checks state.
const KEPT_SWEEPS: usize = 5;

/// Per-body cached perception results held across requests in `MeasureCache`.
#[derive(Default)]
pub struct PerceiveCache {
    thickness: HashMap<(Option<String>, String), Vec<KeptThickness>>,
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
    /// The step of the spacing ladder it was swept at.
    pub(super) step: i32,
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
    share: Option<Share>,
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

/// What each body is swept on, made when first asked for: a copy where its own
/// mesh is finer than a sweep needs, and the mesh of whichever it is.
struct SweptOn {
    copies: Vec<Option<(Shape, f64)>>,
    meshes: Vec<Option<(Mesh, f64)>>,
}

impl SweptOn {
    fn of(count: usize) -> Self {
        Self { copies: (0..count).map(|_| None).collect(), meshes: (0..count).map(|_| None).collect() }
    }

    /// The mesh body `b` is sampled on, and how far its face may lie from it.
    fn mesh(&mut self, bodies: &[Body], b: usize) -> &(Mesh, f64) {
        let copies = &mut self.copies;
        self.meshes[b].get_or_insert_with(|| {
            copies[b] = swept_copy(&bodies[b]);
            match &copies[b] {
                Some((copy, deflection)) => (Mesh::read(copy), *deflection),
                None => (bodies[b].shape.mesh(), DEFLECTION_MM),
            }
        })
    }

    /// The bodies as they are swept: on their copies, where they have one.
    fn bodies<'a>(&'a self, bodies: &'a [Body<'a>]) -> Vec<Body<'a>> {
        bodies
            .iter()
            .zip(&self.copies)
            .map(|(body, copy)| copy.as_ref().map_or_else(|| body.on(body.shape), |(shape, _)| body.on(shape)))
            .collect()
    }
}

/// `work` on each of `of`, told whether it has every core to itself: the
/// heaviest first and alone, the light ones side by side after them.
fn each_body<R: Send>(of: &[usize], weights: &[usize], work: impl Fn(usize, bool) -> R + Sync) -> Vec<(usize, R)> {
    let (alone, mut beside) = alone_and_beside(&of.iter().map(|&b| weights[b]).collect::<Vec<_>>());
    let mut done: Vec<(usize, R)> = alone.iter().map(|&at| (of[at], work(of[at], true))).collect();
    // `side_by_side` takes the last job first.
    beside.sort_by_key(|&at| weights[of[at]]);
    done.extend(side_by_side(beside, |at| (of[at], work(of[at], false))));
    done
}

impl PerceiveCache {
    /// One document older: drop entries not asked for in the last `keep` documents.
    pub(crate) fn turn(&mut self, keep: u64) {
        self.generation += 1;
        let generation = self.generation;
        self.thickness.retain(|_, sweeps| {
            sweeps.retain(|kept| generation - kept.used <= keep);
            !sweeps.is_empty()
        });
        self.holes.retain(|_, kept| generation - kept.used <= keep);
        self.meta.retain(|_, kept| generation - kept.used <= keep);
    }

    /// What is kept of the body `name` built as `key`, started afresh where it
    /// is another shape than the one kept. Nothing for a body without a key.
    fn meta_of(&mut self, name: Option<&str>, shape: &Shape, key: Option<&String>) -> Option<&mut KeptMeta> {
        let used = self.generation;
        let fresh = || KeptMeta { shape: shape.clone(), extent: None, described: None, share: None, checked_ok: false, used };
        let kept = self.meta.entry((name.map(str::to_owned), key?.clone())).or_insert_with(fresh);
        if !kept.shape.is_same(shape) {
            *kept = fresh();
        }
        kept.used = used;
        Some(kept)
    }

    /// Run `backend::check_finished` once per unique `(name, key, shape)`.
    pub(crate) fn check_finished(
        &mut self,
        name: Option<&str>,
        shape: &Shape,
        key: Option<&String>,
        who: &str,
    ) -> Result<()> {
        let mut kept = self.meta_of(name, shape, key);
        if kept.as_ref().is_some_and(|kept| kept.checked_ok) {
            return Ok(());
        }
        crate::backend::check_finished(shape, who)?;
        if let Some(kept) = &mut kept {
            kept.checked_ok = true;
        }
        Ok(())
    }

    /// The sweep kept of `body` at this step and threshold.
    fn sweep_of(&mut self, body: &Body, key: Option<&String>, asked: &BaseKey) -> Option<&mut KeptThickness> {
        let sweeps = self.thickness.get_mut(&(body.name.map(str::to_owned), key?.clone()))?;
        sweeps.iter_mut().find(|kept| kept.base.key == *asked && kept.shape.is_same(body.shape))
    }

    /// Keep `base`, in place of the sweep of this body asked for longest ago
    /// where [`KEPT_SWEEPS`] are kept already. Of those asked for by one part
    /// the last made goes: asked for in turn again, the others are still there.
    fn keep_sweep(&mut self, body: &Body, key: Option<&String>, base: KeptBase) {
        let Some(key) = key else { return };
        let used = self.generation;
        let sweeps = self.thickness.entry((body.name.map(str::to_owned), key.clone())).or_default();
        sweeps.retain(|kept| kept.shape.is_same(body.shape) && kept.base.key != base.key);
        if sweeps.len() >= KEPT_SWEEPS {
            let oldest = (0..sweeps.len()).min_by_key(|&at| (sweeps[at].used, std::cmp::Reverse(at))).unwrap_or(0);
            sweeps.remove(oldest);
        }
        sweeps.push(KeptThickness { shape: body.shape.clone(), base, pairs: None, downhill: Vec::new(), used });
    }

    pub(super) fn get_downhill(
        &mut self,
        body: &Body,
        key: Option<&String>,
        asked: &BaseKey,
        dkey: &DownhillKey,
    ) -> Option<Option<ThicknessSample>> {
        let kept = self.sweep_of(body, key, asked)?;
        kept.downhill.iter().find(|(dk, _)| dk == dkey).map(|(_, found)| found.clone())
    }

    pub(super) fn put_downhill(
        &mut self,
        body: &Body,
        key: Option<&String>,
        asked: &BaseKey,
        dkey: DownhillKey,
        found: Option<ThicknessSample>,
    ) {
        if let Some(kept) = self.sweep_of(body, key, asked) {
            kept.downhill.push((dkey, found));
        }
    }

    /// Tight bounds of `body`, from `body.extent`, the meta cache, or the kernel.
    pub(super) fn extent_of(&mut self, body: &Body, key: Option<&String>) -> Option<(DVec3, DVec3)> {
        if let Some(extent) = body.extent {
            return extent;
        }
        match self.meta_of(body.name, body.shape, key) {
            Some(kept) => *kept.extent.get_or_insert_with(|| body.shape.bounds_optimal()),
            None => body.shape.bounds_optimal(),
        }
    }

    fn described_of(&mut self, body: &Body, key: Option<&String>) -> Vec<FaceSummary> {
        if let Some(described) = &body.described {
            return described.clone();
        }
        match self.meta_of(body.name, body.shape, key) {
            Some(kept) => kept.described.get_or_insert_with(|| describe_faces(body.shape)).clone(),
            None => describe_faces(body.shape),
        }
    }

    /// The step of the spacing ladder the whole part is swept at, and what each
    /// of its solid bodies takes there. A body kept from an earlier request is
    /// meshed again only for a step it was never counted at.
    fn plan(
        &mut self,
        bodies: &[Body],
        keys: &[Option<String>],
        max: usize,
        diagonal: f64,
        swept_on: &mut SweptOn,
    ) -> (i32, Vec<usize>) {
        let solids: Vec<usize> = (0..bodies.len()).filter(|&b| !bodies[b].surface).collect();
        let mut shares: Vec<Share> = Vec::with_capacity(solids.len());
        for &b in &solids {
            let held = self.meta_of(bodies[b].name, bodies[b].shape, keys[b].as_ref()).and_then(|kept| kept.share.take());
            shares.push(held.unwrap_or_else(|| Share::of(&swept_on.mesh(bodies, b).0)));
        }
        // About a hundred samples across the part's diagonal at the finest.
        let finest = (diagonal / 96.0).max(1e-3);
        let mut counts: Vec<(usize, i32, usize)> = Vec::new();
        let step = finest_step(&shares.iter().collect::<Vec<_>>(), max, finest, diagonal, |step| {
            let uncounted: Vec<usize> = (0..solids.len()).filter(|&at| shares[at].count(step).is_none()).collect();
            for &at in &uncounted {
                swept_on.mesh(bodies, solids[at]);
            }
            let meshes = &swept_on.meshes;
            let counted = parcad_core::par::map_with(
                &uncounted,
                || (),
                |(), &at| meshes[solids[at]].as_ref().map_or(0, |(mesh, _)| count_at(mesh, step)),
            );
            let known: usize = shares.iter().filter_map(|share| share.count(step)).sum();
            let total = known + counted.iter().sum::<usize>();
            counts.extend(uncounted.into_iter().zip(counted).map(|(at, samples)| (at, step, samples)));
            total
        });
        for (at, step, samples) in counts {
            shares[at].set_count(step, samples);
        }
        let mut weights = vec![0; bodies.len()];
        for (&b, share) in solids.iter().zip(shares) {
            weights[b] = share.weight(step);
            if let Some(kept) = self.meta_of(bodies[b].name, bodies[b].shape, keys[b].as_ref()) {
                kept.share = Some(share);
            }
        }
        (step, weights)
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
        let mut swept_on = SweptOn::of(n);
        let (step, weights) = self.plan(bodies, keys, spec.max_samples.max(1), diagonal, &mut swept_on);
        let base_key = BaseKey {
            step,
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
            if let Some(kept) = self.sweep_of(&bodies[b], keys[b].as_ref(), &base_key) {
                kept.used = generation;
                bases[b] = Some(kept.base.clone());
                #[cfg(test)]
                {
                    self.thickness_hits += 1;
                }
                continue;
            }
            uncached_base.push(b);
        }

        for &b in &uncached_base {
            swept_on.mesh(bodies, b);
        }
        let mut live_nearest: Vec<Option<NearestBoundary>> = (0..n).map(|_| None).collect();
        {
            let swept_bodies = swept_on.bodies(bodies);
            let bodies_ref = &SyncRef(&swept_bodies);
            let faces_ref = &SyncRef(&faces);
            let meshes_ref = &SyncRef(&swept_on.meshes);
            let swept = each_body(&uncached_base, &weights, |b, alone| {
                let (mesh, sag) = meshes_ref.get(b).as_ref().expect("mesh prepared for uncached body");
                let own = body_extents[b].map_or(diagonal, |(lo, hi)| (hi - lo).length());
                let body_diagonal = if own.is_finite() && own > 0.0 { own } else { diagonal };
                let (base, nearest) = sweep_body_base(
                    bodies_ref.get(b),
                    faces_ref.get(b),
                    mesh,
                    *sag,
                    body_diagonal,
                    spacing_at(step),
                    &base_key,
                    spec.threshold_mm,
                    alone,
                );
                (base, SendNearest(nearest))
            });
            for (b, (base, SendNearest(nearest))) in swept {
                bases[b] = Some(base);
                live_nearest[b] = Some(nearest);
            }
        }

        for &b in &uncached_base {
            #[cfg(test)]
            self.thickness_sweeps.push(bodies[b].name.map(str::to_owned));
            if let Some(base) = bases[b].clone() {
                self.keep_sweep(&bodies[b], keys[b].as_ref(), base);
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
            if let Some(kept) = self.sweep_of(&bodies[b], keys[b].as_ref(), &base_key) {
                if let Some(kept_pairs) = kept.pairs.as_ref().filter(|p| p.reach_bits == reach_bits) {
                    pairs_out[b] = Some(kept_pairs.clone());
                    continue;
                }
            }
            uncached_pairs.push(b);
        }

        for &b in &uncached_pairs {
            if swept_on.copies[b].is_none() && live_nearest[b].is_none() {
                swept_on.copies[b] = swept_copy(&bodies[b]);
            }
        }
        {
            let swept_bodies = swept_on.bodies(bodies);
            let taken: Vec<std::sync::Mutex<Option<SendNearest>>> = live_nearest
                .iter_mut()
                .map(|nearest| std::sync::Mutex::new(nearest.take().map(SendNearest)))
                .collect();
            let bodies_ref = &SyncRef(&swept_bodies);
            let faces_ref = &SyncRef(&faces);
            let bases_ref = &bases;
            let by_faces: Vec<usize> = faces.iter().map(|faces| faces.summaries.len()).collect();
            let paired = each_body(&uncached_pairs, &by_faces, |b, alone| {
                let mut nearest = taken[b].lock().unwrap().take().map(|s| s.0);
                let base = bases_ref[b].as_ref().expect("solid body has base");
                let kept_pairs = sweep_body_pairs(
                    bodies_ref.get(b),
                    faces_ref.get(b),
                    base,
                    &mut nearest,
                    reach,
                    spec.threshold_mm,
                    alone,
                );
                (kept_pairs, nearest.map(SendNearest))
            });
            for (b, (kept_pairs, nearest)) in paired {
                pairs_out[b] = Some(kept_pairs);
                live_nearest[b] = nearest.map(|s| s.0);
            }
        }

        for &b in &uncached_pairs {
            #[cfg(test)]
            self.pair_sweeps.push(bodies[b].name.map(str::to_owned));
            if let Some(kept) = self.sweep_of(&bodies[b], keys[b].as_ref(), &base_key) {
                kept.pairs = pairs_out[b].clone();
            }
        }

        assemble(
            self,
            bodies,
            keys,
            &faces,
            &bases,
            &pairs_out,
            &mut swept_on.copies,
            &mut live_nearest,
            spec,
            diagonal,
        )
    }
}
