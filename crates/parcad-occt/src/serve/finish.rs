//! Parallel finishing (exact volume/area integrals for already-drawn bodies)
//! and per-body edge-finish / mirror checks.
//!
//! Both passes are strictly read-only on finished B-rep shapes and fold their
//! outputs back in exact body order so replies are byte-for-byte identical to
//! sequential execution.

use super::{finish_mass, Fineness, MeasureCache, Measured};
use crate::backend;
use crate::perceive;
use crate::protocol::{breadcrumb, BodyKind, EdgeFinish, ExactMass, Response, UnevenFinish, Unmirrored};
use crate::threads::{at_once, side_by_side};
use opencascade::primitives::Shape;
use parcad_core::graph::Doc;
use std::collections::HashSet;

/// Finish (`volume_properties` / `surface_properties`) every already-drawn
/// cached body that `measure_or_glance` will reuse at `fineness`, side by side.
///
/// Any body that would be refused by the volume backstop is left unfinished so
/// the sequential `measure_or_glance` pass reports the first refusal through
/// `named_by_node` identically to sequential execution.
pub(super) fn finish_cached(
    bodies: &[perceive::Body],
    keys: &[Option<String>],
    fineness: Fineness,
    measures: &mut MeasureCache,
    one_at_a_time: bool,
) {
    if one_at_a_time || matches!(fineness.mesh_for, crate::protocol::MeshFor::Glance) {
        return;
    }
    struct Job<'a> {
        body_idx: usize,
        who: String,
        body: &'a perceive::Body<'a>,
        measured: Measured,
        weight: usize,
    }
    let mut seen: HashSet<(Option<String>, String)> = HashSet::new();
    let mut jobs: Vec<Job> = Vec::new();
    for (body_idx, (body, key)) in bodies.iter().zip(keys).enumerate() {
        let Some(key_str) = key.as_ref() else { continue };
        let cache_key = (body.name.map(str::to_owned), key_str.clone());
        if !seen.insert(cache_key) {
            continue;
        }
        let Some(kept) = measures.kept(body, key) else { continue };
        if kept.measured.finished {
            continue;
        }
        let deflection = if kept.measured.deflection_mm <= fineness.shown {
            fineness.shown
        } else {
            fineness.for_shape(body.shape)
        };
        if kept.measured.deflection_mm <= deflection {
            let who = body.name.map(|name| format!("body `{name}`: ")).unwrap_or_default();
            let weight = kept.measured.topology.faces;
            jobs.push(Job { body_idx, who, body, measured: kept.measured.clone(), weight });
        }
    }
    if jobs.len() < 2 {
        return;
    }
    struct Read<'a>(&'a [Job<'a>]);
    // `finish_mass` only reads finished shapes (`BRepGProp` / `uncovered_faces`).
    unsafe impl Sync for Read<'_> {}
    impl Read<'_> {
        fn run(&self, at: usize) -> Result<Option<ExactMass>, Response> {
            let job = &self.0[at];
            finish_mass(&job.measured, job.body, &job.who)
        }
    }
    let read = Read(&jobs);
    let cores = at_once();
    let whole: usize = jobs.iter().map(|job| job.weight).sum();
    // `BRepGProp` already splits one body's faces across `OSD_Parallel`; bodies
    // heavier than a core's share go first and alone so their integrals keep
    // the pool, matching `serve/pairs.rs`.
    let heavy = |at: &usize| jobs[*at].weight * 2 > whole || (jobs.len() >= cores && jobs[*at].weight * cores > whole);
    let (mut first, mut rest): (Vec<_>, Vec<_>) = (0..jobs.len()).partition(heavy);
    first.sort_by(|&a, &b| jobs[b].weight.cmp(&jobs[a].weight).then_with(|| a.cmp(&b)));
    rest.sort_by(|&a, &b| jobs[a].weight.cmp(&jobs[b].weight).then_with(|| b.cmp(&a)));
    if rest.len() < 2 {
        first.extend(rest);
        rest = Vec::new();
    }
    let mut done: Vec<(usize, Result<Option<ExactMass>, Response>)> = first.into_iter().map(|at| (at, read.run(at))).collect();
    if !rest.is_empty() {
        done.extend(side_by_side(rest, |at| (at, read.run(at))));
    }
    done.sort_by_key(|(at, _)| *at);
    for (at, result) in done {
        let Ok(mass) = result else { break };
        let idx = jobs[at].body_idx;
        if let Some(kept) = measures.kept(&bodies[idx], &keys[idx]) {
            kept.measured.mass = mass;
            kept.measured.finished = true;
        }
    }
}

/// Read edge finish (`finish::census`) and unmirrored hole pairs
/// (`mirror::unmirrored`) for every non-reference, non-bought solid body,
/// folding results in exact body order.
pub(super) fn edge_finishes_of(
    doc: &Doc,
    part: &backend::BuiltPart,
    bodies: &[perceive::Body],
    measured: &[(bool, Measured)],
    face_offsets: &[usize],
    one_at_a_time: bool,
) -> (Vec<UnevenFinish>, EdgeFinish, Vec<Unmirrored>) {
    struct Job<'a> {
        who: String,
        body: &'a perceive::Body<'a>,
        measured: &'a Measured,
        face_offset: usize,
        weight: usize,
    }
    let mut jobs: Vec<Job> = Vec::new();
    for ((body, (reference, measured)), &face_offset) in bodies.iter().zip(measured).zip(face_offsets) {
        // The author's own bodies, each against every other, references
        // too: a bought part's edges are its maker's, and a seam is one
        // whatever it runs along.
        let bought = body.name.is_some_and(|name| {
            doc.bodies().and_then(|named| named.iter().find(|n| n.name == name)).is_some_and(|n| n.bought.is_some())
        });
        if *reference || bought || measured.kind != BodyKind::Solid {
            continue;
        }
        let who = body.name.map(|name| format!("body `{name}`: ")).unwrap_or_default();
        let weight = measured.topology.faces + measured.topology.edges;
        jobs.push(Job { who, body, measured, face_offset, weight });
    }
    if jobs.is_empty() {
        return (Vec::new(), EdgeFinish::default(), Vec::new());
    }
    struct Read<'a> {
        doc: &'a Doc,
        part: &'a backend::BuiltPart,
        jobs: &'a [Job<'a>],
    }
    // `finish::census`, `mirror::unmirrored`, and `backend::hole_rims` only
    // read finished shapes and face/edge summaries.
    unsafe impl Sync for Read<'_> {}
    impl Read<'_> {
        fn run(&self, at: usize) -> (crate::finish::Census, Vec<Unmirrored>) {
            let job = &self.jobs[at];
            let who = &job.who;
            breadcrumb(&format!("{who}reading the edge finish"));
            let others: Vec<&Shape> = self
                .part
                .bodies
                .iter()
                .filter(|other| Some(other.name.as_str()) != job.body.name)
                .map(|other| &other.shape)
                .collect();
            let census = crate::finish::census(job.body, &job.measured.faces, &job.measured.logical, self.doc, &others);
            let mut pairs = crate::mirror::unmirrored(job.body.name, &job.measured.faces, job.face_offset);
            // Rims are read only for a body with a pair to name.
            if !pairs.is_empty() {
                let rims: Vec<_> = crate::backend::hole_rims(job.body.shape)
                    .unwrap_or_default()
                    .iter()
                    .map(|rim| (rim.centre.to_array(), rim.axis.to_array(), rim.radius))
                    .collect();
                for pair in &mut pairs {
                    pair.holes = crate::mirror::bored(pair, &rims);
                }
            }
            (census, pairs)
        }
    }
    let read = Read { doc, part, jobs: &jobs };
    let mut done: Vec<(usize, (crate::finish::Census, Vec<Unmirrored>))> = if one_at_a_time || jobs.len() < 2 {
        (0..jobs.len()).map(|at| (at, read.run(at))).collect()
    } else {
        let mut order: Vec<usize> = (0..jobs.len()).collect();
        order.sort_by(|&a, &b| jobs[a].weight.cmp(&jobs[b].weight).then_with(|| b.cmp(&a)));
        let mut done = side_by_side(order, |at| (at, read.run(at)));
        done.sort_by_key(|(at, _)| *at);
        done
    };
    let mut uneven_finish = Vec::new();
    let mut edge_finish = EdgeFinish::default();
    let mut unmirrored = Vec::new();
    for (_, (census, pairs)) in done.drain(..) {
        uneven_finish.extend(census.uneven);
        edge_finish += census.finish;
        unmirrored.extend(pairs);
    }
    (uneven_finish, edge_finish, unmirrored)
}
