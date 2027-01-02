use super::*;

/// The rule every inset is held to, on wires drawn by hand: a valley's
/// corner is allowed exactly as far as the two offsets meet, and every
/// other departure from the distance is named for what it is.
#[test]
fn an_inset_is_measured_point_by_point_with_only_a_valley_allowed_past_the_distance() {
    let l = polygon_wire(&[[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [60.0, 60.0], [60.0, 100.0], [0.0, 100.0]]);
    let right = polygon_wire(&[[10.0, 10.0], [90.0, 10.0], [90.0, 50.0], [50.0, 50.0], [50.0, 90.0], [10.0, 90.0]]);
    let report = l.measure_inset(&right, 10.0, SLIP_TOLERANCE_MM).unwrap();
    assert!(report.short_mm < 1e-6 && report.excess_mm < 1e-6, "{report:?}");
    // The corner opposite (60,60) sits on the bisector 10·√2 from it.
    assert!((report.valley_mm - 10.0 * 2f64.sqrt()).abs() < 1e-6, "{report:?}");
    assert!(report.valley_at.distance(DVec3::new(50.0, 50.0, 0.0)) < 1e-6, "{report:?}");
    assert!(report.area_mm2 < report.outline_area_mm2);

    // Pulled past where the offsets meet, the same corner is excess with
    // no valley to explain it, at the point it was measured.
    let too_deep = polygon_wire(&[[10.0, 10.0], [90.0, 10.0], [90.0, 50.0], [45.0, 45.0], [50.0, 90.0], [10.0, 90.0]]);
    let report = l.measure_inset(&too_deep, 10.0, SLIP_TOLERANCE_MM).unwrap();
    assert!((report.excess_mm - (15.0 * 2f64.sqrt() - 10.0)).abs() < 1e-6, "{report:?}");
    assert!(report.excess_at.distance(DVec3::new(45.0, 45.0, 0.0)) < 1e-6, "{report:?}");

    // A fold or a wall thinner than asked is short, wherever a wrong offset
    // leaves the rest.
    let square = polygon_wire(&[[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]]);
    let shifted = polygon_wire(&[[-7.0, -8.0], [9.0, -8.0], [9.0, 8.0], [-7.0, 8.0]]);
    let report = square.measure_inset(&shifted, 2.0, SLIP_TOLERANCE_MM).unwrap();
    assert!((report.short_mm - 1.0).abs() < 1e-6, "{report:?}");
    assert!((report.short_at.x - 9.0).abs() < 1e-6, "{report:?}");
    assert!((report.excess_mm - 1.0).abs() < 1e-6, "{report:?}");
    assert!((report.excess_at.x + 7.0).abs() < 1e-6, "{report:?}");

    // A step shallower than the distance: the corner at (87,30) is nearer
    // the right edge (13 mm) than the corner it belongs to (10·√2), and
    // lies on the step edge's offset line, so it is the valley's.
    let step = polygon_wire(&[[0.0, 0.0], [100.0, 0.0], [100.0, 40.0], [97.0, 40.0], [97.0, 60.0], [0.0, 60.0]]);
    let kept = polygon_wire(&[[10.0, 10.0], [90.0, 10.0], [90.0, 30.0], [87.0, 30.0], [87.0, 50.0], [10.0, 50.0]]);
    let report = step.measure_inset(&kept, 10.0, SLIP_TOLERANCE_MM).unwrap();
    assert!(report.short_mm < 1e-6 && report.excess_mm < 1e-6, "{report:?}");
    assert!((report.valley_mm - 10.0 * 2f64.sqrt()).abs() < 1e-6, "{report:?}");
}

/// A face's normals from one projector are `Face::normal_at`'s, to the bit,
/// on every kind of face a part is made of: planes, a revolved spline, a
/// skinned loft and a fillet.
#[test]
fn a_face_s_normals_from_one_projector_are_each_point_s_own() {
    let part = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"revolve","profile":[[0,0],[12,0],{"spline":[[14,6],[9,14]]},[6,20],[0,20]]},
        {"op":"loft","sections":[
            {"z":0,"outline":[[-8,-8],[8,-8],{"through":[11,0]},[8,8],[-8,8]]},
            {"z":8,"outline":[[-6,-7],[7,-6],{"through":[10,1]},[6,7],[-7,6]]},
            {"z":16,"outline":[[-5,-5],[5,-5],{"through":[7,0]},[5,5],[-5,5]]}]},
        {"op":"translate","child":1,"by":{"x":0,"y":0,"z":18}},
        {"op":"union","children":[0,2],"blend":0},
        {"op":"fillet","child":3,"radius":1,"selector":">Z"}
    ]}));
    let shape = build(&part).unwrap();
    let mut asked = 0;
    for face in shape.faces() {
        let mut normals = face.normals();
        for edge in face.edges() {
            for at in [edge.start_point(), edge.end_point()] {
                assert_eq!(normals.at(at).to_array().map(f64::to_bits), face.normal_at(at).to_array().map(f64::to_bits));
                asked += 1;
            }
        }
    }
    assert!(asked > 40, "{asked} points");
}

/// A curve meeting an edge at a re-entrant corner offsets, and its corner
/// lands where two edges' would: on the bisector of the tangents,
/// `distance / cos(turn / 2)` from the corner. OCCT's offset builder
/// failed every such outline until
/// `vendor/occt-sys/patches/0008-offset-a-curve-past-a-re-entrant-corner.patch`.
#[test]
fn a_curve_meeting_an_edge_at_a_re_entrant_corner_insets_to_the_corner_two_edges_would() {
    use opencascade::curve::InsetOutcome;
    let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
    // The Bezier arrives at (40,125) heading 9.46° below the edge that
    // leaves it toward (0,125): a 9.46° turn toward the inside.
    let bezier = Edge::bspline(&[p(200.0, 100.0), p(170.0, 140.0), p(100.0, 135.0), p(40.0, 125.0)], &[0.0, 1.0], &[4, 4], 3).unwrap();
    let outline = Wire::from_edges(&[
        Edge::segment(p(0.0, 0.0), p(200.0, 0.0)),
        Edge::segment(p(200.0, 0.0), p(200.0, 100.0)),
        bezier,
        Edge::segment(p(40.0, 125.0), p(0.0, 125.0)),
        Edge::segment(p(0.0, 125.0), p(0.0, 0.0)),
    ]);
    let InsetOutcome::Built(inset, report) = outline.inset(10.0, SLIP_TOLERANCE_MM).unwrap() else {
        panic!("the offset builder gave up on a curve meeting an edge at a re-entrant corner");
    };
    let edges: Vec<Edge> = inset.to_shape().edges().collect();
    assert_eq!(edges.len(), 5);
    assert!(report.short_mm < SLIP_TOLERANCE_MM && report.excess_mm < SLIP_TOLERANCE_MM, "{report:?}");
    // 10 / cos(4.73°) = 10.034 from (40,125), on the edge's offset y = 115:
    // 0.034 past the distance, which is under the tolerance and so not
    // a valley the report has to name, but exactly the corner two edges
    // would make.
    let turn = (10f64 / 60.0).atan();
    let corner = p(40.0, 125.0) + DVec3::new((turn / 2.0).sin(), -(turn / 2.0).cos(), 0.0) * (10.0 / (turn / 2.0).cos());
    assert!((corner.y - 115.0).abs() < 1e-9);
    assert!(
        edges.iter().any(|e| e.start_point().distance(corner) < 1e-3 || e.end_point().distance(corner) < 1e-3),
        "no inset vertex at {corner:?}: {:?}",
        edges.iter().map(|e| (e.start_point(), e.end_point())).collect::<Vec<_>>()
    );
}

/// The first part refused for a curve at a re-entrant corner: a tray
/// round a ten-point spline that meets a straight edge at a 7° inward
/// turn, inset 18. The spline is cut at its curvature extrema into four
/// pieces on the way, each of whose parallels is extended too, and the
/// 13 mm edge past the corner has no parallel of its own at 18.
#[test]
fn a_spline_tray_insets_at_a_depth_its_short_edge_does_not_survive() {
    use opencascade::curve::InsetOutcome;
    let json = r#"[[0,0],[960,0],[960,180],{"spline":[[954.8387096774193,250],[929.0322580645161,320],[877.4193548387096,375],[805.1612903225806,405],[722.5806451612902,410],[619.3548387096774,385],[516.1290322580645,340],[392.258064516129,285],[258.06451612903226,245],[123.87096774193549,228]]},[13,215],[0,215]]"#;
    let entries: Vec<parcad_core::section::SectionEntry> = serde_json::from_str(json).unwrap();
    let section = parcad_core::section::resolve(&entries, "p").unwrap();
    let (outline, _) = section_wire_fitted(&section, |[x, y]| DVec3::new(x, y, -9.0), "p").unwrap();
    let InsetOutcome::Built(inset, report) = outline.inset(18.0, SLIP_TOLERANCE_MM).unwrap() else {
        panic!("the offset builder gave up on the spline tray");
    };
    assert!(report.short_mm < SLIP_TOLERANCE_MM && report.excess_mm < SLIP_TOLERANCE_MM, "{report:?}");
    assert!(report.area_mm2 < report.outline_area_mm2, "{report:?}");
    let edges: Vec<Edge> = inset.to_shape().edges().collect();
    assert_eq!(edges.len(), 7, "{:?}", edges.iter().map(|e| (e.start_point(), e.end_point())).collect::<Vec<_>>());
}

#[test]
fn a_curve_from_a_function_is_measured_against_it_and_refused_past_its_bound() {
    // A quarter circle of radius 10 as one cubic Hermite piece: at its
    // middle it bends 0.152 mm inside the circle, under the remainder's
    // √2 · 10 · (π/2)⁴ / 384 = 0.2255 mm.
    let k = std::f64::consts::FRAC_PI_6 * 10.0;
    let section = |within: f64| {
        let json = format!(
            r#"[[0,0],[10,0],{{"bspline":[[10,{k}],[{k},10]],"knots":[0,0,0,0,1.5707963267948966,1.5707963267948966,1.5707963267948966,1.5707963267948966],"within":{within},"certified":true,"check":[[7.0710678118654755,7.0710678118654755]]}},[0,10]]"#
        );
        let entries: Vec<parcad_core::section::SectionEntry> = serde_json::from_str(&json).unwrap();
        parcad_core::section::resolve(&entries, "quarter").unwrap()
    };
    let place = |p: [f64; 2]| DVec3::new(p[0], p[1], 0.0);
    let (built, deviation) = measuring_fits(|| section_wire(&section(0.2256), place, "quarter"));
    built.unwrap();
    let deviation = deviation.deviation_mm.unwrap();
    assert!((deviation - (10.0 - 6.963495408493621 * std::f64::consts::SQRT_2)).abs() < 1e-6, "{deviation}");
    let (refused, _) = measuring_fits(|| section_wire(&section(0.1), place, "quarter"));
    let err = refused.err().unwrap().to_string();
    assert!(err.contains("past the 1.000e-1 mm the script stated (certified)"), "{err}");
}

/// docs/PERCEPTION.md, "The print-check round": a grille that nicks a screw boss. A 30 x 30 x 5
/// plate with a 6 x 6 x 8 boss on it, cut by a 2 mm slot 3 deep whose
/// floor runs 1 mm into the boss: 2 x 30 x 2 = 120 mm³ leaves the plate,
/// which is the target, and 1 x 6 x 1 = 6 mm³ leaves the boss, which the
/// cut was not for. A tag on the whole union says nothing more and is
/// not reported; a cut that meets one feature only reports nothing.
#[test]
fn a_collision_names_its_two_features_and_the_volume_it_took() {
    let doc: Doc = serde_json::from_str(r#"{"units":"mm","root":6,"nodes":[
        {"op":"cuboid","size":{"x":30,"y":30,"z":5},"tag":"plate"},
        {"op":"translate","child":0,"by":{"x":0,"y":0,"z":2.5}},
        {"op":"cuboid","size":{"x":6,"y":6,"z":8},"tag":"boss"},
        {"op":"translate","child":2,"by":{"x":0,"y":0,"z":9}},
        {"op":"union","children":[1,3],"blend":0,"tag":"body"},
        {"op":"cuboid","size":{"x":2,"y":40,"z":3},"tag":"grille"},
        {"op":"difference","base":4,"tools":[7],"blend":0},
        {"op":"translate","child":5,"by":{"x":3,"y":0,"z":4.5}}]}"#).unwrap();
    let part = build_part(&doc).unwrap();
    assert_eq!(part.collisions.len(), 1, "{:?}", part.collisions);
    let c = &part.collisions[0];
    assert_eq!((c.cut.as_str(), c.target.as_str(), c.feature.as_str()), ("grille", "plate", "boss"));
    assert!((c.removed_mm3 - 6.0).abs() < 1e-6, "{}", c.removed_mm3);
    assert!((DVec3::from_array(c.at) - DVec3::new(2.5, 0.0, 5.5)).length() < 1e-6, "{:?}", c.at);
    assert!((DVec3::from_array(c.extent_mm) - DVec3::new(1.0, 6.0, 1.0)).length() < 1e-6, "{:?}", c.extent_mm);
    assert!((part.shape.signed_volume() - (4500.0 + 288.0 - 126.0)).abs() < 1e-6);

    // The same cut with the boss out of its reach takes from the plate alone.
    let mut alone = doc.clone();
    alone.nodes[7].op = Op::Translate { child: 5, by: V3::new(-10.0, 0.0, 4.5) };
    assert!(build_part(&alone).unwrap().collisions.is_empty());

    // Rotated as a whole, the place turns with the part.
    let mut turned = doc.clone();
    turned.nodes.push(parcad_core::graph::Node {
        op: Op::Rotate { child: 6, axis: V3::new(0.0, 0.0, 1.0), degrees: 90.0 },
        tag: None,
        material: None,
        hole_cutter: None,
    });
    turned.root = 8;
    let c = &build_part(&turned).unwrap().collisions[0];
    assert!((DVec3::from_array(c.at) - DVec3::new(0.0, 2.5, 5.5)).length() < 1e-6, "{:?}", c.at);
    assert!((DVec3::from_array(c.extent_mm) - DVec3::new(6.0, 1.0, 1.0)).length() < 1e-6, "{:?}", c.extent_mm);
}

#[test]
fn composed_selector_finds_one_physical_box_edge() {
    let shape = AdHocShape::make_box_point_point(
        DVec3::new(-40.0, -30.0, -4.0),
        DVec3::new(40.0, 30.0, 4.0),
    )
    .0;

    // The explorer reaches an edge through both of its neighbouring faces.
    // The selector must pass the physical edge once to the fillet builder.
    let selector = EdgeSelector::Directional(">Z and >Y and |X".to_owned());
    let selected = select_edges(&empty_doc(), &shape, &selector, &EdgeLineage::default(), 0, "body").unwrap();
    assert_eq!(selected.len(), 1);
}

/// The selector a session wrote as `">Z and not |Z"` and could not say:
/// docs/COIN_HOLDER_REVIEW.md, L2.
#[test]
fn a_not_takes_its_edges_out_before_the_extrema_are_taken() {
    let shape = AdHocShape::make_box_point_point(
        DVec3::new(-20.0, -10.0, -5.0),
        DVec3::new(20.0, 10.0, 5.0),
    )
    .0;
    let query = |not: Option<EdgeQuery>| {
        EdgeSelector::Query(EdgeQuery {
            dihedral: Some(Dihedral::Convex),
            not: not.map(Box::new),
            ..Default::default()
        })
    };
    let all = select_edges(&empty_doc(), &shape, &query(None), &EdgeLineage::default(), 0, "body").unwrap();
    assert_eq!(all.len(), 12, "a box has twelve edges and every one is convex");

    // Every outside edge except the four upright ones: the doc comment's
    // own example, and the eight that are left are the two rectangles.
    let without_uprights = select_edges(
        &empty_doc(),
        &shape,
        &query(Some(EdgeQuery { parallel: Some(AxisRef::Axis(Axis::Z)), ..Default::default() })),
        &EdgeLineage::default(),
        0,
        "body",
    )
    .unwrap();
    assert_eq!(without_uprights.len(), 8);

    // The extrema are taken among what survives: the top four edges are
    // all at z = 5, so removing them leaves `at: { z: "max" }` naming the
    // four uprights, whose centres are the next highest.
    let top = EdgeSelector::Query(EdgeQuery {
        at: Some(EdgeExtrema { z: Some(parcad_core::selectors::Extreme::Max), ..Default::default() }),
        ..Default::default()
    });
    let untouched = select_edges(&empty_doc(), &shape, &top, &EdgeLineage::default(), 0, "body").unwrap();
    assert_eq!(untouched.len(), 4);
    let EdgeSelector::Query(mut with_not) = top else { unreachable!() };
    with_not.not = Some(Box::new(EdgeQuery {
        at: Some(EdgeExtrema { z: Some(parcad_core::selectors::Extreme::Max), ..Default::default() }),
        parallel: Some(AxisRef::Axis(Axis::X)),
        ..Default::default()
    }));
    let rest = select_edges(&empty_doc(), &shape, &EdgeSelector::Query(with_not), &EdgeLineage::default(), 0, "body").unwrap();
    assert_eq!(rest.len(), 2, "the top four less the two running along x");
}

#[test]
fn circular_edges_adjacent_to_top_face_select_only_top_hole_rim() {
    let body = AdHocShape::make_box_point_point(
        DVec3::new(-20.0, -20.0, -4.0),
        DVec3::new(20.0, 20.0, 4.0),
    )
    .0;
    let cutter = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
    let shape = body.subtract(&cutter).shape;
    let selector = EdgeSelector::Query(EdgeQuery {
        generated_by: None,
        curve: Some(CurveKind::Circle),
        role: Some(EdgeRole::Hole),
        adjacent_to: Some(parcad_core::selectors::AdjacentFace {
            face_normal: AxisDirection::PosZ,
        }),
        at: None,
        ..Default::default()
    });

    let selected =
        select_edges(&empty_doc(), &shape, &selector, &EdgeLineage::default(), 0, "drilled").unwrap();
    assert_eq!(selected.len(), 1);
}

#[test]
fn provenance_keeps_the_first_hole_after_a_later_cut() {
    let body = AdHocShape::make_box_point_point(
        DVec3::new(-20.0, -20.0, -4.0),
        DVec3::new(20.0, 20.0, 4.0),
    )
    .0;
    let first_tool = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
    let first_cut = body.subtract(&first_tool);
    let lineage = EdgeLineage::default().through_boolean(
        EdgeLineage::default(),
        &first_cut,
        Some("mount_holes"),
    );

    let second_tool = AdHocShape::make_cylinder(DVec3::new(12.0, 0.0, -8.0), 3.0, 16.0).0;
    let later_cut = first_cut.shape.subtract(&second_tool);
    let lineage = lineage.through_boolean(EdgeLineage::default(), &later_cut, None);
    let selector = EdgeSelector::Query(EdgeQuery {
        generated_by: Some("mount_holes".to_owned()),
        curve: Some(CurveKind::Circle),
        role: Some(EdgeRole::Hole),
        adjacent_to: Some(parcad_core::selectors::AdjacentFace {
            face_normal: AxisDirection::PosZ,
        }),
        at: None,
        ..Default::default()
    });

    let selected = select_edges(&empty_doc(), &later_cut.shape, &selector, &lineage, 0, "later_cut").unwrap();
    assert_eq!(selected.len(), 1);
}

/// The editor offers to swap a directional selector for
/// `{ generatedBy: tag }`, so this must only report a tag that selects the
/// *same* edges. A tag covering these and more would make the offered edit
/// treat edges the author never selected.
#[test]
fn a_tag_is_equivalent_only_when_it_selects_exactly_the_same_edges() {
    let body = AdHocShape::make_box_point_point(
        DVec3::new(-20.0, -20.0, -4.0),
        DVec3::new(20.0, 20.0, 4.0),
    )
    .0;
    let tool = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
    let cut = body.subtract(&tool);
    let lineage =
        EdgeLineage::default().through_boolean(EdgeLineage::default(), &cut, Some("hole"));

    // The cut creates two rims, top and bottom, and both carry the tag.
    let rim_query = |adjacent| {
        EdgeSelector::Query(EdgeQuery {
            curve: Some(CurveKind::Circle),
            role: Some(EdgeRole::Hole),
            adjacent_to: adjacent,
            ..Default::default()
        })
    };
    let both = select_edges(&empty_doc(), &cut.shape, &rim_query(None), &lineage, 0, "drilled").unwrap();
    assert_eq!(both.len(), 2);
    let both: Vec<Edge> = both.into_iter().flat_map(|edge| edge.edges).collect();
    assert_eq!(lineage.equivalent_sources(&both), ["hole"]);

    let top = select_edges(
        &empty_doc(),
        &cut.shape,
        &rim_query(Some(parcad_core::selectors::AdjacentFace {
            face_normal: AxisDirection::PosZ,
        })),
        &lineage,
        0,
        "drilled",
    )
    .unwrap();
    assert_eq!(top.len(), 1);
    // `hole` also owns the bottom rim, so it is not a replacement for a
    // selector that picked only the top one.
    let top: Vec<Edge> = top.into_iter().flat_map(|edge| edge.edges).collect();
    assert!(lineage.equivalent_sources(&top).is_empty());
}

#[test]
fn edge_expectation_reports_a_topology_change_and_lists_the_edges() {
    let shape = AdHocShape::make_box_point_point(
        DVec3::new(-5.0, -5.0, -5.0),
        DVec3::new(5.0, 5.0, 5.0),
    )
    .0;
    let selector = EdgeSelector::Query(EdgeQuery {
        curve: Some(CurveKind::Line),
        ..Default::default()
    });
    let matched = select_edges(&empty_doc(), &shape, &selector, &EdgeLineage::default(), 0, "box").unwrap();
    let error = check_edge_expectation(
        EdgeExpectation { count: Some(4), ..Default::default() },
        &matched,
        0,
        &selector,
        7,
        "top_hole_rims",
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("expected 4 edge(s), but matched 12"), "{error}");
    assert!(error.contains("shortest first"), "{error}");
    assert!(error.contains("10.00 mm line at"), "{error}");
    assert!(error.contains("convex 90°"), "{error}");
}

#[test]
fn a_refusal_that_names_no_node_is_named_by_the_node_it_rose_through() {
    let doc = cube_at(5.0);
    let named = named_at(&doc, 1, anyhow::anyhow!("the curve could not be fitted"));
    assert_eq!(format!("{named:#}"), "node 1 (untagged): the curve could not be fitted");
    let inner = named_at(&doc, 0, anyhow::anyhow!("node 0 (untagged) is a box of 0 x 1 x 1 mm"));
    assert_eq!(format!("{:#}", named_at(&doc, 1, inner)), "node 0 (untagged) is a box of 0 x 1 x 1 mm", "the innermost node is kept");
}

/// A shared volume is not a penetration depth and `touching` is not a
/// seat: both were read as if they were, and both are now measured.
/// docs/COIN_HOLDER_REVIEW.md §2.3.
#[test]
fn a_fit_says_how_deep_it_reaches_and_how_much_it_touches() {
    // 10 mm cubes overlapping by 0.4 mm: a 0.4 × 10 × 10 slab of shared
    // material, 0.4 mm thick wherever it is thickest.
    let deep = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(9.6, 0.0, 0.0)).unwrap()).unwrap();
    assert_eq!(deep.verdict, "interfering");
    assert!((deep.interference_mm3 - 40.0).abs() < 1e-6, "{deep:?}");
    let depth = deep.depth_mm.expect("a depth for an overlap");
    assert!((depth - 0.4).abs() < 1e-3, "depth {depth} is not 0.4: {deep:?}");
    let at = deep.deepest_mm.expect("where it is deepest");
    assert!((at[0] - 4.8).abs() < 1e-2, "deepest at {at:?}");

    // Face to face: a seat, the whole 10 × 10 face, in one patch.
    let seated = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 0.0, 0.0)).unwrap()).unwrap();
    assert_eq!(seated.verdict, "touching");
    assert!((seated.contact_mm2.unwrap() - 100.0).abs() < 1e-6, "{seated:?}");
    assert_eq!(seated.contact_patches, Some(1));
    let centre = seated.contact_center_mm.unwrap();
    assert!(centre.iter().zip([5.0, 0.0, 0.0]).all(|(c, want)| (c - want).abs() < 1e-6), "{centre:?}");
    assert!(seated.depth_mm.is_none(), "nothing is shared, so nothing is deep");

    // Half of that face, offset along it.
    let half = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 5.0, 0.0)).unwrap()).unwrap();
    assert_eq!(half.verdict, "touching");
    assert!((half.contact_mm2.unwrap() - 50.0).abs() < 1e-6, "{half:?}");

    // Corner to corner: the same verdict, and no contact at all. This is
    // the pair the session read as a seated stack.
    let corner = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 10.0, 10.0)).unwrap()).unwrap();
    assert_eq!(corner.verdict, "touching");
    assert_eq!(corner.contact_mm2, Some(0.0));
    assert_eq!(corner.contact_patches, Some(0));
}

/// A lid on two bosses touches over two patches, not one: the count is
/// what tells a seat from several stubs.
#[test]
fn a_contact_in_two_places_is_counted_as_two_patches() {
    let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
    let plate = doc(serde_json::json!({"units":"mm","root":0,"nodes":[
        {"op":"cuboid","size":{"x":40,"y":10,"z":4}}
    ]}));
    // Two 5 mm cubes resting on the plate's top face, 24 mm apart.
    let feet = doc(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":5,"y":5,"z":5}},
        {"op":"translate","child":0,"by":{"x":-12,"y":0,"z":4.5}},
        {"op":"cuboid","size":{"x":5,"y":5,"z":5}},
        {"op":"translate","child":2,"by":{"x":12,"y":0,"z":4.5}},
        {"op":"union","children":[1,3],"blend":0}
    ]}));
    let fit = fit_between(&build(&plate).unwrap(), &build(&feet).unwrap()).unwrap();
    assert_eq!(fit.verdict, "touching");
    assert!((fit.contact_mm2.unwrap() - 50.0).abs() < 1e-6, "{fit:?}");
    assert_eq!(fit.contact_patches, Some(2));
}

/// A lid seated on a rim touches it, and how it fits is beside that
/// contact: the lip to the wall. A box on a plate has no such gap.
#[test]
fn a_seated_lid_says_how_far_its_lip_is_from_the_wall() {
    let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
    // 60 × 40 × 20 outside, a 56 × 36 pocket from z = 2 up through the top.
    let base = doc(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":60,"y":40,"z":20}},
        {"op":"translate","child":0,"by":{"x":0,"y":0,"z":10}},
        {"op":"cuboid","size":{"x":56,"y":36,"z":20}},
        {"op":"translate","child":2,"by":{"x":0,"y":0,"z":12}},
        {"op":"difference","base":1,"tools":[3],"blend":0}
    ]}));
    // A plate resting on the rim at z = 20, and a lip 0.3 mm inside the
    // pocket along x and 0.5 mm along y, hanging 4 mm under it.
    let lid = |lip_x: f64, lip_y: f64| {
        doc(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":60,"y":40,"z":3}},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":21.5}},
            {"op":"cuboid","size":{"x":lip_x,"y":lip_y,"z":4}},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":18}},
            {"op":"union","children":[1,3],"blend":0}
        ]}))
    };
    let base = build(&base).unwrap();
    let fit = fit_between(&base, &build(&lid(55.4, 35.0)).unwrap()).unwrap();
    assert_eq!(fit.verdict, "touching");
    let gap = fit.gap_mm.expect("a lip inside a pocket has a gap to the wall");
    assert!((gap - 0.3).abs() < 1e-9, "{fit:?}");
    let [on_base, on_lid] = fit.gap_at_mm.unwrap();
    assert!((on_base[0].abs() - 28.0).abs() < 1e-9 && (on_lid[0].abs() - 27.7).abs() < 1e-9, "{fit:?}");

    // No lip: the plate only rests, and nothing looks across a gap but
    // the pocket's floor, 18 mm under the plate and no part of the fit.
    let plate = doc(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":60,"y":40,"z":3}},
        {"op":"translate","child":0,"by":{"x":0,"y":0,"z":21.5}}
    ]}));
    let rests = fit_between(&base, &build(&plate).unwrap()).unwrap();
    assert_eq!(rests.verdict, "touching");
    assert_eq!(rests.gap_mm, None, "{rests:?}");

    // A lip standing on the pocket's floor holds the plate 1 mm over the
    // rim: nothing can close that, and the lip's 0.3 mm is still the play.
    let stands = doc(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":60,"y":40,"z":3}},
        {"op":"translate","child":0,"by":{"x":0,"y":0,"z":22.5}},
        {"op":"cuboid","size":{"x":55.4,"y":35.0,"z":19}},
        {"op":"translate","child":2,"by":{"x":0,"y":0,"z":11.5}},
        {"op":"union","children":[1,3],"blend":0}
    ]}));
    let stood = fit_between(&base, &build(&stands).unwrap()).unwrap();
    assert_eq!(stood.verdict, "touching");
    assert!((stood.gap_mm.unwrap() - 0.3).abs() < 1e-9, "{stood:?}");

    // Two cubes face to face look at each other nowhere but the contact.
    let seated = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 0.0, 0.0)).unwrap()).unwrap();
    assert_eq!((seated.verdict.as_str(), seated.gap_mm), ("touching", None));
}

/// The review's own worked example: a 5 mm cube sunk 0.4 mm into a plate.
#[test]
fn a_cube_sunk_into_a_plate_reads_the_depth_it_was_sunk() {
    let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
    let plate = doc(serde_json::json!({"units":"mm","root":0,"nodes":[
        {"op":"cuboid","size":{"x":40,"y":40,"z":4}}
    ]}));
    // Half of 5 is 2.5 above the plate's top face at z = 2, less 0.4 sunk.
    let cube = doc(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":5,"y":5,"z":5}},
        {"op":"translate","child":0,"by":{"x":0,"y":0,"z":4.1}}
    ]}));
    let fit = fit_between(&build(&plate).unwrap(), &build(&cube).unwrap()).unwrap();
    assert_eq!(fit.verdict, "interfering");
    assert!((fit.interference_mm3 - 10.0).abs() < 1e-6, "{fit:?}");
    let depth = fit.depth_mm.expect("a depth");
    assert!((depth - 0.4).abs() < 1e-3, "depth {depth} is not 0.4: {fit:?}");
}

#[test]
fn check_fit_measures_a_gap_then_an_overlap() {
    let clear = check_fit(&cube_at(0.0), &cube_at(13.0)).unwrap();
    assert_eq!(clear.verdict, "clear");
    assert!((clear.clearance_mm.unwrap() - 3.0).abs() < 1e-6, "{clear:?}");
    assert_eq!(clear.interference_mm3, 0.0);
    let [on_part, on_reference] = clear.closest_mm.unwrap();
    assert!((on_part[0] - 5.0).abs() < 1e-6 && (on_reference[0] - 8.0).abs() < 1e-6);

    let touching = check_fit(&cube_at(0.0), &cube_at(10.0)).unwrap();
    assert_eq!(touching.verdict, "touching");
    assert!(touching.clearance_mm.unwrap().abs() < 1e-6);

    let overlap = check_fit(&cube_at(0.0), &cube_at(9.5)).unwrap();
    assert_eq!(overlap.verdict, "interfering");
    assert!((overlap.interference_mm3 - 50.0).abs() < 1e-6, "{overlap:?}");
    assert!(overlap.clearance_mm.is_none());
    assert_eq!(overlap.part_bounds, [[-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]]);
}

#[test]
fn a_document_the_cache_was_not_installed_for_is_built_as_itself() {
    let cuboid = |x: f64, y: f64, z: f64| -> Doc {
        serde_json::from_str(&format!(
            r#"{{"root":0,"nodes":[{{"op":"cuboid","size":{{"x":{x},"y":{y},"z":{z}}}}}]}}"#
        ))
        .unwrap()
    };
    let plate = cuboid(40.0, 40.0, 10.0);
    let block = cuboid(19.5, 19.5, 30.0);
    let (lo, hi) = with_reuse(&mut BuildCache::default(), &plate, || {
        build(&plate).unwrap();
        bbox(&build(&block).unwrap())
    });
    assert_eq!((lo, hi), (DVec3::new(-9.75, -9.75, -15.0), DVec3::new(9.75, 9.75, 15.0)));
}

/// A line inserted above a fillet renumbers it, and the cache, keyed by
/// what a subtree is, still serves it: its report must follow it to the
/// new id or the reply loses the treatment's edge count and warning.
#[test]
fn a_reused_treatment_reports_under_its_new_node_id() {
    let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
    let first = doc(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
        {"op":"fillet","child":0,"radius":1,"selector":"|Z"}
    ]}));
    let renumbered = doc(serde_json::json!({"units":"mm","root":2,"nodes":[
        {"op":"sphere","r":1},
        {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
        {"op":"fillet","child":1,"radius":1,"selector":"|Z"}
    ]}));
    let mut cache = BuildCache::default();
    let before = with_reuse(&mut cache, &first, || build_part(&first).unwrap().treatment_edges);
    assert_eq!(before.keys().copied().collect::<Vec<_>>(), [1]);
    let after = with_reuse(&mut cache, &renumbered, || build_part(&renumbered).unwrap().treatment_edges);
    assert_eq!(
        after.values().cloned().collect::<Vec<_>>(),
        [TreatmentEdges { node: 2, edges: 4, convex: 4, concave: 0, before_cuts: Vec::new() }],
        "the fillet is node 2 now",
    );
}

/// The enclosing box holds the tight one, on every kind of face it reads
/// without evaluating and on the ones it hands to the optimiser: a wrong
/// "apart" would put two overlapping tools into one boolean.
#[test]
fn the_enclosing_box_holds_the_tight_one() {
    let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
    let turned = |inner: serde_json::Value| {
        serde_json::json!({"units":"mm","root":1,"nodes":[
            inner, {"op":"rotate","child":0,"axis":{"x":1,"y":2,"z":3},"degrees":37}]})
    };
    let shapes = [
        turned(serde_json::json!({"op":"cuboid","size":{"x":10,"y":6,"z":3}})),
        turned(serde_json::json!({"op":"cylinder","r":4,"h":9})),
        turned(serde_json::json!({"op":"sphere","r":5})),
        turned(serde_json::json!({"op":"torus","major":8,"minor":2})),
        turned(serde_json::json!({"op":"revolve","profile":[[0,-4],[5,-4],[3,4],[0,4]]})),
        turned(serde_json::json!({"op":"extrude","profile":[[0,0],[9,-9],[18,0],{"spline":[[12,6],[6,3]]}],"height":7})),
        serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"fillet","child":0,"radius":2,"selector":"|Z"}]}),
    ];
    for json in shapes {
        let shape = build(&doc(json.clone())).unwrap_or_else(|e| panic!("{json}: {e:#}"));
        let (e0, e1) = shape.bounds_enclosing().unwrap();
        let (t0, t1) = shape.bounds_optimal().unwrap();
        assert!(e0.cmple(t0 + 2e-7).all() && e1.cmpge(t1 - 2e-7).all(), "{json}: {e0:?}..{e1:?} inside {t0:?}..{t1:?}");
        assert!((e0 - t0).abs().max_element() < 12.0 && (e1 - t1).abs().max_element() < 12.0, "{json}: a box of nothing");
    }
}

/// A proof that a shape is inside a box is given, with a hundredth to
/// spare, for every kind of face it encloses, and never for a box the
/// shape leaves: a loft that bulged would otherwise pass unmeasured.
#[test]
fn a_shape_is_proven_within_a_box_only_when_it_is() {
    let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
    let turned = |inner: serde_json::Value| {
        serde_json::json!({"units":"mm","root":1,"nodes":[
            inner, {"op":"rotate","child":0,"axis":{"x":1,"y":2,"z":3},"degrees":37}]})
    };
    let shapes = [
        turned(serde_json::json!({"op":"cuboid","size":{"x":10,"y":6,"z":3}})),
        turned(serde_json::json!({"op":"cylinder","r":4,"h":9})),
        turned(serde_json::json!({"op":"sphere","r":5})),
        turned(serde_json::json!({"op":"torus","major":8,"minor":2})),
        turned(serde_json::json!({"op":"revolve","profile":[[0,-4],[5,-4],[3,4],[0,4]]})),
        turned(serde_json::json!({"op":"extrude","profile":[[0,0],[9,-9],[18,0],{"spline":[[12,6],[6,3]]}],"height":7})),
    ];
    for json in shapes {
        let shape = build(&doc(json.clone())).unwrap_or_else(|e| panic!("{json}: {e:#}"));
        let (t0, t1) = shape.bounds_optimal().unwrap();
        assert!(shape.proven_within(t0 - 0.01, t1 + 0.01), "{json}: not proven inside {t0:?}..{t1:?}");
        for axis in 0..3 {
            let mut inset = DVec3::ZERO;
            inset[axis] = 0.01;
            assert!(!shape.proven_within(t0 + inset, t1), "{json}: proven inside a box it leaves below on axis {axis}");
            assert!(!shape.proven_within(t0, t1 - inset), "{json}: proven inside a box it leaves above on axis {axis}");
        }
    }
}

/// The union check classifies only the points nothing else places: of a
/// cube fused with one at its corner, the three faces the other cube
/// never reached and every point left on the three it cut are on the
/// result, and the one corner buried in the other cube is not.
#[test]
fn only_a_point_off_the_result_is_left_to_classify() {
    let cube = |at: f64| AdHocShape::make_box_point_point(DVec3::splat(at - 5.0), DVec3::splat(at + 5.0)).0;
    let first = cube(0.0);
    let second = cube(5.0);
    let fused = BooleanShape::fuse_all(&first, [&second]);
    let off = fused.shape.hold_faces().grid_off(&first, KEPT_GRID);
    assert_eq!(off.len(), 3, "{off:?}");
    for p in &off {
        assert!((*p - DVec3::splat(5.0)).length() < 1e-9, "{p:?}");
    }
    assert_eq!(fused.shape.classify_points(&off, KEPT_TOLERANCE_MM), [PointState::Inside; 3]);
    // Against a shape it shares nothing with, every point is left.
    assert_eq!(cube(5.0).hold_faces().grid_off(&first, KEPT_GRID).len(), 54);
}

/// Two solids of a union's result may stand apart or touch, and may not
/// share material: that is a boolean that cut nothing.
#[test]
fn pieces_that_run_through_each_other_are_refused() {
    let cube = |at: f64| AdHocShape::make_box_point_point(DVec3::splat(at - 5.0), DVec3::splat(at + 5.0)).0;
    let check = |other: f64| {
        let (first, second) = (cube(0.0), cube(other));
        let both = compound_of([&first, &second].into_iter());
        let doc: Doc = serde_json::from_value(serde_json::json!({"units":"mm","root":2,"nodes":[
            {"op":"sphere","r":1},{"op":"sphere","r":1},{"op":"union","children":[0,1],"blend":0}]}))
        .unwrap();
        require_inputs_kept(&doc, 2, "pair", &[0, 1], &[first, second], &both, &[])
    };
    check(30.0).expect("standing apart");
    check(10.0).expect("touching at a corner");
    let said = check(5.0).expect_err("overlapping").to_string();
    assert!(said.contains("run through each other"), "{said}");
}

/// A curved extrusion placed twice and then moved by an edit is built
/// once, at the origin, and moved: each build answers what a fresh worker
/// builds, face for face, and its tag still names its own faces.
#[test]
fn a_leaf_placed_anywhere_is_built_once_at_the_origin() {
    let placed = |a: f64, b: f64| {
        graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":80,"y":20,"z":4}},
            {"op":"extrude","profile":[[-3,-4],[3,-4],{"through":[5,0]},[3,4],[-3,4]],"height":2},
            {"op":"translate","child":1,"by":{"x":a,"y":0,"z":3},"tag":"left"},
            {"op":"translate","child":1,"by":{"x":b,"y":0,"z":3}},
            {"op":"union","children":[0,2,3],"blend":0}
        ]}))
    };
    let origin_key = |doc: &Doc| (doc.subtree_key(1, &mut vec![None; doc.nodes.len()]).unwrap(), offset_key(DVec3::ZERO));
    let same = |cached: &BuiltPart, fresh: &BuiltPart| {
        assert_eq!(cached.shape.faces_json(), fresh.shape.faces_json());
        assert_eq!(cached.shape.signed_volume().to_bits(), fresh.shape.signed_volume().to_bits());
        let named = |part: &BuiltPart| {
            let faces = &part.names[0];
            let left = faces.tags.iter().find(|(tag, _)| tag == "left").map(|(_, faces)| faces.iter().map(|f| f.center_of_mass().to_array()).collect::<Vec<_>>());
            (left, faces.made_by.clone())
        };
        assert_eq!(named(cached), named(fresh));
    };
    let mut cache = BuildCache::default();
    let first = placed(-20.0, 20.0);
    let built = with_reuse(&mut cache, &first, || build_part(&first).unwrap());
    assert!(cache.entries.contains_key(&origin_key(&first)), "the letter was built at the origin");
    same(&built, &build_part(&first).unwrap());
    let moved = placed(-25.0, 30.0);
    let built = with_reuse(&mut cache, &moved, || build_part(&moved).unwrap());
    same(&built, &build_part(&moved).unwrap());
}

/// One filleted block placed twice, then the same part with a block of
/// its own in each place: one cache key, and each fillet has to own its
/// own edges, which only the path through the moves can say.
#[test]
fn a_treatment_shared_when_cached_reports_under_each_copy_of_it() {
    let shared = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
        {"op":"fillet","child":0,"radius":1,"selector":"|Z"},
        {"op":"translate","child":1,"by":{"x":-15,"y":0,"z":0}},
        {"op":"translate","child":1,"by":{"x":15,"y":0,"z":0}},
        {"op":"union","children":[2,3],"blend":0}
    ]}));
    let apart = graph(serde_json::json!({"units":"mm","root":6,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
        {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
        {"op":"fillet","child":0,"radius":1,"selector":"|Z"},
        {"op":"fillet","child":1,"radius":1,"selector":"|Z"},
        {"op":"translate","child":2,"by":{"x":-15,"y":0,"z":0}},
        {"op":"translate","child":3,"by":{"x":15,"y":0,"z":0}},
        {"op":"union","children":[4,5],"blend":0}
    ]}));
    let owners = |part: &BuiltPart| -> std::collections::BTreeSet<(bool, NodeId)> {
        part.treatment_owners.iter().map(|(edge, &node)| (edge[0][0] < 0, node)).collect()
    };
    let mut cache = BuildCache::default();
    let before = with_reuse(&mut cache, &shared, || build_part(&shared).unwrap());
    assert_eq!(before.treatment_edges.keys().copied().collect::<Vec<_>>(), [1]);
    assert_eq!(owners(&before), [(false, 1), (true, 1)].into());
    let after = with_reuse(&mut cache, &apart, || build_part(&apart).unwrap());
    assert!(served_from(&cache, &apart, &shared), "the union was reused");
    assert_eq!(after.treatment_edges.keys().copied().collect::<Vec<_>>(), [2, 3]);
    assert_eq!(owners(&after), [(false, 3), (true, 2)].into(), "the left block's fillet is node 2");
    let fresh = build_part(&apart).unwrap();
    assert_eq!((after.treatment_owners, after.treatment_edges), (fresh.treatment_owners, fresh.treatment_edges));
}

/// The cuts a treatment was built before are nodes under it, and a hit
/// in a renumbered document names them in that document's numbers.
#[test]
fn a_reused_treatment_names_the_cuts_it_was_built_before_by_their_new_ids() {
    let pocketed = |root: usize, nodes: Vec<serde_json::Value>| graph(serde_json::json!({"units":"mm","root":root,"nodes":nodes}));
    let pocket = |at: usize| {
        vec![
            serde_json::json!({"op":"cuboid","size":{"x":40,"y":40,"z":20}}),
            serde_json::json!({"op":"cuboid","size":{"x":32.45,"y":34.35,"z":20}}),
            serde_json::json!({"op":"translate","child":at + 1,"by":{"x":0,"y":0,"z":1.63}}),
            serde_json::json!({"op":"difference","base":at,"tools":[at + 2],"blend":0}),
            serde_json::json!({"op":"chamfer","child":at + 3,"distance":5.41,"selector":"<Z"}),
        ]
    };
    let first = pocketed(4, pocket(0));
    let renumbered = pocketed(5, std::iter::once(serde_json::json!({"op":"sphere","r":1})).chain(pocket(1)).collect());
    let mut cache = BuildCache::default();
    let before = with_reuse(&mut cache, &first, || build_part(&first).unwrap().treatment_edges);
    assert_eq!(before[&4].before_cuts, [3]);
    let after = with_reuse(&mut cache, &renumbered, || build_part(&renumbered).unwrap().treatment_edges);
    assert!(served_from(&cache, &renumbered, &first), "the chamfer was reused");
    assert_eq!(after.keys().copied().collect::<Vec<_>>(), [5]);
    assert_eq!(after[&5].before_cuts, [4], "the pocket is node 4 now");
}

/// A vertex treatment's count is its corners, which is what
/// `.vertices(…).expect({ count })` counts, so the reply's number can be
/// pasted into it; the three edges meeting there are classified.
#[test]
fn a_vertex_treatment_counts_its_corners_and_classifies_their_edges() {
    let cube: Doc = serde_json::from_value(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":20,"y":20,"z":20}},
        {"op":"fillet","child":0,"radius":2,"vertices":">X and >Y and >Z"}
    ]}))
    .unwrap();
    assert_eq!(
        build_part(&cube).unwrap().treatment_edges.values().cloned().collect::<Vec<_>>(),
        [TreatmentEdges { node: 1, edges: 1, convex: 3, concave: 0, before_cuts: Vec::new() }],
    );
}

#[test]
fn a_part_in_bodies_builds_each_body_apart_and_the_compound_of_them() {
    let part = build_part(&two_body_doc(false)).unwrap();
    assert_eq!(part.bodies.len(), 2);
    assert_eq!(part.bodies[0].name, "near");
    assert_eq!(part.bodies[1].name, "far");
    // Each body is its own closed solid; the compound holds both, unfused.
    assert!((part.bodies[0].shape.signed_volume() - 1000.0).abs() < 1e-6);
    assert!((part.bodies[1].shape.signed_volume() - 1000.0).abs() < 1e-6);
    assert!((part.shape.signed_volume() - 2000.0).abs() < 1e-6);
    assert_eq!(part.shape.faces().count(), 12);
    assert!(part.shape.single_solid().is_none(), "two solids must not unwrap to one");

    let fit = fit_between(&part.bodies[0].shape, &part.bodies[1].shape).unwrap();
    assert_eq!(fit.verdict, "clear");
    assert!((fit.clearance_mm.unwrap() - 3.0).abs() < 1e-6, "{fit:?}");
}

#[test]
fn a_tag_in_one_body_is_not_a_name_the_other_body_can_select_by() {
    // The fillet in `near` asks for `far`'s faces. Nothing of `far` was
    // ever in `near`'s lineage, so this must refuse by name rather than
    // reach across and round the wrong cube.
    let err = match build_part(&two_body_doc(true)) {
        Ok(_) => panic!("a tag from another body selected something"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("far"), "{err}");
    assert!(!err.contains("fillet built"), "{err}");
    // And the same tag is selectable inside its own body.
    let mut doc = two_body_doc(true);
    let Op::Fillet { child, .. } = &mut doc.nodes[3].op else { unreachable!() };
    *child = 2;
    let Op::Bodies { bodies } = &mut doc.nodes[4].op else { unreachable!() };
    bodies[0].child = 0;
    bodies[1].child = 3;
    let part = build_part(&doc).unwrap();
    assert!(part.bodies[1].shape.signed_volume() < 1000.0, "the far cube's edges were rounded");
}

/// A cavity that touches a wall from within, and a ring in the plane of a
/// point: the first ray from the point meets a wall there without telling the side.
#[test]
fn a_ray_that_touches_a_wall_does_not_decide() {
    let moved = |op: serde_json::Value, by: [f64; 3]| (op, by);
    let body = |op: &str, parts: Vec<(serde_json::Value, [f64; 3])>| {
        let mut nodes = vec![serde_json::json!({"op":"cuboid","size":{"x":12,"y":12,"z":8}})];
        let mut others = Vec::new();
        for (part, [x, y, z]) in parts {
            nodes.push(part);
            nodes.push(serde_json::json!({"op":"translate","child":nodes.len() - 1,"by":{"x":x,"y":y,"z":z}}));
            others.push(nodes.len() - 1);
        }
        nodes.push(if op == "union" {
            let children: Vec<usize> = std::iter::once(0).chain(others).collect();
            serde_json::json!({"op":"union","children":children,"blend":0})
        } else {
            serde_json::json!({"op":"difference","base":0,"tools":others,"blend":0})
        });
        let root = nodes.len() - 1;
        build(&serde_json::from_value(serde_json::json!({"units":"mm","root":root,"nodes":nodes})).unwrap()).unwrap()
    };
    let sphere = |r: f64| serde_json::json!({"op":"sphere","r":r});
    let hollow = body("difference", vec![moved(sphere(3.0), [-3.0, -5.0, -1.0])]);
    assert_eq!(hollow.classify_point(DVec3::new(-5.0, -5.0, -1.0), 1e-3), PointState::Outside);
    let ringed = body(
        "union",
        vec![
            moved(serde_json::json!({"op":"torus","major":3,"minor":0.5}), [1.0, -1.0, 5.0]),
            moved(serde_json::json!({"op":"cylinder","r":2,"h":6}), [2.0, -4.0, 5.0]),
        ],
    );
    for p in [DVec3::new(-3.5, -3.5, 5.5), DVec3::new(7.0, 2.5, 5.5), DVec3::new(6.5, 5.5, 5.5)] {
        assert_eq!(ringed.classify_points(&[p], 1e-3), [PointState::Outside], "{p}");
    }
}

/// OpenCASCADE raises nothing for a cut made wrong, so each way of being wrong is made by hand.
#[test]
fn a_cut_made_wrong_is_refused() {
    let cuboid = |a: [f64; 3], b: [f64; 3]| AdHocShape::make_box_point_point(a.into(), b.into()).0;
    let part = cuboid([0.0; 3], [30.0, 20.0, 10.0]);
    let slot = cuboid([10.0, -1.0, 5.0], [14.0, 21.0, 11.0]);
    let tool = CombinedTool { shape: slot.clone(), reach: Reach::of(&slot), vanished: false };
    let check = |result: &Shape| {
        require_cut_made("node 2 (slot)", std::slice::from_ref(&tool), &part, result).map_err(|e| e.to_string())
    };
    check(&BooleanShape::cut_all(&part, [&slot]).shape).unwrap();
    assert!(check(&part).unwrap_err().contains("material was left inside the tool"));
    let half = cuboid([0.0; 3], [10.0, 20.0, 10.0]);
    assert!(check(&half).unwrap_err().contains("the part lost material that no tool reaches"));
    let wide = cuboid([9.0, -1.0, 4.0], [15.0, 21.0, 11.0]);
    assert!(check(&BooleanShape::cut_all(&part, [&wide]).shape).unwrap_err().contains("left no wall"));
}

#[test]
fn a_seam_ending_on_a_rim_does_not_cut_it_in_two() {
    // The bead sits on +X, where the big sphere's seam runs pole to pole,
    // so the seam ends on the bead's rim and the kernel holds the rim as
    // two arcs. It is one edge: the circle where the balls meet, radius
    // sqrt(1 - 0.45^2), since the bead's centre is 7.5 out and
    // 7.5^2 + 1 + 15 cos = 64.
    let big = AdHocShape::make_sphere(DVec3::ZERO, 8.0).0;
    let bead = AdHocShape::make_sphere(DVec3::new(7.5, 0.0, 0.0), 1.0).0;
    let shape = unified(big.union(&bead).shape);
    let edges = selectable_edges(&shape).unwrap();
    let summary: Vec<_> = edges.iter().map(|e| (e.centre, e.length, e.edges.len())).collect();
    assert_eq!(edges.len(), 1, "no seam, no pole, one rim: {summary:?}");
    let rim = &edges[0];
    assert_eq!(rim.edges.len(), 2, "the case is only a test while the kernel splits the rim");
    assert!(rim.curve == EdgeCurveKind::Circle, "the rim reads as a circle");
    assert!(rim.ends[0].distance(rim.ends[1]) < 1e-6, "one closed rim: {:?}", rim.ends);
    let radius = (1.0_f64 - 0.45 * 0.45).sqrt();
    assert!((rim.length - std::f64::consts::TAU * radius).abs() < 1e-2, "{} mm", rim.length);
    assert!(selectable_vertices(&shape).unwrap().is_empty(), "where the seam meets the rim is no corner");
}

#[test]
fn a_box_edge_is_convex_and_a_pocket_floor_edge_is_concave() {
    let block = AdHocShape::make_box_point_point(
        DVec3::new(-20.0, -20.0, 0.0),
        DVec3::new(20.0, 20.0, 10.0),
    )
    .0;
    let pocket = AdHocShape::make_box_point_point(
        DVec3::new(-5.0, -5.0, 5.0),
        DVec3::new(5.0, 5.0, 11.0),
    )
    .0;
    let shape = block.subtract(&pocket).shape;
    let edges = selectable_edges(&shape).unwrap();
    let convex = edges.iter().filter(|e| e.dihedral == Some(Dihedral::Convex)).count();
    let concave = edges.iter().filter(|e| e.dihedral == Some(Dihedral::Concave)).count();
    // Twelve outer edges plus the pocket's four mouth edges are outside
    // corners; its four floor edges and the four upright corners between
    // its walls are inside ones.
    assert_eq!((convex, concave), (16, 8), "{:?}", edges.iter().map(|e| (e.centre, e.dihedral)).collect::<Vec<_>>());
    assert!(edges.iter().all(|e| (e.angle_deg - 90.0).abs() < 1e-6));
}
