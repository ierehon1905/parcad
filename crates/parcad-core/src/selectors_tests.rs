use super::*;
use crate::compat::{
    lower_compact_edge, lower_edge_selector, lower_face_selector, lower_vertex_selector,
};
use serde_json::json;

#[test]
fn parses_composed_directional_selector() {
    assert_eq!(
        parse_edge_selector(">Z and >Y and |X").unwrap(),
        vec![
            EdgeSelectorTerm::Max(Axis::Z),
            EdgeSelectorTerm::Max(Axis::Y),
            EdgeSelectorTerm::Parallel(Axis::X),
        ]
    );
}

#[test]
fn rejects_ambiguous_or_unsupported_syntax() {
    assert!(parse_edge_selector("").is_err());
    assert!(parse_edge_selector("+Z").is_err());
    assert!(parse_edge_selector(">Q").is_err());
    assert!(parse_edge_selector(">Z or >Y").is_err());
}

#[test]
fn a_selector_displays_as_the_script_wrote_it() {
    let query: EdgeSelector =
        serde_json::from_value(json!({ "curve": "circle", "adjacentTo": { "faceNormal": "+z" } })).unwrap();
    assert_eq!(query.to_string(), r#"{"curve":"circle","adjacentTo":{"faceNormal":"+z"}}"#);
    assert_eq!(EdgeSelector::Directional(">Z and |X".into()).to_string(), r#"">Z and |X""#);
    assert_eq!(VertexSelector::Directional(">X and >Y".into()).to_string(), r#"">X and >Y""#);
}

#[test]
fn agrees_with_the_shared_selector_corpus() {
    #[derive(Deserialize)]
    struct Corpus {
        cases: Vec<Case>,
    }
    #[derive(Deserialize)]
    struct Case {
        why: String,
        selector: String,
        edge: Expected,
        vertex: Expected,
    }
    #[derive(Deserialize)]
    struct Expected {
        terms: Option<Vec<String>>,
        spans: Option<Vec<(usize, usize)>>,
        error: Option<ExpectedError>,
    }
    #[derive(Deserialize)]
    struct ExpectedError {
        message: String,
        span: (usize, usize),
    }

    let corpus: Corpus =
        serde_json::from_str(include_str!("../../../eval/selectors.json")).unwrap();

    for case in &corpus.cases {
        for (kind, expected, parsed) in [
            ("edge", &case.edge, parse_edge_selector_spanned(&case.selector)),
            ("vertex", &case.vertex, parse_vertex_selector_spanned(&case.selector)),
        ] {
            let at = format!("{kind} {:?} ({})", case.selector, case.why);
            match (&expected.terms, &expected.error, parsed) {
                (Some(terms), None, Ok(actual)) => {
                    assert_eq!(
                        actual.iter().map(|s| s.term.to_source()).collect::<Vec<_>>(),
                        *terms,
                        "{at}"
                    );
                    if let Some(spans) = &expected.spans {
                        assert_eq!(
                            actual.iter().map(|s| (s.span.start, s.span.end)).collect::<Vec<_>>(),
                            *spans,
                            "{at}: spans"
                        );
                    }
                }
                (None, Some(error), Err(actual)) => {
                    assert_eq!(actual.message, error.message, "{at}");
                    assert_eq!((actual.span.start, actual.span.end), error.span, "{at}: span");
                }
                (_, _, actual) => panic!("{at}: corpus and parser disagree, got {actual:?}"),
            }
        }
    }
}

#[test]
fn agrees_with_the_shared_query_corpus() {
    #[derive(Deserialize)]
    struct Corpus {
        queries: Vec<Case>,
    }
    #[derive(Deserialize)]
    struct Case {
        why: String,
        query: Value,
        edge: Expected,
        vertex: Expected,
        #[serde(default)]
        face: Option<Expected>,
    }
    #[derive(Deserialize)]
    struct Expected {
        error: Option<String>,
    }

    let corpus: Corpus =
        serde_json::from_str(include_str!("../../../eval/selectors.json")).unwrap();
    assert!(corpus.queries.len() >= 10, "the query corpus is missing");

    for case in &corpus.queries {
        for (kind, expected, read) in [
            (
                "edge",
                &case.edge,
                serde_json::from_value::<EdgeSelector>(case.query.clone()).map(|_| ()),
            ),
            (
                "vertex",
                &case.vertex,
                serde_json::from_value::<VertexSelector>(case.query.clone()).map(|_| ()),
            ),
        ] {
            let at = format!("{kind} {} ({})", case.query, case.why);
            assert_eq!(read.map_err(|e| e.to_string()).err(), expected.error, "{at}");
        }
        if let Some(face_expected) = &case.face {
            let at = format!("face {} ({})", case.query, case.why);
            let read = serde_json::from_value::<FaceSelector>(case.query.clone()).map(|_| ());
            assert_eq!(read.map_err(|e| e.to_string()).err(), face_expected.error, "{at}");
        }
    }
}

#[test]
fn a_selector_that_is_neither_string_nor_query_says_what_it_is() {
    let edge = serde_json::from_value::<EdgeSelector>(json!([">Z"])).unwrap_err();
    assert_eq!(
        edge.to_string(),
        "an edge selector is a string such as \">Z\" or a query such as { dihedral: \"convex\" }, not [\">Z\"]"
    );
    let vertex = serde_json::from_value::<VertexSelector>(json!(5)).unwrap_err();
    assert!(vertex.to_string().ends_with(", not 5"), "{vertex}");
    let face = serde_json::from_value::<FaceSelector>(json!(">Z")).unwrap_err();
    assert!(face.to_string().starts_with("a face selector is a query"), "{face}");
}

#[test]
fn deserializes_circular_top_rim_query() {
    let selector: EdgeSelector = serde_json::from_str(
        r#"{"curve":"circle","role":"hole","adjacentTo":{"faceNormal":"+z"}}"#,
    )
    .unwrap();
    assert!(matches!(
        selector,
        EdgeSelector::Query(EdgeQuery {
            curve: Some(CurveKind::Circle),
            role: Some(EdgeRole::Hole),
            adjacent_to: Some(AdjacentFace {
                face_normal: AxisDirection::PosZ
            }),
            ..
        })
    ));
}

#[test]
fn deserializes_angle_direction_and_length_terms() {
    let selector: EdgeSelector = serde_json::from_str(
        r#"{"dihedral":"convex","parallel":"z","longerThan":3}"#,
    )
    .unwrap();
    assert!(matches!(
        selector,
        EdgeSelector::Query(EdgeQuery {
            dihedral: Some(Dihedral::Convex),
            parallel: Some(AxisRef::Axis(Axis::Z)),
            longer_than: Some(l),
            ..
        }) if l == 3.0
    ));
    let smooth: EdgeSelector = serde_json::from_str(r#"{"dihedral":"smooth"}"#).unwrap();
    assert!(matches!(
        smooth,
        EdgeSelector::Query(EdgeQuery { dihedral: Some(Dihedral::Smooth), .. })
    ));
}

#[test]
fn deserializes_feature_scopes() {
    let one: EdgeSelector = serde_json::from_str(r#"{"on":"lip","at":{"z":"max"}}"#).unwrap();
    assert!(matches!(
        one,
        EdgeSelector::Query(EdgeQuery { on: Some(Names::One(ref name)), .. }) if name == "lip"
    ));
    let seam: EdgeSelector =
        serde_json::from_str(r#"{"on":["arm","hub"],"between":["arm","hub"]}"#).unwrap();
    let EdgeSelector::Query(query) = seam else { panic!() };
    assert_eq!(query.named_features(), ["arm", "hub", "arm", "hub"]);
}

#[test]
fn deserializes_named_operation_provenance() {
    let selector: EdgeSelector =
        serde_json::from_str(r#"{"generatedBy":"mount_holes"}"#).unwrap();
    assert!(matches!(
        selector,
        EdgeSelector::Query(EdgeQuery {
            generated_by: Some(ref tag),
            ..
        }) if tag == "mount_holes"
    ));
}

#[test]
fn parses_a_corner_vertex_without_accepting_edge_direction() {
    assert_eq!(
        parse_vertex_selector(">X and >Y and >Z").unwrap(),
        vec![
            EdgeSelectorTerm::Max(Axis::X),
            EdgeSelectorTerm::Max(Axis::Y),
            EdgeSelectorTerm::Max(Axis::Z),
        ]
    );
    assert!(parse_vertex_selector(">X and |Y").is_err());
}

#[test]
fn compat_lowers_compact_and_v1_queries_into_unified_selector_expr() {
    // 1. Compact string preserves global extrema intersected with parallel.
    let compact = lower_compact_edge(">Z and |X").unwrap();
    assert_eq!(
        compact,
        SelectorExpr::And {
            items: vec![
                SelectorExpr::Reduce {
                    input: Box::new(SelectorExpr::All),
                    reduce: ReduceOp::At {
                        axes: vec![AxisExtreme {
                            direction: DirectionRef::Cardinal(AxisDirection::PosZ),
                            extreme: Extreme::Max,
                        }],
                    },
                },
                SelectorExpr::Where {
                    predicate: Predicate::Parallel {
                        direction: DirectionRef::Cardinal(AxisDirection::PosX),
                    },
                },
            ],
        }
    );

    // 2. Legacy v1 `adjacentTo: { faceNormal: "+z" }` lowers identically to v2 `facing: "+z"`.
    let legacy: EdgeSelector =
        serde_json::from_value(json!({ "curve": "circle", "adjacentTo": { "faceNormal": "+z" } })).unwrap();
    let modern: EdgeSelector =
        serde_json::from_value(json!({ "curve": "circle", "facing": "+z" })).unwrap();
    assert_eq!(lower_edge_selector(&legacy).unwrap(), lower_edge_selector(&modern).unwrap());

    // 3. `not` + `at` lowers `Not` INSIDE `Reduce(At)` so extrema run over the surviving set!
    let not_at: EdgeSelector =
        serde_json::from_value(json!({ "at": { "z": "max" }, "not": { "facing": "+z" } })).unwrap();
    let lowered = lower_edge_selector(&not_at).unwrap();
    assert!(matches!(
        lowered,
        SelectorExpr::Reduce {
            ref input,
            reduce: ReduceOp::At { .. }
        } if matches!(input.as_ref(), SelectorExpr::Not { .. })
    ));

    // 4. `in: frame` scopes cardinal directions & `at` into `frame`, while world vectors stay world!
    let tilted = SelectorFrame {
        origin: [0.0, 0.0, 20.0],
        x: [1.0, 0.0, 0.0],
        y: [0.0, 0.9781476, 0.20791169],
        z: [0.0, -0.20791169, 0.9781476],
    };
    let in_cardinal: FaceSelector = serde_json::from_value(json!({
        "in": tilted,
        "facing": "+z",
        "at": { "z": "max" }
    }))
    .unwrap();
    let expr = lower_face_selector(&in_cardinal).unwrap();
    let tilted_ref = Box::new(SelectorFrameRef::Literal(tilted));
    match expr {
        SelectorExpr::Reduce { input, reduce: ReduceOp::At { axes } } => {
            assert_eq!(axes[0].direction, DirectionRef::FrameAxis { frame: tilted_ref.clone(), axis: AxisDirection::PosZ });
            assert_eq!(
                *input,
                SelectorExpr::Where {
                    predicate: Predicate::Facing {
                        direction: DirectionRef::FrameAxis { frame: tilted_ref, axis: AxisDirection::PosZ },
                    }
                }
            );
        }
        other => panic!("unexpected lowered face expr: {other:?}"),
    }

    // World vector `deck.z` inside `in: deck` is NOT double-rotated!
    let in_world_vec: FaceSelector = serde_json::from_value(json!({
        "in": tilted,
        "facing": tilted.z
    }))
    .unwrap();
    assert_eq!(
        lower_face_selector(&in_world_vec).unwrap(),
        SelectorExpr::Where {
            predicate: Predicate::Facing {
                direction: DirectionRef::Vector(tilted.z),
            }
        }
    );

    // 5. Face-to-edge traversal preserves expectFaces and filters on the traversed edges.
    let traversed: EdgeSelector = serde_json::from_value(json!({
        "faces": { "on": "deck", "facing": tilted.z },
        "expectFaces": { "count": 1 },
        "edges": { "curve": "circle", "role": "hole" }
    }))
    .unwrap();
    let lowered = lower_edge_selector(&traversed).unwrap();
    assert_eq!(lowered.named_features(), vec!["deck"]);
    assert!(matches!(lowered, SelectorExpr::And { ref items } if matches!(items[0], SelectorExpr::Traverse { step: Traversal::FaceEdges, expect_from: Some(_), .. })));

    // 6. Vertex selector lowers with `in` frame too.
    let v_sel: VertexSelector = serde_json::from_value(json!({ "in": tilted, "at": { "z": "max" } })).unwrap();
    assert!(matches!(lower_vertex_selector(&v_sel).unwrap(), SelectorExpr::Reduce { reduce: ReduceOp::At { .. }, .. }));
}
