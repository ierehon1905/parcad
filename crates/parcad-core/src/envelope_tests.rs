use super::*;
use serde_json::json;

fn refusal(graph: serde_json::Value) -> String {
    parse_doc(graph).expect_err("this graph must be refused")
}

#[test]
fn a_feature_this_host_lacks_is_named_with_the_writer_s_words() {
    let message = refusal(json!({
        "units": "mm", "root": 0,
        "requires": [{ "feature": "gyroid-infill", "after": "0.1.4", "what": "gyroid infill" }],
        "nodes": [{ "op": "sphere", "r": 1 }]
    }));
    assert!(message.contains("this part uses gyroid infill (\"gyroid-infill\"), which needs a parcad released after 0.1.4"), "{message}");
    assert!(message.contains(&format!("This host is parcad {HOST_VERSION}: update it")), "{message}");
}

#[test]
fn a_known_feature_reads() {
    let doc = parse_doc(json!({
        "units": "mm", "root": 0,
        "requires": [{ "feature": "section-curves", "after": "0.0.6", "what": "curved sections" }],
        "nodes": [{ "op": "sphere", "r": 1 }]
    }))
    .unwrap();
    assert_eq!(doc.requires.len(), 1);
}

#[test]
fn a_graph_without_requires_is_an_older_writer_and_reads() {
    parse_doc(json!({ "root": 0, "nodes": [{ "op": "cylinder", "r": 1, "h": 2 }] })).unwrap();
}

#[test]
fn a_field_nothing_reads_is_refused_rather_than_dropped() {
    let message = refusal(json!({
        "units": "mm", "root": 0,
        "nodes": [{ "op": "cylinder", "r": 2, "h": 4, "chamfer": 1 }]
    }));
    assert!(message.starts_with("node 0 (cylinder) has a field \"chamfer\" this host does not read"), "{message}");
}

#[test]
fn defaults_written_out_are_not_unknown_fields() {
    parse_doc(json!({
        "units": "mm", "root": 1,
        "nodes": [
            { "op": "extrude", "profile": [[0, 0], [1, 0], [0, 1]], "height": 1, "draft": 0 },
            { "op": "fillet", "child": 0, "radius": 0.1, "selector": "|Z", "tag": null,
              "recipe": { "continuity": "tangent", "corner": "rollingBall" } }
        ]
    }))
    .unwrap();
}

#[test]
fn an_unknown_op_names_the_node_and_the_update() {
    let message = refusal(json!({ "root": 0, "nodes": [{ "op": "gyroid", "cell": 4 }] }));
    assert!(message.starts_with("node 0 has op \"gyroid\", which this host does not read"), "{message}");
    assert!(!message.contains("expected one of"), "{message}");
}

#[test]
fn a_missing_field_is_named_on_its_node() {
    let message = refusal(json!({ "root": 1, "nodes": [
        { "op": "sphere", "r": 1 }, { "op": "cylinder", "r": 2 }
    ] }));
    assert!(message.starts_with("node 1 (cylinder) has no \"h\""), "{message}");
}

#[test]
fn a_wrong_value_names_its_field() {
    let message = refusal(json!({ "root": 0, "nodes": [
        { "op": "extrude", "height": 2, "profile": [[0, 0], [10, 0], { "wiggle": [5, 5] }, [0, 10]] }
    ] }));
    assert!(message.starts_with("node 0 (extrude), field \"profile\": a section entry is"), "{message}");
    let message = refusal(json!({ "root": 0, "nodes": [{ "op": "sphere", "r": "big" }] }));
    assert_eq!(
        message,
        "node 0 (sphere), field \"r\": expected f64, got the string \"big\". The DSL writes this field \
         from sphere(r), so the call that made node 0 was given the wrong argument."
    );
}

#[test]
fn a_wrong_type_in_a_known_field_does_not_blame_the_host_s_age() {
    let message = refusal(json!({ "units": "mm", "root": 1, "nodes": [
        { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
        { "op": "rotate", "child": 0, "axis": 0, "degrees": 0 }
    ] }));
    assert_eq!(
        message,
        "node 1 (rotate), field \"axis\": expected a point { x, y, z }, got the number 0. The DSL \
         writes this field from .rotate(axis, degrees), so the call that made node 1 was given \
         the wrong argument."
    );
    assert!(!message.contains("too old"), "{message}");
    assert!(!message.contains("V3"), "{message}");
}

#[test]
fn units_other_than_millimetres_are_refused() {
    let message = refusal(json!({ "units": "in", "root": 0, "nodes": [{ "op": "sphere", "r": 1 }] }));
    assert!(message.contains("millimetres only"), "{message}");
}

#[test]
fn a_requires_this_host_cannot_read_says_so() {
    let message = refusal(json!({ "root": 0, "requires": { "parcad": "9.9" }, "nodes": [{ "op": "sphere", "r": 1 }] }));
    assert!(message.starts_with("the graph's requires is an object"), "{message}");
    let message = refusal(json!({ "root": "0", "nodes": [{ "op": "sphere", "r": 1 }] }));
    assert!(message.starts_with("the graph's root is a string"), "{message}");
}

#[test]
fn a_check_key_nothing_reads_is_refused_with_the_key_that_was_meant() {
    let graph = |check: serde_json::Value| {
        json!({ "units": "mm", "root": 2, "checks": [check], "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 }, "tag": "top" },
            { "op": "cuboid", "size": { "x": 5, "y": 5, "z": 5 }, "tag": "stacks" },
            { "op": "bodies", "bodies": [{ "name": "top", "child": 0 }, { "name": "stacks", "child": 1 }] }
        ] })
    };
    let message = refusal(graph(json!({ "clear": ["top", "stacks"], "clearance": 0.2 })));
    assert!(
        message.starts_with("check 1 has no key \"clearance\" (write atLeast instead). A check's keys are clear,"),
        "{message}"
    );
    let message = refusal(graph(json!({ "thickness": { "min": 1 } })));
    assert!(message.starts_with("check 1 has no key \"thickness\" (write wall instead)"), "{message}");
    let message = refusal(graph(json!({ "clear": "top" })));
    assert!(message.starts_with("check 1 could not be read: "), "{message}");
    let message = refusal(graph(json!({ "holes": { "radius": 3 } })));
    assert_eq!(message, "check 1: holes reads a diameter, as a request writes Ø — write diameter: 6 for a radius of 3.");
    let message = refusal(json!({ "units": "mm", "root": 0, "checks": { "clear": [] }, "nodes": [{ "op": "sphere", "r": 1 }] }));
    assert!(message.starts_with("the graph's checks is an object"), "{message}");
    let doc = parse_doc(graph(json!({ "clear": ["top", "stacks"], "atLeast": 0.2, "why": "coins" }))).unwrap();
    assert_eq!(doc.checks.len(), 1);
    assert_eq!(doc.checks[0].why.as_deref(), Some("coins"));
    let doc = parse_doc(graph(json!({ "clear": ["top", "stack"] }))).unwrap();
    let err = doc.topo_order().unwrap_err().to_string();
    assert!(err.contains("names a body \"stack\" the part does not return"), "{err}");
}

#[test]
fn a_null_where_a_number_goes_is_refused_with_the_list_to_write() {
    let graph = |check: serde_json::Value| {
        json!({ "units": "mm", "root": 0, "checks": [check], "nodes": [{ "op": "sphere", "r": 1 }] })
    };
    assert_eq!(
        refusal(graph(json!({ "size": { "is": [250, 140, null] } }))),
        "check 1 could not be read: size.is has null for z: write [250, 140, z] with the z you mean. Each number \
         in it is held, so none can be left open; a script's NaN or undefined arrives here as null."
    );
    let message = refusal(graph(json!({ "holes": { "diameter": 6, "at": [[10, null]] } })));
    assert!(message.starts_with("check 1 could not be read: holes.at[0] has null for n2: write [10, n2] with"), "{message}");
    let message = refusal(graph(json!({ "wall": { "min": null } })));
    assert!(message.starts_with("check 1 could not be read: wall.min is null where a number goes"), "{message}");
    let brief = json!({ "units": "mm", "root": 0, "brief": { "envelope": [256, null, null] }, "nodes": [{ "op": "sphere", "r": 1 }] });
    let message = refusal(brief);
    assert!(message.starts_with("the brief could not be read: envelope has null for y and z: write [256, y, z]"), "{message}");
    let message = refusal(graph(json!({ "wall": { "min": "thick" } })));
    assert!(message.starts_with("check 1 could not be read: wall.min: invalid type: string"), "{message}");
}

#[test]
fn an_unknown_top_level_field_is_refused() {
    let message = refusal(json!({ "root": 0, "lattice": {}, "nodes": [{ "op": "sphere", "r": 1 }] }));
    assert!(message.contains("top-level field \"lattice\""), "{message}");
}

fn treating(target: serde_json::Value) -> serde_json::Value {
    let mut node = json!({ "op": "fillet", "child": 0, "radius": 1 });
    node.as_object_mut()
        .unwrap()
        .extend(target.as_object().unwrap().clone());
    json!({ "units": "mm", "root": 1, "nodes": [
        { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } }, node
    ] })
}

#[test]
fn a_query_key_nothing_reads_is_refused_on_its_node_and_field() {
    let message = refusal(treating(
        json!({ "selector": { "at": { "z": "max" }, "faceNormal": "+z" } }),
    ));
    assert!(
        message.starts_with(
            "node 1 (fillet), field \"selector\": an edge query has no key \"faceNormal\" \
             (write facing: \"+z\" instead). Its keys are generatedBy,"
        ),
        "{message}"
    );
    assert!(
        message.contains("and not. If a newer parcad wrote the part"),
        "{message}"
    );

    let message = refusal(treating(
        json!({ "vertices": { "at": { "z": "max" }, "dihedral": "convex" } }),
    ));
    assert!(
        message.starts_with(
            "node 1 (fillet), field \"vertices\": a vertex query has no key \"dihedral\""
        ),
        "{message}"
    );
}

#[test]
fn a_bad_value_inside_a_treatment_target_names_the_target() {
    let message = refusal(treating(json!({ "selector": { "at": { "z": "top" } } })));
    assert_eq!(
        message,
        "node 1 (fillet), field \"selector\": at.z must be \"min\" or \"max\", not \"top\".",
        "a value this host knows to be wrong is not a newer writer"
    );
    let message = refusal(treating(json!({ "selector": { "curve": "arc" } })));
    assert!(
        message.starts_with("node 1 (fillet), field \"selector\": unknown variant `arc`"),
        "{message}"
    );
    let message = refusal(treating(
        json!({ "selector": ">Z", "expect": { "count": -1 } }),
    ));
    assert!(
        message.starts_with("node 1 (fillet), field \"expect\": "),
        "{message}"
    );
    assert!(!message.contains("untagged"), "{message}");
}

#[test]
fn a_treatment_takes_edges_or_corners() {
    let message = refusal(treating(json!({})));
    assert!(
        message.starts_with("node 1 (fillet) has no \"selector\""),
        "{message}"
    );
    let message = refusal(treating(
        json!({ "selector": ">Z", "vertices": ">X and >Y and >Z" }),
    ));
    assert!(
        message.starts_with("node 1 (fillet), field \"vertices\": a treatment takes selector for edges or vertices"),
        "{message}"
    );
    parse_doc(treating(
        json!({ "selector": null, "vertices": { "at": { "x": "max" } } }),
    ))
    .unwrap();
    parse_doc(treating(
        json!({ "selector": { "on": "lip", "at": { "z": "max" } }, "expect": { "count": 4 } }),
    ))
    .unwrap();
}

#[test]
fn a_query_key_nothing_reads_is_refused_on_a_patch_too() {
    let message = refusal(json!({ "units": "mm", "root": 1, "nodes": [
        { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
        { "op": "patch", "child": 0, "selector": { "role": "boundary", "top": true } }
    ] }));
    assert!(
        message.starts_with(
            "node 1 (patch), field \"selector\": an edge query has no key \"top\" (write at: { z: \"max\" } instead)"
        ),
        "{message}"
    );
}

#[test]
fn open_face_shell_and_v2_selectors_parse_and_refuse_bad_keys() {
    let ok_shell = parse_doc(json!({
        "units": "mm", "root": 1,
        "requires": [
            { "feature": "face-selectors", "after": "0.0.60", "what": "face selectors" },
            { "feature": "shell-open-faces", "after": "0.0.60", "what": "open-face shells" }
        ],
        "nodes": [
            { "op": "cuboid", "size": { "x": 40, "y": 30, "z": 20 } },
            { "op": "shell", "child": 0, "thickness": 2, "open": { "selector": { "facing": "+z", "at": { "z": "max" } }, "expect": { "count": 1 } } }
        ]
    }))
    .unwrap();
    assert_eq!(ok_shell.nodes.len(), 2);

    let bad = refusal(json!({
        "units": "mm", "root": 1,
        "nodes": [
            { "op": "cuboid", "size": { "x": 40, "y": 30, "z": 20 } },
            { "op": "shell", "child": 0, "thickness": 2, "open": { "selector": { "kind": "plane" } } }
        ]
    }));
    assert!(bad.contains("a face query has no key \"kind\" (write surface: \"plane\" instead)"), "{bad}");

    // Face-traversal edge selector reads cleanly on fillet.
    parse_doc(treating(json!({
        "selector": {
            "faces": { "surface": "plane", "facing": [0.0, -0.20791169, 0.9781476] },
            "expectFaces": { "count": 1 },
            "edges": { "curve": "circle", "role": "hole" }
        },
        "expect": { "count": 4 }
    })))
    .unwrap();
}

#[test]
fn an_anchor_names_a_body_the_part_returns() {
    let anchored = |body: serde_json::Value, root_is_bodies: bool, z: serde_json::Value| {
        let mut anchor = json!({ "name": "usb", "origin": { "x": 0, "y": 0, "z": 0 }, "z": z });
        if !body.is_null() {
            anchor["body"] = body;
        }
        let (nodes, root) = if root_is_bodies {
            (json!([{ "op": "sphere", "r": 1 }, { "op": "bodies", "bodies": [{ "name": "board", "child": 0 }] }]), 1)
        } else {
            (json!([{ "op": "sphere", "r": 1 }]), 0)
        };
        json!({ "units": "mm", "root": root, "nodes": nodes, "anchors": [anchor] })
    };
    let up = json!({ "x": 0, "y": 0, "z": 1 });
    assert_eq!(parse_doc(anchored(json!("board"), true, up.clone())).unwrap().anchors[0].body.as_deref(), Some("board"));
    assert!(parse_doc(anchored(serde_json::Value::Null, false, up.clone())).is_ok());
    let message = refusal(anchored(json!("lid"), true, up.clone()));
    assert!(message.contains("anchor \"usb\" is on a body \"lid\" the part does not return; its bodies are board"), "{message}");
    let message = refusal(anchored(serde_json::Value::Null, true, up.clone()));
    assert!(message.contains("names no body, and this part returns several (board): say which it is on"), "{message}");
    let message = refusal(anchored(json!("board"), false, up));
    assert!(message.contains("this part is one shape with no named bodies"), "{message}");
    let message = refusal(anchored(serde_json::Value::Null, false, json!({ "x": 0, "y": 0, "z": 0 })));
    assert!(message.contains("a z that points somewhere"), "{message}");
}
