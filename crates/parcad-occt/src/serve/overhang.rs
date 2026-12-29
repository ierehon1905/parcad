//! Overhang measured across a part's printed bodies, side by side.
//!
//! Each body's overhang depends only on its own shape, mesh, face summaries,
//! print axis, threshold and face tags. Bodies already in the measure cache for
//! the same ask skip work; the rest run side by side (heaviest first) and are
//! stored back unshifted before each body's `down_faces` are shifted into the
//! assembled part's face numbering in exact body order.

use super::{MeasureCache, Measured};
use crate::overhang;
use crate::perceive;
use crate::protocol::{breadcrumb, BodyKind, Overhang};
use crate::threads::{at_once, side_by_side};
use parcad_core::graph::Doc;

/// Everything an overhang reading depends on besides the body's shape.
#[derive(Clone, PartialEq)]
pub(super) struct OverhangAsk {
    up: [u64; 3],
    declared: bool,
    threshold_deg: u64,
    face_tags: Vec<Vec<String>>,
}

impl MeasureCache {
    fn kept_overhang(&mut self, body: &perceive::Body, key: &Option<String>, ask: &OverhangAsk) -> Option<Overhang> {
        self.kept(body, key)?
            .overhang
            .as_ref()
            .filter(|(asked, _)| asked == ask)
            .map(|(_, found)| found.clone())
    }

    fn keep_overhang(&mut self, body: &perceive::Body, key: &Option<String>, ask: OverhangAsk, found: &Overhang) {
        #[cfg(test)]
        {
            self.overhangs += 1;
        }
        if let Some(kept) = self.kept(body, key) {
            kept.overhang = Some((ask, found.clone()));
        }
    }
}

struct Slot {
    body_idx: usize,
    face_offset: usize,
    ask: OverhangAsk,
    found: Option<Overhang>,
}

struct Job<'a> {
    slot: usize,
    who: String,
    body: &'a perceive::Body<'a>,
    measured: &'a Measured,
    up: glam::DVec3,
    declared: bool,
    threshold: f64,
    weight: usize,
}

/// Measure overhang for every printed solid body in `bodies`, returning the
/// results in exact body order with `down_faces` shifted by `face_offsets`.
///
/// Uncached bodies run side by side (heaviest first) unless `one_at_a_time` or
/// fewer than two miss the cache.
pub(super) fn overhangs_of(
    doc: &Doc,
    bodies: &[perceive::Body],
    keys: &[Option<String>],
    measured: &[(bool, Measured)],
    face_offsets: &[usize],
    measures: &mut MeasureCache,
    one_at_a_time: bool,
) -> Vec<Overhang> {
    let threshold = parcad_core::brief::OverhangAngle::of(doc.brief.as_ref()).deg;
    let mut slots = Vec::new();
    let mut jobs = Vec::new();

    for (body_idx, ((body, key), (reference, measured))) in bodies.iter().zip(keys).zip(measured).enumerate() {
        // A reference body is never printed, nor is one made another way
        // or bought; a surface has nothing to hold up. Each body in the
        // orientation it declared, or as drawn.
        let printed = body.name.is_none_or(|name| {
            doc.bodies().and_then(|named| named.iter().find(|n| n.name == name)).is_none_or(|n| n.printed())
        });
        if *reference || !printed || measured.kind != BodyKind::Solid {
            continue;
        }
        let declared = doc
            .bodies()
            .and_then(|named| named.iter().find(|n| Some(n.name.as_str()) == body.name))
            .and_then(|n| n.printed_up);
        let up = declared.map_or(glam::DVec3::Z, |u| glam::DVec3::new(u.x, u.y, u.z));
        let ask = OverhangAsk {
            up: up.to_array().map(f64::to_bits),
            declared: declared.is_some(),
            threshold_deg: threshold.to_bits(),
            face_tags: body.face_tags.clone(),
        };
        let cached = measures.kept_overhang(body, key, &ask);
        let slot = slots.len();
        if cached.is_none() {
            let who = body.name.map(|name| format!("body `{name}`: ")).unwrap_or_default();
            let weight = measured.mesh.indices.len() / 3 + measured.topology.faces * 64;
            jobs.push(Job { slot, who, body, measured, up, declared: declared.is_some(), threshold, weight });
        }
        slots.push(Slot { body_idx, face_offset: face_offsets[body_idx], ask, found: cached });
    }

    if !jobs.is_empty() {
        struct Read<'a>(&'a [Job<'a>]);
        // A finished shape is only read here; overhang's booleans and trial
        // meshes run on a `private_copy` of their own.
        // docs/DEV_GOTCHAS.md, "A sweep reads one shape from every core".
        unsafe impl Sync for Read<'_> {}
        impl Read<'_> {
            fn measure(&self, at: usize) -> Overhang {
                let job = &self.0[at];
                let who = &job.who;
                breadcrumb(&format!("{who}measuring overhang as it prints"));
                overhang::overhang(job.body, &job.measured.mesh, &job.measured.faces, job.up, job.declared, job.threshold)
            }
        }
        let read = Read(&jobs);
        let cores = at_once();
        let whole: usize = jobs.iter().map(|job| job.weight).sum();
        // A body heavier than a core's share runs first and alone so its
        // per-ceiling bridge analysis and split booleans get every core,
        // matching `serve/pairs.rs`.
        let heavy = |at: &usize| jobs[*at].weight * 2 > whole || (jobs.len() >= cores && jobs[*at].weight * cores > whole);
        let (first, rest): (Vec<usize>, Vec<usize>) = if one_at_a_time || jobs.len() < 2 {
            ((0..jobs.len()).collect(), Vec::new())
        } else {
            let (mut first, mut rest): (Vec<_>, Vec<_>) = (0..jobs.len()).partition(heavy);
            first.sort_by(|&a, &b| jobs[b].weight.cmp(&jobs[a].weight).then_with(|| a.cmp(&b)));
            // `side_by_side` takes the last job first: sort ascending by weight
            // so the heaviest bodies start first.
            rest.sort_by(|&a, &b| jobs[a].weight.cmp(&jobs[b].weight).then_with(|| b.cmp(&a)));
            if rest.len() < 2 {
                first.extend(rest);
                rest = Vec::new();
            }
            (first, rest)
        };
        let mut computed: Vec<(usize, Overhang)> = first.into_iter().map(|at| (at, read.measure(at))).collect();
        if !rest.is_empty() {
            computed.extend(side_by_side(rest, |at| (at, read.measure(at))));
        }
        for (at, found) in computed {
            let slot = &mut slots[jobs[at].slot];
            measures.keep_overhang(&bodies[slot.body_idx], &keys[slot.body_idx], slot.ask.clone(), &found);
            slot.found = Some(found);
        }
    }

    slots
        .into_iter()
        .map(|slot| {
            let mut found = slot.found.expect("every printed solid body was measured");
            // Kept per body, numbered from its own first face.
            for face in &mut found.down_faces {
                *face += slot.face_offset as u32;
            }
            found
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::backend::BuildCache;
    use crate::protocol::Request;
    use serde_json::{json, Value};

    fn run_reply(doc: &Value, cache: &mut BuildCache, one_at_a_time: bool) -> Value {
        let request: Request = serde_json::from_value(json!({
            "doc": doc,
            "deflection": 0.01,
            "step_path": null,
            "stl_path": null,
            "one_at_a_time": one_at_a_time,
        }))
        .unwrap();
        let mut reply = serde_json::to_value(super::super::run(request, cache)).unwrap();
        assert_eq!(reply["status"], "ok", "{reply}");
        reply.as_object_mut().unwrap().remove("timings");
        reply
    }

    /// Six bodies covering planar overhangs + support prism, bridges, split
    /// candidate, horizontal teardrop hole, a reference body skipped by
    /// overhang, and two bodies sharing base topology (a plate and a post
    /// unioned onto it).
    fn multi_body_overhang_doc(post_h: f64) -> Value {
        json!({"units": "mm", "root": 20, "nodes": [
            // 0..4: tee (planar underside + support volume + split candidate)
            {"op": "cuboid", "size": {"x": 20, "y": 20, "z": 2}, "tag": "plate"},
            {"op": "translate", "child": 0, "by": {"x": 0, "y": 0, "z": 9}},
            {"op": "cuboid", "size": {"x": 4, "y": 4, "z": 8}, "tag": "post"},
            {"op": "translate", "child": 2, "by": {"x": 0, "y": 0, "z": 4}},
            {"op": "union", "children": [1, 3], "blend": 0},

            // 5..10: bridge + lip (ceiling on two walls + cantilever lip)
            {"op": "cuboid", "size": {"x": 30, "y": 20, "z": 10}, "tag": "block"},
            {"op": "translate", "child": 5, "by": {"x": 40, "y": 0, "z": 5}},
            {"op": "cuboid", "size": {"x": 12, "y": 30, "z": 6}, "tag": "slot"},
            {"op": "translate", "child": 7, "by": {"x": 40, "y": 0, "z": 2}},
            {"op": "difference", "base": 6, "tools": [8], "blend": 0},
            {"op": "translate", "child": 0, "by": {"x": 40, "y": 0, "z": 0}},

            // 11..15: block with horizontal bore (teardrop candidate)
            {"op": "cuboid", "size": {"x": 20, "y": 12, "z": 16}, "tag": "housing"},
            {"op": "translate", "child": 11, "by": {"x": 85, "y": 0, "z": 8}},
            {"op": "cylinder", "r": 3, "h": 24, "tag": "bore"},
            {"op": "rotate", "child": 13, "axis": {"x": 0, "y": 1, "z": 0}, "degrees": 90},
            {"op": "translate", "child": 14, "by": {"x": 85, "y": 0, "z": 8}},
            {"op": "difference", "base": 12, "tools": [15], "blend": 0},

            // 17..19: shared base topology (shared_base + shared_tall)
            {"op": "cuboid", "size": {"x": 16, "y": 16, "z": 3}},
            {"op": "cuboid", "size": {"x": 6, "y": 6, "z": post_h}},
            {"op": "union", "children": [17, 18], "blend": 0},

            // 20: bodies list including a reference body in the middle to exercise face offsets
            {"op": "bodies", "bodies": [
                {"name": "tee", "child": 4},
                {"name": "fixture", "child": 10, "reference": true},
                {"name": "arch", "child": 9},
                {"name": "bored", "child": 16},
                {"name": "shared_base", "child": 17},
                {"name": "shared_tall", "child": 19}
            ]}
        ]})
    }

    /// Parallel multi-body overhang matches sequential overhang byte-for-byte
    /// (every `down_faces` index, `unsupported_mm2`, `bridges`, `support_mm3`,
    /// `split`, `teardrop`, order) and reuses cache entries on repeat calls and
    /// partial edits.
    #[test]
    fn parallel_overhang_matches_sequential_byte_for_byte_and_caches_hits() {
        let doc = multi_body_overhang_doc(12.0);
        let sequential = run_reply(&doc, &mut BuildCache::default(), true);
        let mut cache = BuildCache::default();
        let parallel = run_reply(&doc, &mut cache, false);

        // Byte-for-byte identical overhang JSON and full reply.
        assert_eq!(
            serde_json::to_string(&parallel["overhang"]).unwrap(),
            serde_json::to_string(&sequential["overhang"]).unwrap(),
            "parallel overhang must match sequential byte-for-byte"
        );
        assert_eq!(parallel, sequential);

        // Five printed bodies measured once (reference body `fixture` skipped).
        let overhangs = parallel["overhang"].as_array().unwrap();
        assert_eq!(overhangs.len(), 5);
        assert_eq!(cache.measures.overhangs, 5);
        assert!(overhangs[0]["support_mm3"].is_number(), "tee has support_mm3");
        assert!(!overhangs[1]["bridges"].as_array().unwrap().is_empty(), "arch has a bridge");
        assert!(overhangs[2]["teardrop"].is_object(), "bored has a teardrop");

        // Repeat call hits the cache for every body without re-running overhang.
        let repeat = run_reply(&doc, &mut cache, false);
        assert_eq!(cache.measures.overhangs, 5, "repeat call must reuse cached overhangs");
        assert_eq!(repeat, sequential);

        // Editing only `shared_tall` re-measures overhang for that one body alone.
        let edited = multi_body_overhang_doc(16.0);
        let warm_edited = run_reply(&edited, &mut cache, false);
        assert_eq!(cache.measures.overhangs, 6, "only the edited body misses overhang cache");
        assert_eq!(warm_edited, run_reply(&edited, &mut BuildCache::default(), true));
    }

    /// Drawing first and then finishing (`measure #1`: `finish_cached` +
    /// `overhangs_of` + `edge_finishes_of`) in parallel matches sequential
    /// byte-for-byte without re-meshing any body.
    #[test]
    fn parallel_measure_after_drawing_matches_sequential_byte_for_byte() {
        let doc = multi_body_overhang_doc(12.0);
        let measure_after_draw = |one_at_a_time: bool| {
            let mut cache = BuildCache::default();
            let draw_req: Request = serde_json::from_value(json!({
                "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
                "drawing": true, "pairs": "held", "one_at_a_time": one_at_a_time,
            }))
            .unwrap();
            let _ = super::super::run(draw_req, &mut cache);
            let meshed_after_draw = cache.measures.measured.len();
            let meas_req: Request = serde_json::from_value(json!({
                "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
                "drawing": false, "omit_mesh": true, "pairs": "held", "one_at_a_time": one_at_a_time,
            }))
            .unwrap();
            let mut reply = serde_json::to_value(super::super::run(meas_req, &mut cache)).unwrap();
            assert_eq!(reply["status"], "ok", "{reply}");
            reply.as_object_mut().unwrap().remove("timings");
            assert_eq!(cache.measures.measured.len(), meshed_after_draw, "finished without re-meshing");
            reply
        };
        let seq = measure_after_draw(true);
        let par = measure_after_draw(false);
        assert_eq!(
            serde_json::to_string(&par).unwrap(),
            serde_json::to_string(&seq).unwrap(),
            "parallel measure #1 must match sequential byte-for-byte"
        );
    }
}
