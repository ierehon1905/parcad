//! Phase 3 kernel tests: `FrameRef` resolution (`OfFace`, `Anchor`,
//! `ShapeFrame`, `Transform` with `.edge()` and `.over(Frame)`), `Op::Place`,
//! `Op::DefineAnchor`, symbolic selector `in:` frames, motion checks, and
//! `BuildCache` renumbering.

use super::*;
use serde_json::json;

fn approx(actual: f64, expected: f64, tol: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{what}: expected {expected:.4}, got {actual:.4} (diff {:.4e})",
        (actual - expected).abs()
    );
}

#[test]
fn post_cut_pocket_floor_frame_places_boss_with_exact_volume_and_bounds() {
    // 40×30×12 block (z: 0..12), pocket 24×16×6 cut from z=6..12 -> pocket floor at z=6.
    // Cylinder r=4, h=5 placed with BoxSides "bottom" on pocket floor -> occupies z=6..11.
    let doc = graph(json!({
        "units": "mm",
        "root": 6,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40, "y": 30, "z": 12 } },
            { "op": "translate", "child": 0, "by": { "x": 0, "y": 0, "z": 6 } },
            { "op": "cuboid", "size": { "x": 24, "y": 16, "z": 8 }, "tag": "pocket" },
            { "op": "translate", "child": 2, "by": { "x": 0, "y": 0, "z": 10 } },
            { "op": "difference", "base": 1, "tools": [3], "blend": 0 },
            {
                "op": "place",
                "child": 7,
                "target": { "kind": "of_face", "shape": 4, "selector": { "on": "pocket", "facing": "+z" }, "expect": { "count": 1 } },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            { "op": "union", "children": [4, 5], "blend": 0 },
            { "op": "cylinder", "r": 4, "h": 5 }
        ]
    }));

    let part = build_part(&doc).unwrap();
    let expected_vol = 40.0 * 30.0 * 12.0 - 24.0 * 16.0 * 6.0 + std::f64::consts::PI * 16.0 * 5.0;
    approx(part.shape.signed_volume(), expected_vol, 1e-2, "pocket + boss volume");

    // Inspect the placed boss on its own to verify exact z=6..11 bounds.
    let boss = build_node(&doc, 5, DVec3::ZERO).unwrap();
    let (lo, hi) = boss.shape.bounds_optimal().unwrap();
    approx(lo.z, 6.0, 1e-5, "boss bottom z");
    approx(hi.z, 11.0, 1e-5, "boss top z");
    approx(lo.x, -4.0, 1e-5, "boss min x");
    approx(hi.x, 4.0, 1e-5, "boss max x");
}

#[test]
fn union_face_frame_and_post_fillet_box_sides_place_accurately() {
    // Union of 30×20×6 base (z: 0..6) and 10×10×4 step (z: 6..10).
    // Post-fillet 8×6×4 block placed via BoxSides "bottom front" onto union's top face (at z=10, y=0).
    let doc = graph(json!({
        "units": "mm",
        "root": 8,
        "nodes": [
            { "op": "cuboid", "size": { "x": 30, "y": 20, "z": 6 } },
            { "op": "translate", "child": 0, "by": { "x": 0, "y": 0, "z": 3 } },
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 4 } },
            { "op": "translate", "child": 2, "by": { "x": 0, "y": 0, "z": 8 } },
            { "op": "union", "children": [1, 3], "blend": 0 },
            { "op": "cuboid", "size": { "x": 8, "y": 6, "z": 4 } },
            { "op": "fillet", "child": 5, "radius": 1, "selector": { "parallel": "z" } },
            {
                "op": "place",
                "child": 6,
                "target": { "kind": "of_face", "shape": 4, "selector": { "facing": "+z", "at": { "z": "max" } } },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "min", "z": "min" }
            },
            { "op": "union", "children": [4, 7], "blend": 0 }
        ]
    }));

    let placed = build_node(&doc, 7, DVec3::ZERO).unwrap();
    let (lo, hi) = placed.shape.bounds_optimal().unwrap();
    approx(lo.z, 10.0, 1e-5, "filleted block bottom sits at z=10");
    approx(hi.z, 14.0, 1e-5, "filleted block top at z=14");
    approx(lo.y, 0.0, 1e-5, "filleted block front sits at y=0");
    approx(hi.y, 6.0, 1e-5, "filleted block back at y=6");

    let part = build_part(&doc).unwrap();
    let fillet_loss = 4.0 * 4.0 * (1.0 - std::f64::consts::FRAC_PI_4);
    let expected_vol = 30.0 * 20.0 * 6.0 + 10.0 * 10.0 * 4.0 + (8.0 * 6.0 * 4.0 - fillet_loss);
    approx(part.shape.signed_volume(), expected_vol, 1e-2, "union + filleted placed block volume");
}

#[test]
fn symbolic_edge_slides_to_exact_post_cut_rounded_and_circular_boundaries() {
    // 1. Cut the front 10 mm off a 40×30×10 box (y originally -15..+15, cut y=-16..-5 -> now y=-5..+15).
    //    `postCut.face("+z").edge("-y")` must land at exact y = -5 (not uncut -15)!
    // 2. Round the 4 vertical edges of a 20×20×10 box by r=3, then `.edge("+x")` -> x = 10, `.edge("-y")` -> y = -10.
    // 3. Cylinder r=7, h=10 top cap `.edge("+x")` -> x = 7, `.edge("-y")` -> y = -7.
    let doc = graph(json!({
        "units": "mm",
        "root": 8,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40, "y": 30, "z": 10 } },
            { "op": "cuboid", "size": { "x": 44, "y": 11, "z": 14 } },
            { "op": "translate", "child": 1, "by": { "x": 0, "y": -10.5, "z": 0 } },
            { "op": "difference", "base": 0, "tools": [2], "blend": 0 },
            { "op": "cuboid", "size": { "x": 2, "y": 2, "z": 2 } },
            {
                "op": "place",
                "child": 4,
                "target": {
                    "kind": "transform",
                    "base": { "kind": "of_face", "shape": 3, "selector": { "facing": "+z" } },
                    "edge": "-y"
                },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "min", "z": "min" }
            },
            { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 10 } },
            { "op": "fillet", "child": 6, "radius": 3, "selector": { "parallel": "z" } },
            {
                "op": "place",
                "child": 4,
                "target": {
                    "kind": "transform",
                    "base": {
                        "kind": "transform",
                        "base": { "kind": "of_face", "shape": 7, "selector": { "facing": "+z" } },
                        "edge": "+x"
                    },
                    "edge": "-y"
                },
                "anchor": { "kind": "origin" }
            },
            { "op": "cylinder", "r": 7, "h": 10 },
            {
                "op": "place",
                "child": 4,
                "target": {
                    "kind": "transform",
                    "base": { "kind": "of_face", "shape": 9, "selector": { "facing": "+z" } },
                    "edge": "+x"
                },
                "anchor": { "kind": "origin" }
            }
        ]
    }));

    // Check 1: post-cut face edge("-y") lands at y = -5, z = 5 -> cube spans y=-5..-3, z=5..7.
    let p1 = build_node(&doc, 5, DVec3::ZERO).unwrap();
    let (lo1, hi1) = p1.shape.bounds_optimal().unwrap();
    approx(lo1.y, -5.0, 1e-5, "post-cut edge(-y) y min");
    approx(hi1.y, -3.0, 1e-5, "post-cut edge(-y) y max");
    approx(lo1.z, 5.0, 1e-5, "post-cut edge(-y) z min");

    // Check 2: filleted box edge("+x").edge("-y") -> origin at (10, -10, 5), cube spans x=9..11, y=-11..-9.
    let p2 = build_node(&doc, 8, DVec3::ZERO).unwrap();
    let (lo2, hi2) = p2.shape.bounds_optimal().unwrap();
    approx(0.5 * (lo2.x + hi2.x), 10.0, 1e-5, "filleted edge(+x) x center");
    approx(0.5 * (lo2.y + hi2.y), -10.0, 1e-5, "filleted edge(-y) y center");

    // Check 3: cylinder top cap edge("+x") -> origin at (7, 0, 5).
    let p3 = build_node(&doc, 10, DVec3::ZERO).unwrap();
    let (lo3, hi3) = p3.shape.bounds_optimal().unwrap();
    approx(0.5 * (lo3.x + hi3.x), 7.0, 1e-5, "cylinder cap edge(+x) x center");
    approx(0.5 * (lo3.y + hi3.y), 0.0, 1e-5, "cylinder cap edge(+x) y center");
}

#[test]
fn symbolic_over_frame_projects_anchor_onto_floor_and_chained_transforms_match_closed_form() {
    // Pocket floor at z = 6; PCB placed at z = 14 with anchor "usb" at (12, -8, 15).
    // `floor.over(pcb.anchor("usb"))` drops (12, -8, 15) along floor's z (+Z) onto z = 6 -> (12, -8, 6)!
    let doc = graph(json!({
        "units": "mm",
        "root": 8,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40, "y": 30, "z": 6 } },
            { "op": "translate", "child": 0, "by": { "x": 0, "y": 0, "z": 3 } },
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 2 } },
            { "op": "translate", "child": 2, "by": { "x": 12, "y": -8, "z": 15 } },
            {
                "op": "define_anchor",
                "child": 3,
                "name": "usb",
                "frame": { "kind": "shape_frame", "shape": 3 }
            },
            { "op": "cylinder", "r": 2, "h": 4 },
            {
                "op": "place",
                "child": 5,
                "target": {
                    "kind": "transform",
                    "base": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } },
                    "over": { "kind": "anchor", "shape": 4, "name": "usb" }
                },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            // Chained tilt(30, "+y") + reach("y", { z: 16 }) from z=6:
            // tilting +z 30° toward +y dips +y downward to (0, cos 30°, -sin 30°),
            // so reaching z = 16 (+10 mm up) slides -20 mm along tilted y -> y = -10 * sqrt(3)!
            {
                "op": "place",
                "child": 5,
                "target": {
                    "kind": "transform",
                    "base": {
                        "kind": "transform",
                        "base": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } },
                        "tilt": { "degrees": 30, "toward": "+y" }
                    },
                    "reach": { "axis": "y", "coordinate": "z", "value": 16.0 }
                },
                "anchor": { "kind": "origin" }
            },
            { "op": "union", "children": [1, 6], "blend": 0 }
        ]
    }));

    let standoff = build_node(&doc, 6, DVec3::ZERO).unwrap();
    let (lo, hi) = standoff.shape.bounds_optimal().unwrap();
    approx(0.5 * (lo.x + hi.x), 12.0, 1e-5, "over(anchor) x");
    approx(0.5 * (lo.y + hi.y), -8.0, 1e-5, "over(anchor) y");
    approx(lo.z, 6.0, 1e-5, "over(anchor) bottom z on floor");
    approx(hi.z, 10.0, 1e-5, "over(anchor) top z");

    // Check chained tilt + reach origin matches closed-form [0, -10*sqrt(3), 16].
    let tilted = build_node(&doc, 7, DVec3::ZERO).unwrap();
    let expected_y = -10.0 * 3.0_f64.sqrt();
    approx(tilted.frame.origin.x, 0.0, 1e-5, "tilt+reach origin x");
    approx(tilted.frame.origin.y, expected_y, 1e-5, "tilt+reach origin y");
    approx(tilted.frame.origin.z, 16.0, 1e-5, "tilt+reach origin z");
}

#[test]
fn mate_and_kernel_anchors_propagate_through_transforms_booleans_and_place() {
    // Base block 30×20×10 (z: 0..10), declare anchor "seat" on its +z face,
    // translate base by (+10, 0, 0) -> "seat" moves to (10, 0, 10) facing +Z!
    // Lid 30×20×4 at origin with anchor "under" on its -z face (0, 0, -2) facing -Z.
    // Mate lid("under") onto shiftedBase("seat") -> lid moves to x=-5..25, y=-10..10, z=10..14!
    // Also lid's own anchor "top" on +z face moves to (10, 0, 14) facing +Z and is reported in BuiltPart.anchors!
    let doc = graph(json!({
        "units": "mm",
        "root": 10,
        "nodes": [
            { "op": "cuboid", "size": { "x": 30, "y": 20, "z": 10 } },
            { "op": "translate", "child": 0, "by": { "x": 0, "y": 0, "z": 5 } },
            {
                "op": "define_anchor",
                "child": 1,
                "name": "seat",
                "frame": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } }
            },
            { "op": "translate", "child": 2, "by": { "x": 10, "y": 0, "z": 0 } },
            { "op": "cuboid", "size": { "x": 30, "y": 20, "z": 4 } },
            {
                "op": "define_anchor",
                "child": 4,
                "name": "under",
                "frame": { "kind": "of_face", "shape": 4, "selector": { "facing": "-z" } }
            },
            {
                "op": "define_anchor",
                "child": 5,
                "name": "top",
                "frame": { "kind": "of_face", "shape": 5, "selector": { "facing": "+z" } }
            },
            {
                "op": "place",
                "child": 6,
                "target": { "kind": "anchor", "shape": 3, "name": "seat" },
                "anchor": { "kind": "mate_frame", "frame": { "kind": "anchor", "shape": 6, "name": "under" } }
            },
            { "op": "cylinder", "r": 3, "h": 6 },
            {
                "op": "place",
                "child": 8,
                "target": { "kind": "anchor", "shape": 7, "name": "top" },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            {
                "op": "bodies",
                "bodies": [
                    { "name": "base", "child": 3 },
                    { "name": "lid", "child": 7 },
                    { "name": "knob", "child": 9 }
                ]
            }
        ]
    }));

    let part = build_part(&doc).unwrap();
    let lid = &part.bodies[1].shape;
    let (llo, lhi) = lid.bounds_optimal().unwrap();
    approx(llo.x, -5.0, 1e-5, "mated lid min x");
    approx(lhi.x, 25.0, 1e-5, "mated lid max x");
    approx(llo.z, 10.0, 1e-5, "mated lid bottom z");
    approx(lhi.z, 14.0, 1e-5, "mated lid top z");

    let knob = &part.bodies[2].shape;
    let (klo, khi) = knob.bounds_optimal().unwrap();
    approx(0.5 * (klo.x + khi.x), 10.0, 1e-5, "knob on propagated lid anchor x");
    approx(klo.z, 14.0, 1e-5, "knob bottom on lid top z=14");
    approx(khi.z, 20.0, 1e-5, "knob top z=20");

    // Kernel-propagated anchors are exported on BuiltPart for serve.rs surface measurement.
    let lid_top = part.anchors.iter().find(|a| a.body.as_deref() == Some("lid") && a.name == "top").expect("lid top anchor");
    approx(lid_top.origin.x, 10.0, 1e-5, "reported lid top anchor x");
    approx(lid_top.origin.z, 14.0, 1e-5, "reported lid top anchor z");
    approx(lid_top.z.z, 1.0, 1e-5, "reported lid top anchor normal z");
}

#[test]
fn symbolic_frame_in_selector_and_motion_spec_resolve_in_kernel() {
    // 20×20×10 box tilted 20° about X; select its top face symbolically, then
    // fillet edges of that box using `in: topFace` (`at: { z: "max" }` in tilted frame!).
    let doc = graph(json!({
        "units": "mm",
        "root": 2,
        "nodes": [
            { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 10 } },
            { "op": "rotate", "child": 0, "axis": { "x": 1, "y": 0, "z": 0 }, "degrees": 20 },
            {
                "op": "fillet",
                "child": 1,
                "radius": 1.0,
                "selector": {
                    "in": { "kind": "of_face", "shape": 1, "selector": { "facing": [0.0, -0.3420201433256687, 0.9396926207859084] } },
                    "at": { "z": "max" }
                },
                "expect": { "count": 4 }
            }
        ]
    }));

    let part = build_part(&doc).unwrap();
    assert_eq!(part.treatment_edges[&2].edges, 4);
    let expected_loss = 4.0 * 20.0 * (1.0 - std::f64::consts::FRAC_PI_4) - 4.0 * (2.0 / 3.0); // approximate corner overlap check
    assert!(part.shape.signed_volume() < 4000.0 && part.shape.signed_volume() > 3900.0, "got {}, ref {expected_loss}", part.shape.signed_volume());

    // Resolve a symbolic MotionSpec whose frame is the tilted box's top face.
    let spec = crate::protocol::MotionSpec {
        body: "lid".into(),
        motion: crate::protocol::Motion::Slide { direction: [0.0, 0.0, 1.0], mm: [0.0, 10.0] },
        frame: Some(serde_json::from_value(json!({
            "kind": "of_face",
            "shape": 1,
            "selector": { "facing": [0.0, -0.3420201433256687, 0.9396926207859084] }
        })).unwrap()),
        against: vec!["base".into()],
        reading: crate::protocol::MotionReading::Clear { at_least_mm: 0.2 },
    };
    let resolved = resolve_motion_specs(&doc, &[spec]).unwrap();
    assert!(resolved[0].frame.is_none());
    let crate::protocol::Motion::Slide { direction, mm } = resolved[0].motion else {
        panic!("expected slide");
    };
    assert_eq!(mm, [0.0, 10.0]);
    approx(direction[0], 0.0, 1e-6, "motion slide dir x");
    approx(direction[1], -(20.0_f64.to_radians().sin()), 1e-6, "motion slide dir y");
    approx(direction[2], 20.0_f64.to_radians().cos(), 1e-6, "motion slide dir z");
}

#[test]
fn refusals_for_ambiguous_face_non_face_edge_ambiguous_anchor_skewed_anchor_and_cycles() {
    // 1. Ambiguous OfFace (two +z faces on a stepped union without `at`, and two coplanar top faces even with `at: { z: "max" }`).
    let ambig = graph(json!({
        "units": "mm",
        "root": 4,
        "nodes": [
            { "op": "cuboid", "size": { "x": 30, "y": 20, "z": 6 } },
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 6 } },
            { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 6 } },
            { "op": "union", "children": [0, 2], "blend": 0 },
            {
                "op": "place",
                "child": 1,
                "target": { "kind": "of_face", "shape": 3, "selector": { "facing": "+z" } },
                "anchor": { "kind": "origin" }
            }
        ]
    }));
    let err = build_part(&ambig).err().unwrap().to_string();
    assert!(
        err.contains("matched 2 faces")
            && err.contains("requires exactly 1 face")
            && err.contains("shape.faces(")
            && err.contains(".frame()"),
        "{err}"
    );

    // 1b. Stepped union with cardinal `.face("+z")` selector (`{ facing: "+z", at: { z: "max" } }`) resolves cleanly to the top cylinder face.
    let stepped_ok = graph(json!({
        "units": "mm",
        "root": 4,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
            { "op": "cylinder", "r": 3, "h": 20 },
            { "op": "union", "children": [0, 1], "blend": 0 },
            { "op": "cuboid", "size": { "x": 4, "y": 4, "z": 4 } },
            {
                "op": "place",
                "child": 3,
                "target": { "kind": "of_face", "shape": 2, "selector": { "facing": "+z", "at": { "z": "max" } } },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            }
        ]
    }));
    let stepped_box = build_part(&stepped_ok).unwrap();
    let (slo, shi) = stepped_box.shape.bounds_optimal().unwrap();
    approx(slo.z, 10.0, 1e-5, "stepped union .face('+z') box bottom z");
    approx(shi.z, 14.0, 1e-5, "stepped union .face('+z') box top z");

    // 1c. Equal-height coplanar towers still refuse cleanly even with `{ facing: "+z", at: { z: "max" } }`.
    let twin_towers = graph(json!({
        "units": "mm",
        "root": 6,
        "nodes": [
            { "op": "cuboid", "size": { "x": 30, "y": 10, "z": 4 } },
            { "op": "cuboid", "size": { "x": 8, "y": 8, "z": 10 } },
            { "op": "translate", "child": 1, "by": { "x": -10, "y": 0, "z": 5 } },
            { "op": "translate", "child": 1, "by": { "x": 10, "y": 0, "z": 5 } },
            { "op": "union", "children": [0, 2, 3], "blend": 0 },
            { "op": "cuboid", "size": { "x": 4, "y": 4, "z": 4 } },
            {
                "op": "place",
                "child": 5,
                "target": { "kind": "of_face", "shape": 4, "selector": { "facing": "+z", "at": { "z": "max" } } },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            }
        ]
    }));
    let err = build_part(&twin_towers).err().unwrap().to_string();
    assert!(
        err.contains("matched 2 faces") && err.contains("shape.faces(") && err.contains(".frame()"),
        "{err}"
    );

    // 2. `.edge()` on a tilted frame (no face provenance) refused cleanly.
    let bad_edge = graph(json!({
        "units": "mm",
        "root": 1,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
            {
                "op": "place",
                "child": 0,
                "target": {
                    "kind": "transform",
                    "base": {
                        "kind": "transform",
                        "base": { "kind": "of_face", "shape": 0, "selector": { "facing": "+z" } },
                        "tilt": { "degrees": 15, "toward": "+y" }
                    },
                    "edge": "+x"
                },
                "anchor": { "kind": "origin" }
            }
        ]
    }));
    let err = build_part(&bad_edge).err().unwrap().to_string();
    assert!(err.contains("edge() slides along the face"), "{err}");

    // 3. Ambiguous kernel anchor after union of two copies at distinct positions.
    let dup_anchor = graph(json!({
        "units": "mm",
        "root": 5,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
            { "op": "define_anchor", "child": 0, "name": "top", "frame": { "kind": "of_face", "shape": 0, "selector": { "facing": "+z" } } },
            { "op": "translate", "child": 1, "by": { "x": 20, "y": 0, "z": 0 } },
            { "op": "union", "children": [1, 2], "blend": 0 },
            { "op": "cuboid", "size": { "x": 2, "y": 2, "z": 2 } },
            { "op": "place", "child": 4, "target": { "kind": "anchor", "shape": 3, "name": "top" }, "anchor": { "kind": "origin" } }
        ]
    }));
    let err = build_part(&dup_anchor).err().unwrap().to_string();
    assert!(err.contains("belongs to 2 shapes"), "{err}");

    // 4. Non-uniform scale skewing a tilted kernel anchor.
    let skewed = graph(json!({
        "units": "mm",
        "root": 4,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
            {
                "op": "define_anchor",
                "child": 0,
                "name": "tilted",
                "frame": {
                    "kind": "transform",
                    "base": { "kind": "of_face", "shape": 0, "selector": { "facing": "+z" } },
                    "tilt": { "degrees": 30, "toward": "+y" }
                }
            },
            { "op": "scale", "child": 1, "by": { "x": 1, "y": 2, "z": 1 } },
            { "op": "cuboid", "size": { "x": 2, "y": 2, "z": 2 } },
            { "op": "place", "child": 3, "target": { "kind": "anchor", "shape": 2, "name": "tilted" }, "anchor": { "kind": "origin" } }
        ]
    }));
    let err = build_part(&skewed).err().unwrap().to_string();
    assert!(err.contains("unequal factors"), "{err}");

    // 5. Cycle through FrameRef is refused by topo_order.
    let cyclic = graph(json!({
        "units": "mm",
        "root": 1,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
            {
                "op": "place",
                "child": 0,
                "target": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } },
                "anchor": { "kind": "origin" }
            }
        ]
    }));
    let err = build_part(&cyclic).err().unwrap().to_string();
    assert!(err.contains("cycle"), "{err}");
}

#[test]
fn build_cache_reuses_place_subtree_across_node_renumbering() {
    let doc1 = graph(json!({
        "units": "mm",
        "root": 3,
        "nodes": [
            { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 10 } },
            { "op": "cuboid", "size": { "x": 6, "y": 6, "z": 4 } },
            {
                "op": "place",
                "child": 1,
                "target": { "kind": "of_face", "shape": 0, "selector": { "facing": "+z" } },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            { "op": "union", "children": [0, 2], "blend": 0 }
        ]
    }));
    // Insert an unused node at index 0 to shift every node ID by +1!
    let doc2 = graph(json!({
        "units": "mm",
        "root": 4,
        "nodes": [
            { "op": "sphere", "r": 1 },
            { "op": "cuboid", "size": { "x": 20, "y": 20, "z": 10 } },
            { "op": "cuboid", "size": { "x": 6, "y": 6, "z": 4 } },
            {
                "op": "place",
                "child": 2,
                "target": { "kind": "of_face", "shape": 1, "selector": { "facing": "+z" } },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            { "op": "union", "children": [1, 3], "blend": 0 }
        ]
    }));

    let mut cache = BuildCache::default();
    let p1 = with_reuse(&mut cache, &doc1, || build_part(&doc1)).unwrap();
    let p2 = with_reuse(&mut cache, &doc2, || build_part(&doc2)).unwrap();
    assert!(served_from(&cache, &doc2, &doc1), "renumbered Op::Place subtree must hit BuildCache");
    approx(p1.shape.signed_volume(), p2.shape.signed_volume(), 1e-6, "cached volume");
}
