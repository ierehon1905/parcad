//! Tests for per-body thickness & holes caching in `MeasureCache::perceive`.

use super::*;
use crate::protocol::{Perceive, ThicknessSpec};
use serde_json::{json, Value};

/// Three bodies with bores and tags: a drilled block, a peg in its bore, and a
/// drilled plate. `peg_r` edits only the peg, and leaves the part its size; `block_tag` renames the block's tag;
/// `padding` inserts unused nodes ahead of everything to renumber nodes.
fn three_bodies_with_holes(peg_r: f64, block_tag: &str, padding: usize) -> Value {
    let mut nodes: Vec<Value> = (0..padding).map(|_| json!({"op": "sphere", "r": 1})).collect();
    let at = |i: usize| padding + i;
    nodes.extend([
        json!({"op": "cuboid", "size": {"x": 20, "y": 20, "z": 10}, "tag": block_tag}),
        json!({"op": "cylinder", "r": 3, "h": 16, "tag": "bore"}),
        json!({"op": "difference", "base": at(0), "tools": [at(1)], "blend": 0}),
        json!({"op": "cylinder", "r": peg_r, "h": 12, "tag": "peg"}),
        json!({"op": "translate", "child": at(3), "by": {"x": 0, "y": 0, "z": 0}}),
        json!({"op": "cuboid", "size": {"x": 16, "y": 16, "z": 2}, "tag": "plate"}),
        json!({"op": "cylinder", "r": 2, "h": 10, "tag": "slot_bore"}),
        json!({"op": "difference", "base": at(5), "tools": [at(6)], "blend": 0}),
        json!({"op": "translate", "child": at(7), "by": {"x": -25, "y": 0, "z": 0}}),
        json!({"op": "bodies", "bodies": [
            {"name": "block", "child": at(2)},
            {"name": "peg", "child": at(4)},
            {"name": "plate", "child": at(8)},
        ]}),
    ]);
    json!({"units": "mm", "root": nodes.len() - 1, "nodes": nodes})
}

fn perceive_reply(doc: &Value, cache: &mut BuildCache, threshold_mm: Option<f64>) -> Value {
    let request: Request = serde_json::from_value(json!({
        "doc": doc,
        "deflection": 0.01,
        "step_path": null,
        "stl_path": null,
        "perceive": {
            "thickness": { "max_samples": 6000, "threshold_mm": threshold_mm },
            "holes": true,
        },
    }))
    .unwrap();
    let reply = serde_json::to_value(run(request, cache)).unwrap();
    assert_eq!(reply["status"], "perceived", "{reply}");
    reply
}

/// Multi-body part edited in 1 body re-sweeps thickness and holes ONLY for the
/// edited body, hits cache for the unchanged bodies, and matches a fresh worker
/// byte-for-byte across unchanged, 1-body geometry edit, node renumbering, and
/// tag-rename edits.
#[test]
fn per_body_thickness_and_holes_cache_re_sweeps_only_the_edited_body() {
    let base = three_bodies_with_holes(2.0, "block", 0);
    let mut cache = BuildCache::default();

    // Cold run: all 3 bodies swept for thickness and holes.
    let cold = perceive_reply(&base, &mut cache, Some(1.2));
    assert_eq!(cache.measures.perceive.thickness_sweeps.len(), 3);
    assert_eq!(cache.measures.perceive.thickness_hits, 0);
    assert_eq!(cache.measures.perceive.hole_sweeps.len(), 3);
    assert_eq!(cache.measures.perceive.hole_hits, 0);
    assert_eq!(cold, perceive_reply(&base, &mut BuildCache::default(), Some(1.2)));

    // Repeat unchanged: 0 new sweeps, 3 thickness hits + 3 hole hits, byte-for-byte identical.
    let repeat = perceive_reply(&base, &mut cache, Some(1.2));
    assert_eq!(cache.measures.perceive.thickness_sweeps.len(), 3);
    assert_eq!(cache.measures.perceive.thickness_hits, 3);
    assert_eq!(cache.measures.perceive.hole_sweeps.len(), 3);
    assert_eq!(cache.measures.perceive.hole_hits, 3);
    assert_eq!(repeat, cold);

    // 1-body geometry edit (peg radius 2.0 -> 2.4): only `peg` re-sweeps thickness & holes!
    let edited = three_bodies_with_holes(2.4, "block", 0);
    let warm_edit = perceive_reply(&edited, &mut cache, Some(1.2));
    assert_eq!(
        cache.measures.perceive.thickness_sweeps[3..],
        [Some("peg".to_owned())],
        "only the edited body should re-sweep thickness"
    );
    assert_eq!(cache.measures.perceive.thickness_hits, 5, "block and plate hit cache");
    assert_eq!(
        cache.measures.perceive.hole_sweeps[3..],
        [Some("peg".to_owned())],
        "only the edited body should re-sweep holes"
    );
    assert_eq!(cache.measures.perceive.hole_hits, 5, "block and plate hit cache");
    let fresh_edit = perceive_reply(&edited, &mut BuildCache::default(), Some(1.2));
    assert_eq!(warm_edit, fresh_edit, "warm 1-body edit must match fresh worker identically");

    // Node renumbering (padding = 3): 0 new sweeps, all 3 bodies hit cache, byte-for-byte identical.
    let renumbered = three_bodies_with_holes(2.4, "block", 3);
    let warm_renumbered = perceive_reply(&renumbered, &mut cache, Some(1.2));
    assert_eq!(cache.measures.perceive.thickness_sweeps.len(), 4, "renumbering must not re-sweep");
    assert_eq!(cache.measures.perceive.thickness_hits, 8);
    assert_eq!(cache.measures.perceive.hole_sweeps.len(), 4);
    assert_eq!(cache.measures.perceive.hole_hits, 8);
    assert_eq!(warm_renumbered, perceive_reply(&renumbered, &mut BuildCache::default(), Some(1.2)));

    // Tag-rename edit (`block` -> `housing`): `BuildCache` rebuilds `block` because
    // the node tag is part of `build_key`, while `peg` and `plate` hit cache, and
    // the warm reply is byte-for-byte identical to a fresh worker.
    let renamed = three_bodies_with_holes(2.4, "housing", 3);
    let warm_renamed = perceive_reply(&renamed, &mut cache, Some(1.2));
    assert_eq!(cache.measures.perceive.thickness_sweeps[4..], [Some("block".to_owned())]);
    assert_eq!(cache.measures.perceive.thickness_hits, 10, "peg and plate hit cache");
    assert_eq!(cache.measures.perceive.hole_sweeps[4..], [Some("block".to_owned())]);
    assert_eq!(cache.measures.perceive.hole_hits, 10);
    let fresh_renamed = perceive_reply(&renamed, &mut BuildCache::default(), Some(1.2));
    assert_eq!(warm_renamed, fresh_renamed, "warm tag-rename must match fresh worker identically");
}

/// Tag-rename on a thin wall refreshes `tags` and `opposite_tags` both through
/// full worker requests AND when re-tagging a cached `Shape` directly on read.
#[test]
fn tag_rename_refreshes_tags_on_cached_thin_wall_findings() {
    let part_doc = |tag: &str| {
        json!({"units": "mm", "root": 3, "nodes": [
            {"op": "cuboid", "size": {"x": 20, "y": 20, "z": 0.6}, "tag": tag},
            {"op": "cuboid", "size": {"x": 10, "y": 10, "z": 10}, "tag": "cube"},
            {"op": "translate", "child": 1, "by": {"x": 30, "y": 0, "z": 0}},
            {"op": "bodies", "bodies": [{"name": "thin", "child": 0}, {"name": "thick", "child": 2}]},
        ]})
    };
    let mut cache = BuildCache::default();
    let first = perceive_reply(&part_doc("old_skin"), &mut cache, Some(1.0));
    assert_eq!(first["thickness"]["min"]["tags"], json!(["old_skin"]));
    assert_eq!(first["thickness"]["min"]["opposite_tags"], json!(["old_skin"]));

    let second = perceive_reply(&part_doc("new_skin"), &mut cache, Some(1.0));
    assert_eq!(cache.measures.perceive.thickness_sweeps[2..], [Some("thin".to_owned())]);
    assert_eq!(cache.measures.perceive.thickness_hits, 1, "thick hit cache");
    assert_eq!(second["thickness"]["min"]["tags"], json!(["new_skin"]));
    assert_eq!(second["thickness"]["min"]["opposite_tags"], json!(["new_skin"]));
    assert_eq!(second, perceive_reply(&part_doc("new_skin"), &mut BuildCache::default(), Some(1.0)));

    // Direct `perceive_cached` re-tag check on the exact same `Shape` + key:
    // 0 new sweeps and every cached sample carries the new face tags.
    let doc: parcad_core::graph::Doc = serde_json::from_value(part_doc("alpha")).unwrap();
    let built = backend::build_part(&doc).unwrap();
    let mut bodies = perceive::bodies_of(&built);
    let keys = vec![Some("thin-key".to_owned()), Some("thick-key".to_owned())];
    let spec = Perceive {
        thickness: Some(ThicknessSpec { max_samples: 4000, threshold_mm: Some(1.0) }),
        holes: true,
        ..Default::default()
    };
    let mut pcache = perceive::PerceiveCache::default();
    let r_alpha = perceive::perceive_cached(&bodies, &keys, &spec, &mut pcache).unwrap();
    assert_eq!(r_alpha.thickness.as_ref().unwrap().min.as_ref().unwrap().tags, ["alpha"]);
    assert_eq!(pcache.thickness_sweeps.len(), 2);

    // Mutate `face_tags` on the exact same `Shape` and call `perceive_cached` again.
    for tags in &mut bodies[0].face_tags {
        for t in tags {
            if t == "alpha" {
                *t = "beta".to_owned();
            }
        }
    }
    let r_beta = perceive::perceive_cached(&bodies, &keys, &spec, &mut pcache).unwrap();
    assert_eq!(pcache.thickness_sweeps.len(), 2, "must hit cache without re-sweeping");
    assert_eq!(pcache.thickness_hits, 2);
    let min_beta = r_beta.thickness.as_ref().unwrap().min.as_ref().unwrap();
    assert_eq!(min_beta.tags, ["beta"]);
    assert_eq!(min_beta.opposite_tags, ["beta"]);
    let fresh_beta = perceive::perceive(&bodies, &spec).unwrap();
    assert_eq!(serde_json::to_value(&r_beta).unwrap(), serde_json::to_value(&fresh_beta).unwrap());
}

/// Changing `threshold_mm` or editing the globally thinnest body updates `reach`
/// and matches a fresh worker identically.
#[test]
fn threshold_and_reach_changes_match_fresh_worker_identically() {
    let part = |plate_z: f64| {
        json!({"units": "mm", "root": 3, "nodes": [
            {"op": "cuboid", "size": {"x": 20, "y": 20, "z": plate_z}, "tag": "plate"},
            {"op": "cuboid", "size": {"x": 10, "y": 10, "z": 10}, "tag": "cube"},
            {"op": "translate", "child": 1, "by": {"x": 30, "y": 0, "z": 0}},
            {"op": "bodies", "bodies": [{"name": "plate", "child": 0}, {"name": "cube", "child": 2}]},
        ]})
    };
    let mut cache = BuildCache::default();
    let r1 = perceive_reply(&part(3.0), &mut cache, Some(0.8));
    assert_eq!(r1, perceive_reply(&part(3.0), &mut BuildCache::default(), Some(0.8)));

    // Thinning `plate` from 3.0 -> 1.5 lowers global `reach` from 3.0 -> 1.5:
    // `cube` still hits Phase 1 cache, re-checks Phase 2 at new reach, and matches fresh!
    let r2 = perceive_reply(&part(1.5), &mut cache, Some(0.8));
    assert_eq!(cache.measures.perceive.thickness_hits, 1, "cube hits base cache");
    assert_eq!(r2, perceive_reply(&part(1.5), &mut BuildCache::default(), Some(0.8)));

    // Asking with a different threshold (None) matches fresh identically.
    let r3 = perceive_reply(&part(1.5), &mut cache, None);
    assert_eq!(r3, perceive_reply(&part(1.5), &mut BuildCache::default(), None));
}

/// Eviction: unused thickness & hole cache entries are dropped after `keep` turns.
#[test]
fn perceive_cache_entries_evict_with_measure_cache_turns() {
    let mut cache = BuildCache::default();
    perceive_reply(&three_bodies_with_holes(2.0, "block", 0), &mut cache, Some(1.2));
    assert_eq!(cache.measures.perceive.thickness_sweeps.len(), 3);
    assert_eq!(cache.measures.perceive.hole_sweeps.len(), 3);

    let cube = |x: f64| json!({"units": "mm", "root": 0, "nodes": [{"op": "cuboid", "size": {"x": x, "y": 4, "z": 4}}]});
    for x in [4.0, 5.0, 6.0] {
        perceive_reply(&cube(x), &mut cache, Some(1.2));
    }
    // Returning to the original 3-body part after 3 other documents must miss cache (evicted).
    let hits_before = cache.measures.perceive.thickness_hits;
    let hole_hits_before = cache.measures.perceive.hole_hits;
    perceive_reply(&three_bodies_with_holes(2.0, "block", 0), &mut cache, Some(1.2));
    assert_eq!(cache.measures.perceive.thickness_hits, hits_before, "evicted entries must not hit");
    assert_eq!(cache.measures.perceive.hole_hits, hole_hits_before, "evicted hole entries must not hit");
}

/// A 120 mm turned handle whose smooth waist, `at` mm up, is 3.2 mm thick, and
/// `washers` beside it. One curved face faces itself across the waist, so only
/// samples find it: no search between two faces does.
fn waisted_handle(at: f64, washers: usize) -> Value {
    let mut nodes = vec![json!({"op": "revolve", "tag": "handle", "profile": [
        [0, 0], [12, 0],
        {"spline": [[9, at - 15.0], [4, at - 6.0], [1.6, at], [4, at + 6.0], [9, at + 15.0], [12, 120]]},
        [0, 120],
    ]})];
    let mut bodies = vec![json!({"name": "handle", "child": 0})];
    for i in 0..washers {
        let first = nodes.len();
        nodes.extend([
            json!({"op": "cylinder", "r": 4, "h": 2}),
            json!({"op": "cylinder", "r": 2, "h": 6}),
            json!({"op": "difference", "base": first, "tools": [first + 1], "blend": 0}),
            json!({"op": "translate", "child": first + 2, "by": {"x": 40 + 12 * (i % 10), "y": 12 * (i / 10), "z": 1}}),
        ]);
        bodies.push(json!({"name": format!("washer{i}"), "child": first + 3}));
    }
    nodes.push(json!({"op": "bodies", "bodies": bodies}));
    json!({"units": "mm", "root": nodes.len() - 1, "nodes": nodes})
}

/// A body is sampled as finely as the part it belongs to allows, whatever
/// number of small bodies stand beside it: shared out by the body, the samples
/// left the handle so few that its waist was missed among 13 bodies.
#[test]
fn a_thin_waist_is_found_among_a_dozen_small_bodies() {
    let reply = perceive_reply(&waisted_handle(60.0, 12), &mut BuildCache::default(), Some(3.5));
    let spots = reply["thickness"]["thin_spots"].as_array().unwrap();
    let waist = spots.iter().find(|spot| spot["body"] == "handle" && spot["kind"] != "edge");
    let measured = waist.unwrap_or_else(|| panic!("{spots:?}"))["thickness_mm"].as_f64().unwrap();
    assert!((3.0..3.5).contains(&measured), "{measured}");
}

/// An edit that moves the part to another step of the spacing ladder sweeps
/// every body again, and one that does not sweeps only its own: either way the
/// reply is a fresh worker's.
#[test]
fn a_kept_sweep_is_read_only_at_the_spacing_the_part_has_now() {
    let mut cache = BuildCache::default();
    let mut reply = |peg_r: f64| {
        let part = three_bodies_with_holes(peg_r, "block", 0);
        let swept_before = cache.measures.perceive.thickness_sweeps.len();
        let warm = perceive_reply(&part, &mut cache, Some(1.2));
        assert_eq!(warm, perceive_reply(&part, &mut BuildCache::default(), Some(1.2)), "peg {peg_r}");
        let swept = cache.measures.perceive.thickness_sweeps.len() - swept_before;
        (warm["thickness"]["spacing_mm"].as_f64().unwrap(), swept)
    };
    let (first, _) = reply(2.0);
    assert_eq!(reply(2.4), (first, 1), "the peg alone");
    let (coarser, swept) = reply(2.5);
    assert!(coarser > first, "a thicker peg takes samples from the rest");
    assert_eq!(swept, 3, "nothing kept is at {coarser} mm");
}

/// The print check and a `wall` check sweep one part at two thresholds: each
/// finds its own sweep again, and with more thresholds than are kept, asked for
/// in turn, most still do.
#[test]
fn sweeps_at_several_thresholds_are_kept_side_by_side() {
    let part = three_bodies_with_holes(2.0, "block", 0);
    let mut cache = BuildCache::default();
    let mut swept = |threshold: f64| {
        let before = cache.measures.perceive.thickness_sweeps.len();
        let warm = perceive_reply(&part, &mut cache, Some(threshold));
        assert_eq!(warm, perceive_reply(&part, &mut BuildCache::default(), Some(threshold)), "at {threshold}");
        cache.measures.perceive.thickness_sweeps.len() - before
    };
    let six = [1.2, 1.5, 2.0, 2.5, 3.0, 3.5];
    assert_eq!(six.map(&mut swept), [3; 6]);
    assert_eq!(six.map(&mut swept), [0, 0, 0, 0, 3, 3]);
}
