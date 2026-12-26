use super::*;

/// At most twelve of a body's anchors are measured, in the order written, the rest counted.
#[test]
fn a_body_s_anchors_past_twelve_are_counted_not_measured() {
    let anchor = |body: &str, i: usize| Anchor {
        name: format!("a{i}"),
        body: Some(body.to_string()),
        origin: V3::new(i as f64, 0.0, 0.0),
        z: V3::new(0.0, 0.0, 1.0),
    };
    let mut doc: Doc = serde_json::from_value(serde_json::json!({ "units": "mm", "root": 0, "nodes": [{ "op": "sphere", "r": 1 }] })).unwrap();
    doc.anchors = (0..20).map(|i| anchor("plate", i)).chain((0..3).map(|i| anchor("lid", i))).collect();
    let (measured, left) = doc.anchors_measured();
    assert_eq!((measured.len(), left), (ANCHORS_MEASURED_PER_BODY + 3, 20 - ANCHORS_MEASURED_PER_BODY));
    assert_eq!(measured[ANCHORS_MEASURED_PER_BODY - 1].name, format!("a{}", ANCHORS_MEASURED_PER_BODY - 1));
    assert_eq!(measured[ANCHORS_MEASURED_PER_BODY].body.as_deref(), Some("lid"));
}

#[test]
fn closed_and_open_shell_nodes_round_trip() {
    let closed: Node = serde_json::from_value(serde_json::json!({
        "op": "shell", "child": 0, "thickness": 2
    }))
    .unwrap();
    let written = serde_json::to_value(&closed).unwrap();
    assert!(written.get("open").is_none());
    assert!(written.get("corners").is_none());

    let open: Node = serde_json::from_value(serde_json::json!({
        "op": "shell",
        "child": 0,
        "thickness": 2,
        "corners": "sharp",
        "open": { "selector": { "facing": "+z", "at": { "z": "max" } }, "expect": { "count": 1 } }
    }))
    .unwrap();
    let Op::Shell { open: Some(target), corners: ShellCorners::Sharp, .. } = &open.op else {
        panic!("expected open sharp shell: {open:?}");
    };
    assert_eq!(target.expect.and_then(|e| e.count), Some(1));
}

#[test]
fn a_blend_under_zero_is_refused_naming_what_a_blend_is() {
    for op in [r#""op":"union","children":[0,1]"#, r#""op":"difference","base":0,"tools":[1]"#] {
        let of = |blend: &str| {
            let doc = format!(
                r#"{{"units":"mm","root":2,"nodes":[{{"op":"sphere","r":4}},{{"op":"sphere","r":3}},{{{op},"blend":{blend}}}]}}"#
            );
            serde_json::from_str::<Doc>(&doc).unwrap().topo_order()
        };
        assert!(of("0").is_ok() && of("1.5").is_ok());
        let why = format!("{:#}", of("-1").unwrap_err());
        assert!(why.contains("node 2 (untagged) blends by -1 mm") && why.contains("zero or more"), "{why}");
    }
}
