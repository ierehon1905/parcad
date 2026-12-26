//! Kernel unit tests for Phase 4A: 2D profiles with holes (`Op::Extrude.holes`)
//! and composable multi-body groups (`Op::Group`, `Op::GroupMember`).

use super::*;

fn rect_profile(w: f64, h: f64, cx: f64, cy: f64) -> serde_json::Value {
    serde_json::json!([
        [cx - w / 2.0, cy - h / 2.0],
        [cx + w / 2.0, cy - h / 2.0],
        [cx + w / 2.0, cy + h / 2.0],
        [cx - w / 2.0, cy + h / 2.0]
    ])
}

fn circle_profile(r: f64, cx: f64, cy: f64) -> serde_json::Value {
    serde_json::json!([
        [cx + r, cy],
        { "through": [cx, cy + r] },
        [cx - r, cy],
        { "through": [cx, cy - r] }
    ])
}

fn faces_with_makers(shape: &Shape, made_by: &[Vec<Vec<u32>>], body: Option<&str>) -> Vec<crate::protocol::FaceSummary> {
    let mut faces = crate::perceive::describe_faces(shape);
    for (face, makers) in faces.iter_mut().zip(made_by) {
        face.made_by = makers.clone();
        face.body = body.map(str::to_owned);
    }
    faces
}

#[test]
fn extrude_with_circular_polygonal_and_rounded_holes_has_exact_volume_and_filletable_rims() {
    let r = 5.0_f64;
    let rounded_r = 2.0_f64;
    let thickness = 6.0_f64;
    let outer = rect_profile(80.0, 50.0, 0.0, 0.0);
    let hole_circle_l = circle_profile(r, -22.0, 0.0);
    let hole_circle_r = circle_profile(r, 22.0, 0.0);
    // CW hole winding to verify automatic opposite-orientation normalization.
    let hole_tri_cw = serde_json::json!([[0.0, 18.0], [4.0, 12.0], [-4.0, 12.0]]);
    let hole_rounded = serde_json::json!([
        { "at": [-6.0, -6.0], "round": rounded_r },
        { "at": [6.0, -6.0], "round": rounded_r },
        { "at": [6.0, 6.0], "round": rounded_r },
        { "at": [-6.0, 6.0], "round": rounded_r }
    ]);

    let doc = graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{
            "op": "extrude",
            "tag": "plate",
            "profile": outer,
            "holes": [hole_circle_l, hole_circle_r, hole_tri_cw, hole_rounded],
            "height": thickness
        }]
    }));
    let part = build_part(&doc).expect("plate with 4 holes builds");
    let expected_area = 80.0 * 50.0
        - 2.0 * std::f64::consts::PI * r * r
        - 0.5 * 8.0 * 6.0
        - (12.0 * 12.0 - (4.0 - std::f64::consts::PI) * rounded_r * rounded_r);
    let expected_vol = expected_area * thickness;
    let actual_vol = part.shape.signed_volume();
    assert!(
        (actual_vol - expected_vol).abs() < 1e-3,
        "actual={actual_vol} expected={expected_vol}"
    );
    assert_eq!(crate::protocol::made_by_faults(&doc, &faces_with_makers(&part.shape, &part.names[0].made_by, None)), Vec::<String>::new());

    // Select cylindrical faces (2 circular holes + 4 rounded-square corner cylinders)
    // and fillet the top circular hole rims via faces().edges().fillet().
    let fillet_r = 0.8_f64;
    let filleted_doc = graph(serde_json::json!({
        "units": "mm",
        "root": 1,
        "nodes": [
            {
                "op": "extrude",
                "tag": "plate",
                "profile": rect_profile(80.0, 50.0, 0.0, 0.0),
                "holes": [circle_profile(r, -22.0, 0.0), circle_profile(r, 22.0, 0.0)],
                "height": thickness
            },
            {
                "op": "fillet",
                "child": 0,
                "radius": fillet_r,
                "selector": {
                    "faces": { "on": "plate", "surface": "cylinder" },
                    "edges": { "at": { "z": "max" } }
                }
            }
        ]
    }));
    let filleted = build_part(&filleted_doc).expect("circular hole rims fillet cleanly");
    let unfilleted_vol = (80.0 * 50.0 - 2.0 * std::f64::consts::PI * r * r) * thickness;
    let pi = std::f64::consts::PI;
    let removed_per_hole =
        2.0 * pi * fillet_r * fillet_r * (r * (1.0 - pi / 4.0) + fillet_r * (5.0 / 6.0 - pi / 4.0));
    let expected_filleted_vol = unfilleted_vol - 2.0 * removed_per_hole;
    let measured_filleted_vol = filleted.shape.signed_volume();
    assert!(
        (measured_filleted_vol - expected_filleted_vol).abs() < 1e-2,
        "measured={measured_filleted_vol} expected={expected_filleted_vol}"
    );
}

#[test]
fn extrude_holes_refuses_outside_touching_overlapping_nested_and_draft() {
    let outer = rect_profile(40.0, 40.0, 0.0, 0.0);

    // 1. Hole strictly outside outer boundary
    let outside = graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{
            "op": "extrude",
            "profile": outer,
            "holes": [rect_profile(6.0, 6.0, 35.0, 0.0)],
            "height": 4.0
        }]
    }));
    let err = build_part(&outside).err().expect("must refuse outside hole").to_string();
    assert!(err.contains("outside"), "unexpected error: {err}");

    // 2. Hole touching outer boundary (edge at x = 20)
    let touching = graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{
            "op": "extrude",
            "profile": rect_profile(40.0, 40.0, 0.0, 0.0),
            "holes": [rect_profile(10.0, 10.0, 15.0, 0.0)],
            "height": 4.0
        }]
    }));
    let err = build_part(&touching).err().expect("must refuse touching hole").to_string();
    assert!(err.contains("touches or crosses"), "unexpected error: {err}");

    // 3. Hole crossing outer boundary
    let crossing = graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{
            "op": "extrude",
            "profile": rect_profile(40.0, 40.0, 0.0, 0.0),
            "holes": [rect_profile(10.0, 10.0, 18.0, 0.0)],
            "height": 4.0
        }]
    }));
    let err = build_part(&crossing).err().expect("must refuse crossing hole").to_string();
    assert!(err.contains("touches or crosses"), "unexpected error: {err}");

    // 4. Two overlapping holes
    let overlap = graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{
            "op": "extrude",
            "profile": rect_profile(40.0, 40.0, 0.0, 0.0),
            "holes": [circle_profile(5.0, -3.0, 0.0), circle_profile(5.0, 3.0, 0.0)],
            "height": 4.0
        }]
    }));
    let err = build_part(&overlap).err().expect("must refuse overlapping holes").to_string();
    assert!(err.contains("hole 1") && err.contains("hole 2"), "unexpected error: {err}");

    // 5. One hole nested inside another
    let nested = graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{
            "op": "extrude",
            "profile": rect_profile(40.0, 40.0, 0.0, 0.0),
            "holes": [circle_profile(8.0, 0.0, 0.0), circle_profile(3.0, 0.0, 0.0)],
            "height": 4.0
        }]
    }));
    let err = build_part(&nested).err().expect("must refuse nested holes").to_string();
    assert!(err.contains("hole 2") && err.contains("hole 1"), "unexpected error: {err}");

    // 6. Draft != 0 with holes
    let drafted = graph(serde_json::json!({
        "units": "mm",
        "root": 0,
        "nodes": [{
            "op": "extrude",
            "profile": rect_profile(40.0, 40.0, 0.0, 0.0),
            "holes": [rect_profile(8.0, 8.0, 0.0, 0.0)],
            "height": 4.0,
            "draft": 5.0
        }]
    }));
    let err = build_part(&drafted).err().expect("must refuse draft with holes").to_string();
    assert!(err.contains("draft"), "unexpected error: {err}");
}

#[test]
fn composable_group_places_by_combined_bounds_mates_by_anchor_and_caches_cleanly() {
    // pcb: 40x25x2 at z=0 (z in [-1, 1])
    // usb: 10x8x4 at (15, 0, 3) (z in [1, 5])
    // Combined group z bounds: [-1, 5]; placing "bottom" onto z=10 tilted 0° lifts by +11 (z in [10, 16]).
    let doc = graph(serde_json::json!({
        "units": "mm",
        "root": 9,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40.0, "y": 25.0, "z": 2.0 }, "material": { "color": "#1d6f42" } },
            { "op": "cuboid", "size": { "x": 10.0, "y": 8.0, "z": 4.0 }, "material": { "color": "#b8bec8" } },
            { "op": "translate", "child": 1, "by": { "x": 15.0, "y": 0.0, "z": 3.0 } },
            {
                "op": "group",
                "bodies": [
                    { "name": "pcb", "child": 0, "bought": "MCU PCB" },
                    { "name": "usb", "child": 2, "bought": "USB-C" }
                ]
            },
            {
                "op": "define_anchor",
                "child": 3,
                "name": "usb_front",
                "frame": { "kind": "world", "origin": [20.0, 0.0, 3.0], "x": [0.0, 1.0, 0.0], "y": [0.0, 0.0, 1.0], "z": [1.0, 0.0, 0.0] }
            },
            {
                "op": "place",
                "child": 4,
                "target": { "kind": "world", "origin": [0.0, 0.0, 10.0], "x": [1.0, 0.0, 0.0], "y": [0.0, 1.0, 0.0], "z": [0.0, 0.0, 1.0] },
                "anchor": { "kind": "box_sides", "x": "origin", "y": "origin", "z": "min" }
            },
            { "op": "group_member", "group": 5, "name": "pcb" },
            { "op": "group_member", "group": 5, "name": "usb" },
            { "op": "cuboid", "size": { "x": 60.0, "y": 40.0, "z": 4.0 } },
            {
                "op": "bodies",
                "bodies": [
                    { "name": "tray", "child": 8 },
                    { "name": "pcb", "child": 6, "bought": "MCU PCB", "group": ["board"] },
                    { "name": "usb", "child": 7, "bought": "USB-C", "group": ["board"] }
                ]
            }
        ]
    }));

    // Distinct materials preserved through GroupMember -> Place -> DefineAnchor -> Group.
    let mats: Vec<Option<&str>> = doc.body_materials().into_iter().map(|m| m.map(|m| m.color.as_str())).collect();
    assert_eq!(mats, vec![None, Some("#1d6f42"), Some("#b8bec8")]);

    let mut cache = BuildCache::default();
    let part = with_reuse(&mut cache, &doc, || build_part(&doc)).expect("placed group builds");
    assert_eq!(part.bodies.len(), 3);
    let (pcb_lo, pcb_hi) = part.bodies[1].shape.bounds_optimal().unwrap();
    let (usb_lo, usb_hi) = part.bodies[2].shape.bounds_optimal().unwrap();
    assert!((pcb_lo.z - 10.0).abs() < 1e-6 && (pcb_hi.z - 12.0).abs() < 1e-6, "pcb z: {pcb_lo:?}..{pcb_hi:?}");
    assert!((usb_lo.z - 12.0).abs() < 1e-6 && (usb_hi.z - 16.0).abs() < 1e-6, "usb z: {usb_lo:?}..{usb_hi:?}");

    // Verify made_by chains on every body pass made_by_faults.
    for (body, named) in part.bodies.iter().zip(&part.names) {
        let faces = faces_with_makers(&body.shape, &named.made_by, Some(&body.name));
        let faults = crate::protocol::made_by_faults(&doc, &faces);
        assert!(faults.is_empty(), "body {} faults: {faults:?}", body.name);
    }

    // Now test mating via group anchor ("usb_front" at [20,0,3] facing +X) onto a wall at [50,0,10] facing -X.
    // Mate maps src z (+X) -> -dst z (+X), src x (+Y) -> dst x (+Y), src y (+Z) -> -dst y (+Z): pure translation by (+30, 0, +7)!
    let mated_doc = graph(serde_json::json!({
        "units": "mm",
        "root": 8,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40.0, "y": 25.0, "z": 2.0 } },
            { "op": "cuboid", "size": { "x": 10.0, "y": 8.0, "z": 4.0 } },
            { "op": "translate", "child": 1, "by": { "x": 15.0, "y": 0.0, "z": 3.0 } },
            {
                "op": "group",
                "bodies": [
                    { "name": "pcb", "child": 0 },
                    { "name": "usb", "child": 2 }
                ]
            },
            {
                "op": "define_anchor",
                "child": 3,
                "name": "usb_front",
                "frame": { "kind": "world", "origin": [20.0, 0.0, 3.0], "x": [0.0, 1.0, 0.0], "y": [0.0, 0.0, 1.0], "z": [1.0, 0.0, 0.0] }
            },
            {
                "op": "place",
                "child": 4,
                "target": { "kind": "world", "origin": [50.0, 0.0, 10.0], "x": [0.0, 1.0, 0.0], "y": [0.0, 0.0, -1.0], "z": [-1.0, 0.0, 0.0] },
                "anchor": { "kind": "mate_frame", "frame": { "kind": "anchor", "shape": 4, "name": "usb_front" } }
            },
            { "op": "group_member", "group": 5, "name": "pcb" },
            { "op": "group_member", "group": 5, "name": "usb" },
            {
                "op": "bodies",
                "bodies": [
                    { "name": "pcb", "child": 6 },
                    { "name": "usb", "child": 7 }
                ]
            }
        ]
    }));
    let mated = with_reuse(&mut cache, &mated_doc, || build_part(&mated_doc)).expect("mated group builds");
    let (usb_lo, usb_hi) = mated.bodies[1].shape.bounds_optimal().unwrap();
    assert!((usb_hi.x - 50.0).abs() < 1e-6 && (usb_lo.x - 40.0).abs() < 1e-6, "mated usb x: {usb_lo:?}..{usb_hi:?}");
    assert!((usb_lo.z - 8.0).abs() < 1e-6 && (usb_hi.z - 12.0).abs() < 1e-6, "mated usb z: {usb_lo:?}..{usb_hi:?}");
}

#[test]
fn core_refuses_single_solid_ops_on_group_nodes() {
    let filleted_group = graph(serde_json::json!({
        "units": "mm",
        "root": 3,
        "nodes": [
            { "op": "cuboid", "size": { "x": 10.0, "y": 10.0, "z": 10.0 } },
            { "op": "cuboid", "size": { "x": 5.0, "y": 5.0, "z": 5.0 } },
            { "op": "group", "bodies": [{ "name": "a", "child": 0 }, { "name": "b", "child": 1 }] },
            { "op": "fillet", "child": 2, "radius": 1.0, "selector": ">Z" }
        ]
    }));
    let err = filleted_group.topo_order().unwrap_err().to_string();
    assert!(err.contains("fillet") && err.contains("a, b") && err.contains(".body(\"a\")"), "unexpected error: {err}");
}
