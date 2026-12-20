use super::*;
use std::f64::consts::PI;

fn face_selector(json: serde_json::Value) -> FaceSelector {
    serde_json::from_value(json).unwrap()
}

fn edge_selector(json: serde_json::Value) -> EdgeSelector {
    serde_json::from_value(json).unwrap()
}

fn select_faces_ok(doc: &Doc, built: &BuiltShape, query: serde_json::Value) -> Vec<SelectableFace> {
    select_faces(doc, &built.shape, &face_selector(query), &built.lineage, doc.root, "test")
        .expect("face selection should succeed")
}

fn select_edges_ok(doc: &Doc, built: &BuiltShape, query: serde_json::Value) -> Vec<SelectableEdge> {
    select_edges(doc, &built.shape, &edge_selector(query), &built.lineage, doc.root, "test")
        .expect("edge selection should succeed")
}

#[test]
fn first_class_face_selector_matches_all_six_surface_kinds_and_predicates() {
    // 1. Box (planes) + cylinder + cone (drafted extrude / frustum) + sphere + torus + bspline (non-uniformly scaled sphere).
    let box_doc = graph(serde_json::json!({
        "units": "mm", "root": 0,
        "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}, "tag": "body"}]
    }));
    let box_built = build_node(&box_doc, 0, DVec3::ZERO).unwrap();
    assert_eq!(select_faces_ok(&box_doc, &box_built, serde_json::json!({"surface": "plane"})).len(), 6);
    assert_eq!(select_faces_ok(&box_doc, &box_built, serde_json::json!({"facing": "+z"})).len(), 1);
    assert_eq!(select_faces_ok(&box_doc, &box_built, serde_json::json!({"facing": "top"})).len(), 1);
    assert_eq!(select_faces_ok(&box_doc, &box_built, serde_json::json!({"facing": [0, 0, 1]})).len(), 1);
    assert_eq!(select_faces_ok(&box_doc, &box_built, serde_json::json!({"on": "body", "at": {"x": "max"}})).len(), 1);
    assert_eq!(select_faces_ok(&box_doc, &box_built, serde_json::json!({"band": {"z": [-1, 1]}})).len(), 4);
    assert_eq!(select_faces_ok(&box_doc, &box_built, serde_json::json!({"nearest": [0, 0, 100]})).len(), 1);
    assert_eq!(
        select_faces_ok(&box_doc, &box_built, serde_json::json!({"any": [{"facing": "+z"}, {"facing": "-z"}]})).len(),
        2
    );

    // Cylinder: 1 cylinder face parallel to Z + 2 plane caps.
    let cyl_doc = graph(serde_json::json!({
        "units": "mm", "root": 0,
        "nodes": [{"op": "cylinder", "r": 10, "h": 20}]
    }));
    let cyl_built = build_node(&cyl_doc, 0, DVec3::ZERO).unwrap();
    assert_eq!(select_faces_ok(&cyl_doc, &cyl_built, serde_json::json!({"surface": "cylinder"})).len(), 1);
    assert_eq!(select_faces_ok(&cyl_doc, &cyl_built, serde_json::json!({"surface": "cylinder", "parallel": "z"})).len(), 1);
    assert_eq!(select_faces_ok(&cyl_doc, &cyl_built, serde_json::json!({"surface": "plane"})).len(), 2);

    // Cone: revolved trapezoid creates 1 cone face parallel to Z + 2 plane caps.
    let cone_doc = graph(serde_json::json!({
        "units": "mm", "root": 0,
        "nodes": [{"op": "revolve", "profile": [[0, 0], [10, 0], [5, 15], [0, 15]]}]
    }));
    let cone_built = build_node(&cone_doc, 0, DVec3::ZERO).unwrap();
    assert_eq!(select_faces_ok(&cone_doc, &cone_built, serde_json::json!({"surface": "cone"})).len(), 1);
    assert_eq!(select_faces_ok(&cone_doc, &cone_built, serde_json::json!({"surface": "cone", "parallel": "z"})).len(), 1);

    // Sphere: 1 sphere face.
    let sphere_doc = graph(serde_json::json!({
        "units": "mm", "root": 0,
        "nodes": [{"op": "sphere", "r": 10}]
    }));
    let sphere_built = build_node(&sphere_doc, 0, DVec3::ZERO).unwrap();
    assert_eq!(select_faces_ok(&sphere_doc, &sphere_built, serde_json::json!({"surface": "sphere"})).len(), 1);

    // Torus: 1 torus face parallel to Z.
    let torus_doc = graph(serde_json::json!({
        "units": "mm", "root": 0,
        "nodes": [{"op": "torus", "major": 20, "minor": 5}]
    }));
    let torus_built = build_node(&torus_doc, 0, DVec3::ZERO).unwrap();
    assert_eq!(select_faces_ok(&torus_doc, &torus_built, serde_json::json!({"surface": "torus"})).len(), 1);
    assert_eq!(select_faces_ok(&torus_doc, &torus_built, serde_json::json!({"surface": "torus", "parallel": "z"})).len(), 1);

    // B-spline: non-uniformly scaled sphere converts to exact rational B-spline surface.
    let bspline_doc = graph(serde_json::json!({
        "units": "mm", "root": 1,
        "nodes": [
            {"op": "sphere", "r": 10},
            {"op": "scale", "child": 0, "by": {"x": 2, "y": 1, "z": 1}}
        ]
    }));
    let bspline_built = build_node(&bspline_doc, 1, DVec3::ZERO).unwrap();
    assert_eq!(select_faces_ok(&bspline_doc, &bspline_built, serde_json::json!({"surface": "bspline"})).len(), 1);

    // Expect mismatch refuses clearly.
    let target: FaceTarget = serde_json::from_value(serde_json::json!({
        "selector": {"facing": "+z"},
        "expect": {"count": 2}
    }))
    .unwrap();
    let err = select_face_target(&box_doc, &box_built.shape, &target, &box_built.lineage, 0, "test")
        .err()
        .expect("expect mismatch should fail");
    assert!(err.to_string().contains("expected 2") && err.to_string().contains("matched 1"), "got: {err}");
}

#[test]
fn face_to_edge_traversal_and_expect_faces() {
    let doc = drilled_plate();
    let built = build_node(&doc, doc.root, DVec3::ZERO).unwrap();

    // Unfiltered traversal from top face: 4 outer edges + 1 hole circle = 5 edges.
    let top_edges = select_edges_ok(&doc, &built, serde_json::json!({
        "faces": {"facing": "+z"},
        "expectFaces": {"count": 1}
    }));
    assert_eq!(top_edges.len(), 5);

    // Filtered traversal from top face: only the top hole rim (1 edge).
    let hole_rim = select_edges_ok(&doc, &built, serde_json::json!({
        "faces": {"facing": "+z"},
        "expectFaces": {"count": 1},
        "edges": {"curve": "circle", "role": "hole"}
    }));
    assert_eq!(hole_rim.len(), 1);
    assert!((hole_rim[0].centre.z - 5.0).abs() < 1e-6);

    // Wrong expectFaces refuses cleanly.
    let err = select_edges(
        &doc,
        &built.shape,
        &edge_selector(serde_json::json!({
            "faces": {"facing": "+z"},
            "expectFaces": {"count": 2}
        })),
        &built.lineage,
        doc.root,
        "test",
    )
    .err()
    .expect("expectFaces mismatch should refuse");
    assert!(err.to_string().contains("expected 2") && err.to_string().contains("matched 1"), "got: {err}");

    // End-to-end fillet driven by faces().edges() traversal succeeds cleanly.
    let filleted_doc = graph(serde_json::json!({
        "units": "mm", "root": 4,
        "nodes": [
            {"op": "cuboid", "size": {"x": 40, "y": 40, "z": 10}},
            {"op": "cylinder", "r": 4, "h": 20},
            {"op": "translate", "child": 1, "by": {"x": 0, "y": 0, "z": 0}},
            {"op": "difference", "base": 0, "tools": [2], "blend": 0},
            {"op": "fillet", "child": 3, "radius": 1.5, "selector": {
                "faces": {"facing": "+z"},
                "expectFaces": {"count": 1},
                "edges": {"curve": "circle", "role": "hole"}
            }, "expect": {"count": 1}}
        ]
    }));
    let part = build_part(&filleted_doc).expect("fillet via faces().edges() builds");
    assert!(part.shape.signed_volume() < 40.0 * 40.0 * 10.0 - PI * 16.0 * 10.0);
}

#[test]
fn not_plus_at_computes_extrema_over_surviving_set() {
    // On a 40×30×20 box: top edges are at z=+10, uprights at z=0, bottom edges at z=-10.
    // Excluding top-face edges and taking at: { z: "max" } MUST select the 4 uprights at z=0
    // (legacy global extrema returned empty!).
    let box_doc = graph(serde_json::json!({
        "units": "mm", "root": 0,
        "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}}]
    }));
    let box_built = build_node(&box_doc, 0, DVec3::ZERO).unwrap();
    let uprights = select_edges_ok(&box_doc, &box_built, serde_json::json!({
        "not": {"facing": "+z"},
        "at": {"z": "max"}
    }));
    assert_eq!(uprights.len(), 4);
    for edge in &uprights {
        assert!(edge.centre.z.abs() < 1e-6, "expected upright centre z=0, got {:?}", edge.centre);
    }

    // On a stepped block (base z∈[0,10], tower z∈[10,25]): excluding `on: "tower"` and
    // taking `at: { z: "max" }` on faces MUST pick the base's step face at z=10.
    let step_doc = graph(serde_json::json!({
        "units": "mm", "root": 4,
        "nodes": [
            {"op": "cuboid", "size": {"x": 40, "y": 30, "z": 10}, "tag": "base"},
            {"op": "translate", "child": 0, "by": {"x": 0, "y": 0, "z": 5}},
            {"op": "cuboid", "size": {"x": 16, "y": 16, "z": 15}, "tag": "tower"},
            {"op": "translate", "child": 2, "by": {"x": 0, "y": 0, "z": 17.5}},
            {"op": "union", "children": [1, 3], "blend": 0}
        ]
    }));
    let step_built = build_node(&step_doc, 4, DVec3::ZERO).unwrap();
    let base_top = select_faces_ok(&step_doc, &step_built, serde_json::json!({
        "not": {"on": "tower"},
        "at": {"z": "max"}
    }));
    assert_eq!(base_top.len(), 1);
    assert!((base_top[0].centre.z - 10.0).abs() < 1e-4, "expected z=10, got {:?}", base_top[0].centre);
}

#[test]
fn any_joint_corner_fillet_creates_shared_spherical_corner_patch_with_exact_volume() {
    // Select the 3 mutually perpendicular edges meeting at corner (+20, +15, +10)
    // using `any` (OR) so OCCT fillets all three in ONE rolling-ball pass.
    let r = 4.0;
    let doc = graph(serde_json::json!({
        "units": "mm", "root": 1,
        "nodes": [
            {"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}},
            {
                "op": "fillet",
                "child": 0,
                "radius": r,
                "expect": {"count": 3},
                "selector": {
                    "any": [
                        {"parallel": "x", "at": {"y": "max", "z": "max"}},
                        {"parallel": "y", "at": {"x": "max", "z": "max"}},
                        {"parallel": "z", "at": {"x": "max", "y": "max"}}
                    ]
                }
            }
        ]
    }));
    let part = build_part(&doc).expect("joint-corner `any` fillet builds");
    let built = build_node(&doc, 1, DVec3::ZERO).unwrap();

    // 6 original planar faces + 3 cylindrical fillet strips + 1 spherical corner patch = 10 faces.
    let planes = select_faces_ok(&doc, &built, serde_json::json!({"surface": "plane"}));
    let cylinders = select_faces_ok(&doc, &built, serde_json::json!({"surface": "cylinder"}));
    let spheres = select_faces_ok(&doc, &built, serde_json::json!({"surface": "sphere"}));
    assert_eq!(planes.len(), 6);
    assert_eq!(cylinders.len(), 3);
    assert_eq!(spheres.len(), 1, "one rolling-ball pass must build the shared spherical corner patch");

    // Closed-form volume: box minus 3 truncated quarter-round strips minus corner cube less 1/8 sphere.
    let (lx, ly, lz) = (40.0, 30.0, 20.0);
    let strips = ((lx - r) + (ly - r) + (lz - r)) * r * r * (1.0 - PI / 4.0);
    let corner = r * r * r * (1.0 - PI / 6.0);
    let expected = lx * ly * lz - strips - corner;
    let actual = part.shape.signed_volume();
    assert!((actual - expected).abs() < 1e-3, "expected {expected:.4}, got {actual:.4}");
}

#[test]
fn mixed_frame_tilted_deck_sliced_flat_distinguishes_deck_and_world_faces() {
    // Build an FK01-style mixed-frame solid:
    // A 60×40×10 deck tilted +12° around -Y (so local +X climbs along +Z and local +Z tilts toward -X),
    // elevated to (0, 0, 20), drilled perpendicular to the deck along deck.z, and sliced flat on top
    // by a world horizontal plane at z = 25.
    let deg = 12.0_f64;
    let rad = deg.to_radians();
    let (s, c) = rad.sin_cos();
    // Rotation by +12° around -Y = rotation by -12° around +Y:
    // x' = (cos θ, 0, sin θ), y' = (0, 1, 0), z' = (-sin θ, 0, cos θ).
    let deck_x = [c, 0.0, s];
    let deck_y = [0.0, 1.0, 0.0];
    let deck_z = [-s, 0.0, c];
    let deck_frame = serde_json::json!({
        "origin": [0.0, 0.0, 20.0],
        "x": deck_x,
        "y": deck_y,
        "z": deck_z
    });

    // Build deck and hole in deck frame, then rotate by -12° around +Y and translate to z=20,
    // then slice off everything above world z = 25 with a world-aligned cutter.
    let doc = graph(serde_json::json!({
        "units": "mm", "root": 6,
        "nodes": [
            {"op": "cuboid", "size": {"x": 60, "y": 40, "z": 10}, "tag": "deck"},
            {"op": "cylinder", "r": 4, "h": 30, "tag": "hole"},
            {"op": "difference", "base": 0, "tools": [1], "blend": 0},
            {"op": "rotate", "child": 2, "axis": {"x": 0, "y": 1, "z": 0}, "degrees": -deg},
            {"op": "translate", "child": 3, "by": {"x": 0, "y": 0, "z": 20}},
            // World-horizontal cutter spanning z ∈ [27.5, 67.5]: slices the high +X nose of the
            // tilted deck flat while keeping the central deck hole intact.
            {"op": "cuboid", "size": {"x": 120, "y": 120, "z": 40}, "tag": "slice"},
            {"op": "difference", "base": 4, "tools": [7], "blend": 0},
            {"op": "translate", "child": 5, "by": {"x": 0, "y": 0, "z": 47.5}}
        ]
    }));
    let built = build_node(&doc, doc.root, DVec3::ZERO).unwrap();

    // 1. World "+z" picks ONLY the flat world-horizontal cut face at z = 27.5.
    let world_top = select_faces_ok(&doc, &built, serde_json::json!({"facing": "+z"}));
    assert_eq!(world_top.len(), 1);
    assert!((world_top[0].centre.z - 27.5).abs() < 1e-4);

    // 2. Arbitrary vector `deck_z` picks ONLY the 12°-tilted deck top face.
    let deck_top_vec = select_faces_ok(&doc, &built, serde_json::json!({"facing": deck_z}));
    assert_eq!(deck_top_vec.len(), 1);
    assert!(deck_top_vec[0].normal.unwrap().dot(DVec3::from(deck_z)) > 0.9999);

    // 3. Frame-scoped `in: deck, facing: "+z"` picks the exact same tilted deck top face!
    let deck_top_frame = select_faces_ok(&doc, &built, serde_json::json!({
        "in": deck_frame,
        "facing": "+z"
    }));
    assert_eq!(deck_top_frame.len(), 1);
    assert!(deck_top_frame[0].face.identity() == deck_top_vec[0].face.identity());

    // 4. `faces({ on: "deck", facing: deck_z }).edges({ curve: "circle", role: "hole" })` selects
    //    ONLY the tilted top hole rim on the deck face.
    let tilted_rim = select_edges_ok(&doc, &built, serde_json::json!({
        "faces": {"on": "deck", "facing": deck_z},
        "expectFaces": {"count": 1},
        "edges": {"curve": "circle", "role": "hole"}
    }));
    assert_eq!(tilted_rim.len(), 1);
    // Hole centre on the tilted top face sits at origin + 5 * deck_z.
    let expected_center = DVec3::new(0.0, 0.0, 20.0) + 5.0 * DVec3::from(deck_z);
    assert!(tilted_rim[0].circle.as_ref().unwrap().centre.distance(expected_center) < 1e-3);

    // 5. Frame-scoped `at` + `parallel`: bottom-back edge along deck.x at deck y=max, z=min.
    let deck_edge = select_edges_ok(&doc, &built, serde_json::json!({
        "in": deck_frame,
        "parallel": "x",
        "at": {"y": "max", "z": "min"}
    }));
    assert_eq!(deck_edge.len(), 1);
    let expected_mid = DVec3::new(0.0, 20.0, 20.0) - 5.0 * DVec3::from(deck_z);
    assert!(deck_edge[0].centre.distance(expected_mid) < 1e-3);

    // 6. Frame-scoped `band` around deck z = [-6, -4] isolates ONLY the tilted bottom face.
    let deck_bottom = select_faces_ok(&doc, &built, serde_json::json!({
        "in": deck_frame,
        "band": {"z": [-6.0, -4.0]}
    }));
    assert_eq!(deck_bottom.len(), 1);
    assert!(deck_bottom[0].normal.unwrap().dot(-DVec3::from(deck_z)) > 0.9999);
}

#[test]
fn open_face_shell_box_tube_filleted_stepped_lineage_and_refusals() {
    // 1. Open-top 40×30×20 box, wall = 2 mm:
    //    exact volume = 40*30*20 - 36*26*18 = 7152.0 mm³, 0 voids, outer tag preserved ONLY on 5 outer faces.
    let open_box = graph(serde_json::json!({
        "units": "mm", "root": 1,
        "nodes": [
            {"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}, "tag": "outer"},
            {"op": "shell", "child": 0, "thickness": 2, "open": {"selector": {"facing": "+z"}, "expect": {"count": 1}}, "tag": "wall"}
        ]
    }));
    let part = build_part(&open_box).expect("open-top box builds");
    assert_eq!(part.shape.internal_void_count(), 0);
    assert!((part.shape.signed_volume() - 7152.0).abs() < 1e-3, "got {}", part.shape.signed_volume());
    assert_eq!(unique_faces(part.shape.faces().collect()).len(), 11);

    let built = build_node(&open_box, 1, DVec3::ZERO).unwrap();
    let outer_faces = select_faces_ok(&open_box, &built, serde_json::json!({"on": "outer"}));
    assert_eq!(outer_faces.len(), 5, "only the 5 surviving outer faces keep tag `outer`");
    let outer_bottom_edges = select_edges_ok(&open_box, &built, serde_json::json!({
        "on": "outer",
        "at": {"z": "min"}
    }));
    assert_eq!(outer_bottom_edges.len(), 4);
    for edge in &outer_bottom_edges {
        assert!((edge.centre.z - (-10.0)).abs() < 1e-6);
    }

    // 2. Open-both-ends cylinder via `any`: r=20, h=30, t=2 -> volume = π*(400 - 324)*30 = 2280π.
    let tube = graph(serde_json::json!({
        "units": "mm", "root": 1,
        "nodes": [
            {"op": "cylinder", "r": 20, "h": 30},
            {
                "op": "shell",
                "child": 0,
                "thickness": 2,
                "open": {
                    "selector": {"any": [{"facing": "+z"}, {"facing": "-z"}]},
                    "expect": {"count": 2}
                }
            }
        ]
    }));
    let tube_part = build_part(&tube).expect("open-both-ends tube builds");
    assert_eq!(tube_part.shape.internal_void_count(), 0);
    let expected_tube = 2280.0 * PI;
    assert!((tube_part.shape.signed_volume() - expected_tube).abs() < 1e-2, "got {}", tube_part.shape.signed_volume());
    assert_eq!(unique_faces(tube_part.shape.faces().collect()).len(), 4);

    // 3. Filleted box open at top: outer corner r=6, wall t=2 -> inner corner r=4.
    let filleted_open = graph(serde_json::json!({
        "units": "mm", "root": 2,
        "nodes": [
            {"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}},
            {"op": "fillet", "child": 0, "radius": 6, "selector": "|Z"},
            {"op": "shell", "child": 1, "thickness": 2, "open": {"selector": {"facing": "+z"}, "expect": {"count": 1}}}
        ]
    }));
    let fpart = build_part(&filleted_open).expect("filleted open-top box builds");
    assert_eq!(fpart.shape.internal_void_count(), 0);
    let a_out = 40.0 * 30.0 - (4.0 - PI) * 36.0;
    let a_in = 36.0 * 26.0 - (4.0 - PI) * 16.0;
    let expected_f = a_out * 20.0 - a_in * 18.0;
    assert!((fpart.shape.signed_volume() - expected_f).abs() < 5e-2, "expected {expected_f}, got {}", fpart.shape.signed_volume());

    // 4. Stepped base + boss open at bottom (both round and sharp corners) keeps `between: ["base", "boss"]`.
    for corners in ["round", "sharp"] {
        let stepped = graph(serde_json::json!({
            "units": "mm", "root": 5,
            "nodes": [
                {"op": "cuboid", "size": {"x": 50, "y": 40, "z": 16}, "tag": "base"},
                {"op": "translate", "child": 0, "by": {"x": 0, "y": 0, "z": 8}},
                {"op": "cuboid", "size": {"x": 24, "y": 20, "z": 14}, "tag": "boss"},
                {"op": "translate", "child": 2, "by": {"x": 0, "y": 0, "z": 23}},
                {"op": "union", "children": [1, 3], "blend": 0},
                {"op": "shell", "child": 4, "thickness": 2, "corners": corners, "open": {"selector": {"facing": "-z"}, "expect": {"count": 1}}}
            ]
        }));
        let spart = build_part(&stepped).unwrap_or_else(|e| panic!("stepped open shell ({corners}) failed: {e}"));
        assert_eq!(spart.shape.internal_void_count(), 0);
        let sbuilt = build_node(&stepped, 5, DVec3::ZERO).unwrap();
        let seam = select_edges_ok(&stepped, &sbuilt, serde_json::json!({"between": ["base", "boss"]}));
        assert_eq!(seam.len(), 4, "outer seam between base and boss survives open shell ({corners})");
    }

    // 5. Refusals: wall too thick, opening all faces, expect count mismatch.
    let too_thick = refusal_of(
        r#"{"units":"mm","root":1,"nodes":[{"op":"cuboid","size":{"x":10,"y":10,"z":10}},{"op":"shell","child":0,"thickness":6,"open":{"selector":{"facing":"+z"}}}]}"#,
    );
    assert!(too_thick.contains("shells"), "got: {too_thick}");

    let all_open = refusal_of(
        r#"{"units":"mm","root":1,"nodes":[{"op":"cuboid","size":{"x":20,"y":20,"z":20}},{"op":"shell","child":0,"thickness":2,"open":{"selector":{"surface":"plane"}}}]}"#,
    );
    assert!(all_open.contains("opens all 6 faces"), "got: {all_open}");

    let wrong_expect = refusal_of(
        r#"{"units":"mm","root":1,"nodes":[{"op":"cuboid","size":{"x":20,"y":20,"z":20}},{"op":"shell","child":0,"thickness":2,"open":{"selector":{"facing":"+z"},"expect":{"count":2}}}]}"#,
    );
    assert!(wrong_expect.contains("expected 2"), "got: {wrong_expect}");
}

#[test]
fn legacy_v1_selectors_and_closed_shell_keep_exact_parity() {
    // Legacy compact string `>Z and |X`, legacy `adjacentTo`, and legacy closed shell (open omitted).
    let doc = graph(serde_json::json!({
        "units": "mm", "root": 3,
        "nodes": [
            {"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}, "tag": "body"},
            {"op": "fillet", "child": 0, "radius": 4, "selector": ">Z and |X", "expect": {"count": 2}},
            {"op": "chamfer", "child": 1, "distance": 1, "selector": {"adjacentTo": {"faceNormal": "-z"}, "parallel": "y"}, "expect": {"count": 2}},
            {"op": "shell", "child": 2, "thickness": 1.5}
        ]
    }));
    let part = build_part(&doc).expect("legacy v1 chain + closed shell builds");
    assert_eq!(part.shape.internal_void_count(), 1, "closed shell preserves 1 internal void");
}
