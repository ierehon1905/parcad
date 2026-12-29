//! Cache-level tests for persisted stopped motion-sweep frontiers and
//! previously-failing-unit-first scheduling in [`super::MeasureCache`].

use super::*;
use crate::protocol::{Motion, MotionReading, MotionSpec};

fn flap_and_posts_doc(post_c_x: f64, flap_len: f64) -> serde_json::Value {
    let mut nodes = Vec::new();
    let mut bodies = Vec::new();
    let post = [4.0, 4.0, 10.0];
    for (name, size, at) in [
        ("flap", [flap_len, 2.0, 10.0], [flap_len * 0.5, 0.0, 5.0]),
        ("a", post, [20.0, 0.0, 5.0]),
        ("b", post, [0.0, 20.0, 5.0]),
        ("c", post, [post_c_x, 0.0, 5.0]),
    ] {
        nodes.push(serde_json::json!({"op":"cuboid","size":{"x":size[0],"y":size[1],"z":size[2]}}));
        nodes.push(serde_json::json!({"op":"translate","child":nodes.len() - 1,"by":{"x":at[0],"y":at[1],"z":at[2]}}));
        bodies.push(serde_json::json!({"name":name,"child":nodes.len() - 1}));
    }
    nodes.push(serde_json::json!({"op":"bodies","bodies":bodies}));
    serde_json::json!({"units":"mm","root":nodes.len() - 1,"nodes":nodes})
}

fn flap_spec(against: &[&str]) -> MotionSpec {
    MotionSpec {
        body: "flap".into(),
        frame: None,
        motion: Motion::Turn { axis: [0.0, 0.0, 1.0], at: [0.0; 3], degrees: [0.0, 90.0] },
        against: against.iter().map(|&s| s.to_owned()).collect(),
        reading: MotionReading::Clear { at_least_mm: 0.3 },
    }
}

/// A unit that cannot finish in one tiny slice persists its frontier in
/// `MeasureCache::frontiers`, reports monotonic progress (`stalled == false`),
/// completes after several slices with the exact same `MotionMeasure` as an
/// unpaused sweep, and removes its frontier once promoted to `sweeps`.
#[test]
fn a_slow_unit_advances_its_frontier_without_stalling_and_matches_unpaused() {
    let doc = parcad_core::envelope::parse_doc(flap_and_posts_doc(6.0, 10.0)).unwrap();
    let mut cache = BuildCache::default();
    let part = backend::with_reuse(&mut cache, &doc, || backend::build_part(&doc)).unwrap();
    let spec = flap_spec(&["c"]);

    // Unpaused golden answer.
    let mut fresh = MeasureCache::default();
    let (motion::Folded::Measured(expected, _), true) =
        fresh.motions(&part, std::slice::from_ref(&spec), &[], None).unwrap()
    else {
        panic!("unpaused sweep must complete");
    };

    // Repeated slices capped at 2 measurements each must never stall, must
    // grow the cached frontier monotonically, and must match `expected`.
    let mut slices = 0usize;
    let mut prev_measurements = 0usize;
    let final_motions = loop {
        slices += 1;
        assert!(slices < 200, "did not converge in 200 slices");
        let (folded, progressed) = cache
            .measures
            .motions(&part, std::slice::from_ref(&spec), &[], Some(motion::Within::after_measurements(2)))
            .unwrap();
        match folded {
            motion::Folded::Waiting { swept, of, .. } => {
                assert_eq!((swept, of), (0, 1));
                assert!(progressed, "slice {slices} advanced the frontier, so stalled must be false");
                assert_eq!(cache.measures.frontiers.len(), 1, "paused frontier persisted");
                let now = cache.measures.frontiers.values().next().unwrap().frontier.measurements();
                assert!(now > prev_measurements, "frontier must advance: {now} vs {prev_measurements}");
                prev_measurements = now;

                // A zero-measurement slice makes no progress (`stalled == true`)
                // and must NOT drop the already-saved frontier.
                if slices == 1 {
                    let (zero_folded, zero_progressed) = cache
                        .measures
                        .motions(&part, std::slice::from_ref(&spec), &[], Some(motion::Within::after_measurements(0)))
                        .unwrap();
                    assert!(matches!(zero_folded, motion::Folded::Waiting { swept: 0, of: 1, .. }));
                    assert!(!zero_progressed, "zero-measurement slice made no progress");
                    assert_eq!(cache.measures.frontiers.values().next().unwrap().frontier.measurements(), prev_measurements);
                }
            }
            motion::Folded::Measured(motions, _) => {
                assert!(progressed);
                break motions;
            }
        }
    };
    assert!(slices >= 3, "should have required multiple slices, got {slices}");
    assert!(cache.measures.frontiers.is_empty(), "completed unit must remove its frontier");
    assert_eq!(cache.measures.sweeps.len(), 1, "completed unit promoted to sweeps");
    assert_eq!(
        serde_json::to_value(&final_motions).unwrap(),
        serde_json::to_value(&expected).unwrap(),
        "resumed sweep must equal unpaused sweep exactly"
    );
}

/// Unused frontiers are evicted by `MeasureCache::turn(keep)` alongside
/// completed sweeps.
#[test]
fn unused_frontiers_are_evicted_on_turn() {
    let doc = parcad_core::envelope::parse_doc(flap_and_posts_doc(6.0, 10.0)).unwrap();
    let mut cache = BuildCache::default();
    let part = backend::with_reuse(&mut cache, &doc, || backend::build_part(&doc)).unwrap();
    let spec = flap_spec(&["c"]);
    let (folded, progressed) = cache
        .measures
        .motions(&part, std::slice::from_ref(&spec), &[], Some(motion::Within::after_measurements(2)))
        .unwrap();
    assert!(matches!(folded, motion::Folded::Waiting { .. }) && progressed);
    assert_eq!(cache.measures.frontiers.len(), 1);
    cache.measures.turn(1);
    assert_eq!(cache.measures.frontiers.len(), 1, "kept through one turn");
    cache.measures.turn(1);
    assert!(cache.measures.frontiers.is_empty(), "evicted after two unused turns");
}

/// A unit that failed on the prior build is scheduled first when all units
/// are re-swept after an edit, without changing the final folded answer.
#[test]
fn a_previously_failing_unit_is_swept_first_after_an_edit() {
    let run_perceive = |doc: &serde_json::Value, cache: &mut BuildCache, within: serde_json::Value| {
        let request: Request = serde_json::from_value(serde_json::json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
            "perceive": {"motions": [{
                "body": "flap", "against": ["a", "b", "c"],
                "motion": {"kind": "turn", "axis": [0, 0, 1], "at": [0, 0, 0], "degrees": [0, 90]},
                "reading": {"kind": "clear", "at_least_mm": 0.3},
            }], "motions_within": within},
        }))
        .unwrap();
        let reply = serde_json::to_value(run(request, cache)).unwrap();
        assert_eq!(reply["status"], "perceived", "{reply}");
        reply
    };

    // Build 1: post `c` stands in the flap's path (fails); `a` and `b` clear.
    let mut cache = BuildCache::default();
    let initial = run_perceive(&flap_and_posts_doc(6.0, 10.0), &mut cache, serde_json::Value::Null);
    assert!(initial["motions"][0]["deepest"].is_object(), "c should hit flap: {initial}");
    assert!(cache.measures.took.iter().any(|(ctx, last)| ctx.contains("\"c\"") && last.failed));
    assert!(cache.measures.took.iter().any(|(ctx, last)| ctx.contains("\"a\"") && !last.failed));

    // Build 2: edit `flap` length so all three pairs' keys change, and run one
    // unit per slice (`soft_ms: 0`). The previously failing pair (`c`) must be
    // the one swept first!
    let edited = flap_and_posts_doc(6.0, 10.5);
    let one_each = serde_json::json!({"soft_ms": 0, "hard_ms": 600_000});
    let before_keys: std::collections::HashSet<_> = cache.measures.sweeps.keys().cloned().collect();
    let step1 = run_perceive(&edited, &mut cache, one_each.clone());
    assert_eq!(step1["motions_left"], serde_json::json!({"swept": 1, "of": 3, "stalled": false}));
    // It fails the check whatever `a` and `b` find, so the answer says so before they are in.
    let so_far = &step1["motions_so_far"][0];
    assert_eq!(so_far["deepest"]["against"], "c", "{step1}");
    assert!(so_far["certified_above_mm"].is_null(), "nothing holds with two pairs out: {step1}");
    let added: Vec<String> = cache
        .measures
        .sweeps
        .keys()
        .filter(|k| !before_keys.contains(*k))
        .map(|(ctx, _, _)| ctx.clone())
        .collect();
    assert_eq!(added.len(), 1);
    assert!(added[0].contains("\"c\""), "expected previously failing pair c first, got {added:?}");

    // Finish the remaining two slices and confirm the reply matches a cold cache.
    let step2 = run_perceive(&edited, &mut cache, one_each.clone());
    assert_eq!(step2["motions_left"], serde_json::json!({"swept": 2, "of": 3, "stalled": false}));
    let done = run_perceive(&edited, &mut cache, one_each);
    assert!(done.get("motions_left").is_none(), "{done}");
    assert_eq!(done, run_perceive(&edited, &mut BuildCache::default(), serde_json::Value::Null));
}
