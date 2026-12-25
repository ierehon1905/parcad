//! Kernel unit tests for Phase 4B:
//! - `FrameAim` (`toward` / `awayFrom` with optional `up`, zero-distance & parallel-up refusals)
//! - `PlacementAnchor::MateFrame` options (`gap`, `turn`, `flush`) on solids and groups
//! - `Op::SelectBody` (`at`, `in`, `size`, `nearest`, ties, single-solid refusal, lineage & cache)
//! - `treat_before_cuts` audit invariants (anchors, `FaceMakers`, `FrameRef`, and exact `generatedBy`)

use super::*;

fn faces_with_makers(shape: &Shape, made_by: &[Vec<Vec<u32>>], body: Option<&str>) -> Vec<crate::protocol::FaceSummary> {
    let mut faces = crate::perceive::describe_faces(shape);
    for (face, makers) in faces.iter_mut().zip(made_by) {
        face.made_by = makers.clone();
        face.body = body.map(str::to_owned);
    }
    faces
}

#[test]
fn frame_aim_toward_away_and_custom_up_resolve_and_refuse_degenerate() {
    // Post A at (-20, 0, 5) height 10 (top face at (-20, 0, 10));
    // Post B at (20, 0, 15) height 20 (top face at (20, 0, 25)).
    // Delta = (40, 0, 15), length = sqrt(1600 + 225) = sqrt(1825) = 42.7200187...
    // Placing a length-42.72 cylinder with anchor "bottom" at A.top.toward(B.top)
    // must reach from (-20, 0, 10) to (20, 0, 25).
    let len = (40.0_f64 * 40.0 + 15.0 * 15.0).sqrt();
    let doc = graph(serde_json::json!({
        "units": "mm",
        "root": 6,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10.0, "y": 10.0, "z": 10.0 } },
            { "op": "translate", "child": 0, "by": { "x": -20.0, "y": 0.0, "z": 5.0 } },
            { "op": "cuboid", "size": { "x": 10.0, "y": 10.0, "z": 20.0 } },
            { "op": "translate", "child": 2, "by": { "x": 20.0, "y": 0.0, "z": 15.0 } },
            { "op": "cylinder", "r": 2.0, "h": len },
            {
                "op": "place",
                "child": 4,
                "target": {
                    "kind": "transform",
                    "base": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } },
                    "aim": {
                        "target": { "kind": "of_face", "shape": 3, "selector": { "facing": "+z" } }
                    }
                },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            { "op": "bodies", "bodies": [{ "name": "a", "child": 1 }, { "name": "b", "child": 3 }, { "name": "strut", "child": 5 }] }
        ]
    }));
    let part = build_part(&doc).expect("symbolic toward strut builds");
    let (_, strut_com) = part.bodies[2].shape.volume_properties();
    assert!((strut_com.x - 0.0).abs() < 1e-5, "com={strut_com:?}");
    assert!((strut_com.y - 0.0).abs() < 1e-5, "com={strut_com:?}");
    assert!((strut_com.z - 17.5).abs() < 1e-5, "com={strut_com:?}");

    // AwayFrom + custom `up`: origin (10, 0, 0) awayFrom (10, 0, -10) -> +Z, with up: "+y" -> x=+X, y=+Y.
    let away_doc = graph(serde_json::json!({
        "units": "mm",
        "root": 1,
        "nodes": [
            { "op": "cuboid", "size": { "x": 8.0, "y": 4.0, "z": 10.0 } },
            {
                "op": "place",
                "child": 0,
                "target": {
                    "kind": "transform",
                    "base": { "kind": "world", "origin": [10.0, 0.0, 0.0], "x": [1.0, 0.0, 0.0], "y": [0.0, 1.0, 0.0], "z": [0.0, 0.0, 1.0] },
                    "aim": { "target": [10.0, 0.0, -10.0], "away": true, "up": "+y" }
                },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            }
        ]
    }));
    let away = build_part(&away_doc).expect("awayFrom with custom up builds");
    let (lo, hi) = away.shape.bounds_optimal().unwrap();
    assert!((lo.x - 6.0).abs() < 1e-6 && (hi.x - 14.0).abs() < 1e-6, "bounds={lo:?}..{hi:?}");
    assert!((lo.y - -2.0).abs() < 1e-6 && (hi.y - 2.0).abs() < 1e-6, "bounds={lo:?}..{hi:?}");
    assert!((lo.z - 0.0).abs() < 1e-6 && (hi.z - 10.0).abs() < 1e-6, "bounds={lo:?}..{hi:?}");

    // Refusal: zero distance
    let zero_doc = graph(serde_json::json!({
        "units": "mm",
        "root": 1,
        "nodes": [
            { "op": "cuboid", "size": { "x": 4.0, "y": 4.0, "z": 4.0 } },
            {
                "op": "place",
                "child": 0,
                "target": {
                    "kind": "transform",
                    "base": { "kind": "world", "origin": [5.0, 0.0, 0.0], "x": [1.0, 0.0, 0.0], "y": [0.0, 1.0, 0.0], "z": [0.0, 0.0, 1.0] },
                    "aim": { "target": [5.0, 0.0, 0.0] }
                }
            }
        ]
    }));
    let err = build_part(&zero_doc).err().expect("must refuse zero distance").to_string();
    assert!(err.contains("coincides"), "err={err}");

    // Refusal: parallel up
    let parallel_doc = graph(serde_json::json!({
        "units": "mm",
        "root": 1,
        "nodes": [
            { "op": "cuboid", "size": { "x": 4.0, "y": 4.0, "z": 4.0 } },
            {
                "op": "place",
                "child": 0,
                "target": {
                    "kind": "transform",
                    "base": { "kind": "world", "origin": [0.0, 0.0, 0.0], "x": [1.0, 0.0, 0.0], "y": [0.0, 1.0, 0.0], "z": [0.0, 0.0, 1.0] },
                    "aim": { "target": [0.0, 0.0, 15.0], "up": "+z" }
                }
            }
        ]
    }));
    let err = build_part(&parallel_doc).err().expect("must refuse parallel up").to_string();
    assert!(err.contains("parallel"), "err={err}");
}

#[test]
fn mate_options_gap_turn_and_flush_work_on_solids_and_groups() {
    // Base 40x30x10 at z in [0, 10].
    // Lid 20x10x4 mated opposing (-z onto +z) with gap=0.5, turn=90 -> x span 10 ([-5,5]), y span 20 ([-10,10]), z in [10.5, 14.5].
    // Button 12x6x4 mated flush (+z onto +z) with gap=1.0 -> x in [-6,6], y in [-3,3], z in [7, 11].
    let doc = graph(serde_json::json!({
        "units": "mm",
        "root": 6,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40.0, "y": 30.0, "z": 10.0 } },
            { "op": "translate", "child": 0, "by": { "x": 0.0, "y": 0.0, "z": 5.0 } },
            { "op": "cuboid", "size": { "x": 20.0, "y": 10.0, "z": 4.0 } },
            {
                "op": "place",
                "child": 2,
                "target": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } },
                "anchor": {
                    "kind": "mate_frame",
                    "frame": { "kind": "of_face", "shape": 2, "selector": { "facing": "-z" } },
                    "gap": 0.5,
                    "turn": 90.0
                }
            },
            { "op": "cuboid", "size": { "x": 12.0, "y": 6.0, "z": 4.0 } },
            {
                "op": "place",
                "child": 4,
                "target": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } },
                "anchor": {
                    "kind": "mate_frame",
                    "frame": { "kind": "of_face", "shape": 4, "selector": { "facing": "+z" } },
                    "gap": 1.0,
                    "flush": true
                }
            },
            { "op": "bodies", "bodies": [{ "name": "base", "child": 1 }, { "name": "lid", "child": 3 }, { "name": "btn", "child": 5 }] }
        ]
    }));
    let part = build_part(&doc).expect("mate options build");
    let (lid_lo, lid_hi) = part.bodies[1].shape.bounds_optimal().unwrap();
    assert!((lid_hi.x - lid_lo.x - 10.0).abs() < 1e-6, "lid turned 90: {lid_lo:?}..{lid_hi:?}");
    assert!((lid_hi.y - lid_lo.y - 20.0).abs() < 1e-6, "lid turned 90: {lid_lo:?}..{lid_hi:?}");
    assert!((lid_lo.z - 10.5).abs() < 1e-6 && (lid_hi.z - 14.5).abs() < 1e-6, "lid gap 0.5: {lid_lo:?}..{lid_hi:?}");

    let (btn_lo, btn_hi) = part.bodies[2].shape.bounds_optimal().unwrap();
    assert!((btn_lo.z - 7.0).abs() < 1e-6 && (btn_hi.z - 11.0).abs() < 1e-6, "btn flush + gap 1: {btn_lo:?}..{btn_hi:?}");
}

#[test]
fn select_body_picks_by_direction_frame_size_nearest_and_refuses_ties_or_single_solid() {
    // Three separated boxes united into a multi-piece compound:
    //   left:   at (-20, 0, 0), size 4x4x4 (vol 64)
    //   middle: at (0, 0, 0),   size 10x10x10 (vol 1000)
    //   right:  at (20, 0, 0),  size 6x6x6 (vol 216)
    let make_doc = |selector: serde_json::Value, shift_x: f64| {
        graph(serde_json::json!({
            "units": "mm",
            "root": 8,
            "nodes": [
                { "op": "cuboid", "size": { "x": 4.0, "y": 4.0, "z": 4.0 }, "tag": "small" },
                { "op": "translate", "child": 0, "by": { "x": -20.0, "y": 0.0, "z": 0.0 } },
                { "op": "cuboid", "size": { "x": 10.0, "y": 10.0, "z": 10.0 }, "tag": "big" },
                { "op": "cuboid", "size": { "x": 6.0, "y": 6.0, "z": 6.0 }, "tag": "med" },
                { "op": "translate", "child": 3, "by": { "x": 20.0, "y": 0.0, "z": 0.0 } },
                { "op": "union", "children": [1, 2, 4], "blend": 0.0 },
                { "op": "select_body", "child": 5, "selector": selector },
                { "op": "translate", "child": 6, "by": { "x": shift_x, "y": 0.0, "z": 0.0 } },
                { "op": "bodies", "bodies": [{ "name": "picked", "child": 7 }] }
            ]
        }))
    };

    let right = build_part(&make_doc(serde_json::json!({ "at": "+x" }), 0.0)).unwrap();
    assert!((right.bodies[0].shape.signed_volume() - 216.0).abs() < 1e-4);

    let largest = build_part(&make_doc(serde_json::json!({ "size": "largest" }), 0.0)).unwrap();
    assert!((largest.bodies[0].shape.signed_volume() - 1000.0).abs() < 1e-4);

    let smallest = build_part(&make_doc(serde_json::json!({ "size": "smallest" }), 0.0)).unwrap();
    assert!((smallest.bodies[0].shape.signed_volume() - 64.0).abs() < 1e-4);

    // Nearest must still select the (-20, 0, 0) piece even when wrapped in an outer translate(+100, 0, 0)!
    let near_shifted = build_part(&make_doc(serde_json::json!({ "nearest": [-18.0, 0.0, 0.0] }), 100.0)).unwrap();
    assert!((near_shifted.bodies[0].shape.signed_volume() - 64.0).abs() < 1e-4);
    let (_, com) = near_shifted.bodies[0].shape.volume_properties();
    assert!((com.x - 80.0).abs() < 1e-5, "com={com:?}");

    // Verify FaceMakers & made_by_faults pass cleanly on SelectBody!
    let faults = crate::protocol::made_by_faults(
        &make_doc(serde_json::json!({ "at": "+x" }), 0.0),
        &faces_with_makers(&right.bodies[0].shape, &right.names[0].made_by, Some("picked")),
    );
    assert!(faults.is_empty(), "faults={faults:?}");

    // Tie refusal: all 3 pieces share z = 0, so `{ at: "+z" }` ties across all 3!
    let tie_err = build_part(&make_doc(serde_json::json!({ "at": "+z" }), 0.0))
        .err()
        .expect("must refuse tie")
        .to_string();
    assert!(tie_err.contains("tied ambiguously") && tie_err.contains("3 of 3"), "err={tie_err}");

    // Combining `{ at: "+z", size: "largest" }` breaks the z tie cleanly!
    let broken = build_part(&make_doc(serde_json::json!({ "at": "+z", "size": "largest" }), 0.0)).unwrap();
    assert!((broken.bodies[0].shape.signed_volume() - 1000.0).abs() < 1e-4);

    // Single-solid refusal
    let single = graph(serde_json::json!({
        "units": "mm",
        "root": 1,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10.0, "y": 10.0, "z": 10.0 } },
            { "op": "select_body", "child": 0, "selector": { "size": "largest" } }
        ]
    }));
    let single_err = build_part(&single).err().expect("must refuse single solid").to_string();
    assert!(single_err.contains("single solid"), "err={single_err}");

    // BuildCache hit across renumbering (with dummy unused node 0 shifting all IDs by +1).
    let d1 = graph(serde_json::json!({
        "units": "mm",
        "root": 6,
        "nodes": [
            { "op": "cuboid", "size": { "x": 4.0, "y": 4.0, "z": 4.0 } },
            { "op": "translate", "child": 0, "by": { "x": -20.0, "y": 0.0, "z": 0.0 } },
            { "op": "cuboid", "size": { "x": 10.0, "y": 10.0, "z": 10.0 } },
            { "op": "cuboid", "size": { "x": 6.0, "y": 6.0, "z": 6.0 } },
            { "op": "translate", "child": 3, "by": { "x": 20.0, "y": 0.0, "z": 0.0 } },
            { "op": "union", "children": [1, 2, 4], "blend": 0.0 },
            { "op": "select_body", "child": 5, "selector": { "at": "+x" } }
        ]
    }));
    let d2 = graph(serde_json::json!({
        "units": "mm",
        "root": 7,
        "nodes": [
            { "op": "cuboid", "size": { "x": 1.0, "y": 1.0, "z": 1.0 } },
            { "op": "cuboid", "size": { "x": 4.0, "y": 4.0, "z": 4.0 } },
            { "op": "translate", "child": 1, "by": { "x": -20.0, "y": 0.0, "z": 0.0 } },
            { "op": "cuboid", "size": { "x": 10.0, "y": 10.0, "z": 10.0 } },
            { "op": "cuboid", "size": { "x": 6.0, "y": 6.0, "z": 6.0 } },
            { "op": "translate", "child": 4, "by": { "x": 20.0, "y": 0.0, "z": 0.0 } },
            { "op": "union", "children": [2, 3, 5], "blend": 0.0 },
            { "op": "select_body", "child": 6, "selector": { "at": "+x" } }
        ]
    }));
    let mut cache = BuildCache::default();
    with_reuse(&mut cache, &d1, || build_part(&d1)).unwrap();
    let reused = with_reuse(&mut cache, &d2, || build_part(&d2)).unwrap();
    assert!((reused.shape.signed_volume() - 216.0).abs() < 1e-4);
    assert!(served_from(&cache, &d2, &d1), "renumbered Op::SelectBody must hit BuildCache");
}

#[test]
fn treat_before_cuts_preserves_anchors_face_makers_frame_ref_and_exact_generated_by() {
    // 40x40x10 box (node 0, tag "block") with anchor "base_top" (node 1),
    // cut by a cylinder r=3 through hole at x=16 (within fillet radius 3 of x=20 edge!) (node 4),
    // filleted on top straight edges by r=3 tagged "rim" (node 5),
    // then check:
    //  1) `treat_before_cuts` fired (`before_cuts = [4]`),
    //  2) `made_by_faults` is empty,
    //  3) anchor "base_top" from node 1 survives onto node 5,
    //  4) `generatedBy: "rim"` selects ONLY the fillet's generated edges (NOT the box/hole edges!).
    let doc = graph(serde_json::json!({
        "units": "mm",
        "root": 5,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40.0, "y": 40.0, "z": 10.0 }, "tag": "block" },
            {
                "op": "define_anchor",
                "child": 0,
                "name": "base_top",
                "frame": { "kind": "world", "origin": [0.0, 0.0, 5.0], "x": [1.0, 0.0, 0.0], "y": [0.0, 1.0, 0.0], "z": [0.0, 0.0, 1.0] }
            },
            { "op": "cylinder", "r": 3.0, "h": 20.0, "tag": "bore" },
            { "op": "translate", "child": 2, "by": { "x": 16.0, "y": 0.0, "z": 0.0 } },
            { "op": "difference", "base": 1, "tools": [3], "blend": 0.0 },
            {
                "op": "fillet",
                "child": 4,
                "radius": 3.0,
                "tag": "rim",
                "selector": { "facing": "+z", "curve": "line" }
            }
        ]
    }));

    let part = build_part(&doc).expect("treat_before_cuts builds cleanly");
    assert_eq!(part.treatment_edges.get(&5).map(|t| t.before_cuts.as_slice()), Some([4usize].as_slice()));
    assert!(part.anchors.iter().any(|a| a.name == "base_top"), "anchor from origin must survive treat_before_cuts: {:?}", part.anchors);
    let faults = crate::protocol::made_by_faults(&doc, &faces_with_makers(&part.shape, &part.names[0].made_by, None));
    assert!(faults.is_empty(), "made_by_faults={faults:?}");

    // Verify `generatedBy: "rim"` only selects fillet-generated edges, NOT the bottom face edges!
    let built = build_node(&doc, 5, DVec3::ZERO).unwrap();
    let gen_edges = built.lineage.edges_of("rim").expect("rim has generatedBy edges");
    assert!(!gen_edges.is_empty());
    for edge in gen_edges {
        let mid = edge.middle().0;
        assert!(mid.z > -4.5, "generatedBy 'rim' must not contain bottom box edge at {mid:?}");
    }

    // Verify downstream FrameRef::Anchor and FrameRef::OfFace on node 5 resolve cleanly!
    let downstream = graph(serde_json::json!({
        "units": "mm",
        "root": 8,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40.0, "y": 40.0, "z": 10.0 }, "tag": "block" },
            {
                "op": "define_anchor",
                "child": 0,
                "name": "base_top",
                "frame": { "kind": "world", "origin": [0.0, 0.0, 5.0], "x": [1.0, 0.0, 0.0], "y": [0.0, 1.0, 0.0], "z": [0.0, 0.0, 1.0] }
            },
            { "op": "cylinder", "r": 3.0, "h": 20.0, "tag": "bore" },
            { "op": "translate", "child": 2, "by": { "x": 16.0, "y": 0.0, "z": 0.0 } },
            { "op": "difference", "base": 1, "tools": [3], "blend": 0.0 },
            {
                "op": "fillet",
                "child": 4,
                "radius": 3.0,
                "tag": "rim",
                "selector": { "facing": "+z", "curve": "line" }
            },
            { "op": "cuboid", "size": { "x": 4.0, "y": 4.0, "z": 4.0 } },
            {
                "op": "place",
                "child": 6,
                "target": { "kind": "anchor", "shape": 5, "name": "base_top" },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            { "op": "bodies", "bodies": [{ "name": "part", "child": 5 }, { "name": "peg", "child": 7 }] }
        ]
    }));
    let down_part = build_part(&downstream).expect("downstream anchor placement after treat_before_cuts builds");
    let (peg_lo, peg_hi) = down_part.bodies[1].shape.bounds_optimal().unwrap();
    assert!((peg_lo.z - 5.0).abs() < 1e-6 && (peg_hi.z - 9.0).abs() < 1e-6, "peg={peg_lo:?}..{peg_hi:?}");
}
