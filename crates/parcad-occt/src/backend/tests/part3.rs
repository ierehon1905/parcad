use super::*;

/// Adjacency must be symmetric, and indexed as the writer says it is.
///
/// Both halves are assumptions the C++ makes and cannot check for itself.
/// The indices come from `TopExp::MapShapes`, while the list they index is
/// written by a separate `TopExp_Explorer` walk — the two agree, but that
/// is a property of OCCT rather than of this code, and if it ever stopped
/// holding every neighbour list would quietly name the wrong faces.
/// Symmetry is the cheap check that catches it: a face's neighbour that
/// does not name it back means the indices are not pointing where the
/// writer thinks.
#[test]
fn face_adjacency_is_symmetric_and_indexed_as_written() {
    use crate::protocol::FaceSummary;

    // A drilled plate: six planes plus the bore, so the answer is known by
    // hand — the bore touches the top and bottom faces and nothing else.
    let body = AdHocShape::make_box_point_point(
        DVec3::new(-20.0, -20.0, -4.0),
        DVec3::new(20.0, 20.0, 4.0),
    )
    .0;
    let cutter = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
    let shape = body.subtract(&cutter).shape;

    let faces: Vec<FaceSummary> = serde_json::from_str(&shape.faces_json())
        .expect("the wrapper's own output must match the protocol schema");
    assert_eq!(faces.len(), shape.faces().count());

    for (index, face) in faces.iter().enumerate() {
        let index = index as u32;
        assert!(face.area_mm2 > 0.0, "face {index} has no area");
        for &neighbour in &face.adjacent {
            assert_ne!(neighbour, index, "a face is not its own neighbour");
            assert!(
                (neighbour as usize) < faces.len(),
                "neighbour {neighbour} is not a face"
            );
            assert!(
                faces[neighbour as usize].adjacent.contains(&index),
                "face {index} names {neighbour}, which does not name it back"
            );
        }
    }

    // The bore is the one cylinder, and a through hole in a plate opens on
    // exactly two faces. Anything else means adjacency is counting edges
    // rather than faces, or missing the seam.
    let bore = faces
        .iter()
        .position(|f| f.surface.kind == "cylinder")
        .expect("the drilled plate has a cylindrical bore");
    assert_eq!(faces[bore].adjacent.len(), 2, "a through hole opens on two faces");

    // And the areas are the closed forms: the bore is pi*d*h through 8 mm
    // of plate, the top face is the 40x40 square less the hole it lost.
    let bore_area = std::f64::consts::PI * 6.0 * 8.0;
    assert!(
        (faces[bore].area_mm2 - bore_area).abs() < 1e-6,
        "bore area {} is not pi*d*h = {bore_area}",
        faces[bore].area_mm2
    );
    let top = faces[bore].adjacent[0] as usize;
    let expected = 40.0 * 40.0 - std::f64::consts::PI * 9.0;
    assert!(
        (faces[top].area_mm2 - expected).abs() < 1e-6,
        "the drilled face measures {} rather than {expected}",
        faces[top].area_mm2
    );
}

/// The mesher's face number and the geometry report's must be the same number.
///
/// This is the join the whole face story rests on: a raycast gives a
/// triangle, `FaceRun` turns that into a face number, and everything that
/// then *describes* that face — surface kind, area, neighbours — is looked
/// up by it. The two walks are not the same code, and once were not the
/// same walk: the writer stopped at the first solid, so a body of two
/// pieces described the second's faces as whatever came next. Two drilled
/// plates that never meet are that body.
///
/// Checked by geometry rather than by index, because two lists agreeing in
/// length proves nothing: every triangle of run *i* has to actually lie on
/// the surface face *i* claims to be.
#[test]
fn a_meshed_faces_triangles_lie_on_the_surface_the_report_describes() {
    use crate::protocol::FaceSummary;

    let plate = |x: f64| {
        let body = AdHocShape::make_box_point_point(
            DVec3::new(x - 20.0, -20.0, -4.0),
            DVec3::new(x + 20.0, 20.0, 4.0),
        )
        .0;
        let cutter = AdHocShape::make_cylinder(DVec3::new(x, 0.0, -8.0), 3.0, 16.0).0;
        body.subtract(&cutter).shape
    };
    let shape = plate(0.0).union(&plate(100.0)).shape;
    assert!(shape.single_solid().is_none(), "the plates never meet");

    let described: Vec<FaceSummary> = serde_json::from_str(&shape.faces_json()).unwrap();
    assert_eq!(described.len(), shape.faces().count(), "both plates' faces are described");
    let mesh = shape.mesh();

    for run in &mesh.faces {
        let surface = &described[run.face].surface;
        for triangle in run.start..run.start + run.count {
            for corner in 0..3 {
                let point = mesh.vertices[mesh.indices[triangle * 3 + corner]];
                // Tessellation sits inside a curved surface, so a vertex is
                // allowed to be short of it by the chord error — but only
                // ever on the surface it was meshed from.
                // The centroid and direction the report gives are enough to
                // place both surfaces this solid has: a plane through its
                // own centre of mass, and a bore whose axis passes through
                // one.
                let centre = DVec3::from_array(described[run.face].centroid);
                let direction =
                    DVec3::from_array(surface.direction.expect("a plane or a cylinder"));
                let off = match surface.kind.as_str() {
                    "plane" => (point - centre).dot(direction).abs(),
                    "cylinder" => {
                        let axis = direction.normalize();
                        let radial = (point - centre) - axis * (point - centre).dot(axis);
                        (radial.length() - surface.radius.expect("a bore has a radius")).abs()
                    }
                    other => panic!("this solid has no {other} face"),
                };
                assert!(
                    off < 0.05,
                    "a triangle of face {} sits {off} mm off the {} it is reported to be",
                    run.face,
                    surface.kind
                );
            }
        }
    }
}

/// The face runs must tile the index buffer, and name the kernel's own faces.
///
/// This is the join everything face-shaped rests on: a viewer turns a
/// raycast hit into a triangle number, the runs turn that into a face
/// number, and anything that later describes or selects that face has to
/// mean the same face by it. Each half fails silently on its own — a
/// mis-tiled buffer highlights a neighbouring patch, and a run numbered by
/// its position rather than by its face still counts to a plausible total.
#[test]
fn face_runs_tile_the_buffer_and_carry_the_kernels_own_face_numbers() {
    // A drilled plate: nine faces, and the bore is the curved one whose
    // triangulation the run boundaries have to survive.
    let body = AdHocShape::make_box_point_point(
        DVec3::new(-20.0, -20.0, -4.0),
        DVec3::new(20.0, 20.0, 4.0),
    )
    .0;
    let cutter = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
    let shape = body.subtract(&cutter).shape;

    let faces = shape.faces().count();
    let mesh = shape.mesh();
    let triangles = mesh.indices.len() / 3;

    assert!(!mesh.faces.is_empty(), "a meshed solid must attribute its triangles");

    // Every triangle belongs to exactly one face: the runs start at zero,
    // meet end to end, and finish at the end of the buffer. A gap would be
    // triangles that belong to no face; an overlap, a triangle claimed by
    // two.
    let mut next = 0;
    for run in &mesh.faces {
        assert_eq!(run.start, next, "face runs must meet end to end");
        assert!(run.count > 0, "a run with no triangles is not a run");
        next += run.count;
    }
    assert_eq!(next, triangles, "the runs must cover the whole index buffer");

    // And the number each run carries is the kernel's face number, not the
    // run's own position. They coincide here — every face of this solid
    // triangulates — so what is being pinned is that they are read from the
    // right place: strictly increasing, and inside the shape's face count.
    assert_eq!(mesh.faces.len(), faces, "this solid's faces all triangulate");
    for (position, run) in mesh.faces.iter().enumerate() {
        assert!(run.face < faces, "face {} is outside the shape's {faces} faces", run.face);
        assert_eq!(run.face, position, "runs are in the shape's own face order");
    }
}

/// The kernel's half of `eval/sections.json`: an extrusion of each outline
/// lowered, or, for `kernel_alone`, its face checked with nothing in front.
#[test]
fn agrees_with_the_shared_section_corpus() {
    use parcad_core::section::{self, SectionEntry};
    use serde_json::Value;
    let corpus: Value = serde_json::from_str(include_str!("../../../../../eval/sections.json")).unwrap();
    let mut wrong = Vec::new();
    let cases = corpus["cases"].as_array().unwrap();
    for case in cases {
        let expected = &case["kernel"];
        if expected.is_null() || expected.get("crashes").is_some() {
            continue;
        }
        let outline = &case["outline"];
        let got = if case["kernel_alone"] == true {
            let entries: Vec<SectionEntry> = serde_json::from_value(outline.clone()).unwrap();
            let resolved = section::resolve_unchecked(&entries, "extrude profile").unwrap();
            section_face_verdict(&resolved).map_err(|e| format!("{e:#}"))
        } else {
            let doc: Doc = serde_json::from_value(serde_json::json!({
                "nodes": [{ "op": "extrude", "profile": outline, "height": 2.0 }],
                "root": 0,
            }))
            .unwrap();
            build_part(&doc).map(|_| ()).map_err(|e| format!("{e:#}"))
        };
        let agrees = match (&got, expected.get("refuses").and_then(Value::as_str)) {
            (Ok(()), None) => expected["ok"] == true,
            (Err(message), Some(want)) => message.split(". ").next() == Some(want),
            _ => false,
        };
        if !agrees {
            wrong.push(format!("{} ({}):\n  expected {expected}\n  got      {got:?}", case["from"], case["why"]));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} kernel verdicts in eval/sections.json changed. If that was meant, rerun tools/section-fuzz.sh --keep DIR and bun tools/section-promote.ts DIR/verdicts.jsonl > eval/sections.json, and read the diff:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

/// OpenCASCADE aborts on a primitive with no size. The DSL refuses the
/// call; this is for a graph it did not write.
#[test]
fn a_primitive_with_no_size_is_refused_rather_than_built() {
    for (node, says) in [
        (r#"{"op": "cuboid", "size": {"x": 10, "y": 10, "z": 0}}"#, "a size of zero makes no solid"),
        (r#"{"op": "cylinder", "r": -2, "h": 10}"#, "both must be above zero"),
        (r#"{"op": "cylinder", "r": 5, "h": 0}"#, "both must be above zero"),
        (r#"{"op": "sphere", "r": 0}"#, "a radius must be above zero"),
    ] {
        let err = refusal_of(&format!(r#"{{"root": 0, "nodes": [{node}]}}"#));
        assert!(err.contains(says), "{err}");
    }
}

#[test]
fn a_selector_that_matches_nothing_is_quoted_as_the_script_wrote_it() {
    let err = refusal_of(
        r#"{"root": 1, "nodes": [{"op": "cuboid", "size": {"x": 20, "y": 20, "z": 10}},
            {"op": "fillet", "child": 0, "radius": 1, "selector": {"curve": "circle", "role": "hole"},
             "recipe": {"continuity": "tangent", "corner": "rollingBall"}}]}"#,
    );
    assert!(err.contains(r#"selector {"curve":"circle","role":"hole"} matched no edges"#), "{err}");
}

// Each of these built before, passed BRepCheck_Analyzer and closed its
// mesh; docs/VALIDITY_CHECKS.md has the measurements.

#[test]
fn a_sweep_whose_path_crosses_itself_is_refused_where_it_does() {
    let err = refusal_of(
        r#"{"root": 0, "nodes": [{"op": "sweep", "profile": [[-3, -3], [3, -3], [3, 3], [-3, 3]],
            "path": [{"x": 0, "y": 0, "z": 0}, {"x": 40, "y": 0, "z": 0}, {"x": 40, "y": 30, "z": 0},
                     {"x": 20, "y": 30, "z": 0}, {"x": 20, "y": -20, "z": 0}], "bend": 5}]}"#,
    );
    assert!(err.contains("runs into itself near ("), "{err}");
    assert!(err.contains("The path passes (20.") && err.contains("further along"), "{err}");
}

/// A ruled loft's facet sag, asked side by side, is what one lookup asked
/// point after point reads, to the bit: nothing a query finds is left for
/// the next.
#[test]
fn a_facet_sag_reads_the_same_on_every_thread() {
    let section = |z: f64, turn: f64| {
        let points: Vec<DVec3> = (0..6)
            .map(|k| {
                let a = turn + k as f64 * std::f64::consts::TAU / 6.0;
                let r = if k % 2 == 0 { 20.0 } else { 14.0 };
                DVec3::new(r * a.cos(), r * a.sin(), z)
            })
            .collect();
        let mid = |a: DVec3, b: DVec3| {
            let half = (a + b) / 2.0;
            half + DVec3::new(half.x, half.y, 0.0).normalize() * 3.0
        };
        let edges: Vec<Edge> = (0..6).map(|k| Edge::arc(points[k], mid(points[k], points[(k + 1) % 6]), points[(k + 1) % 6])).collect();
        Wire::from_edges(&edges)
    };
    let wires = [section(0.0, 0.0), section(15.0, 0.3), section(30.0, 0.7)];
    let profiles: Vec<LoftProfile> = wires.iter().map(LoftProfile::Wire).collect();
    let ruled = Shape::loft_through(&profiles, true).unwrap();
    let smooth = Shape::loft_through(&profiles, false).unwrap();
    for (from, to) in [(&ruled, &smooth), (&smooth, &ruled)] {
        let points = from.face_grid(FACET_GRID);
        let mut one = to.nearest_boundary();
        let in_turn: Vec<Option<u64>> = points.iter().map(|&p| one.nearest_within(p, f64::INFINITY).map(|hit| hit.distance.to_bits())).collect();
        let side_by_side: Vec<Option<u64>> = boundary_distances(&points, to).into_iter().map(|d| d.map(f64::to_bits)).collect();
        assert!(points.len() > 4 * FACET_RUN, "{} points make no runs to compare", points.len());
        assert_eq!(in_turn, side_by_side);
    }
}

#[test]
fn a_curved_loft_whose_walls_cross_is_refused() {
    let err = refusal_of(
        r#"{"root": 0, "nodes": [{"op": "loft", "sections": [
            {"z": 0, "outline": [[-10, -10], [10, -10], {"through": [14, 0]}, [10, 10], [-10, 10]]},
            {"z": 20, "outline": [[10, 10], [-10, 10], {"through": [-14, 0]}, [-10, -10], [10, -10]]}]}]}"#,
    );
    assert!(err.contains("lofts through 2 sections") && err.contains("runs into itself"), "{err}");
}

/// A bed relief in one call: 1.2 mm across the underside, 0.4 mm up the
/// walls, round a plate whose corners are rounded, so the bevel runs one
/// chain of lines and arcs. Removed is b·((50 + 5π)·a − π·a²/3) off a
/// plate of (1200 − (4 − π)·25)·10 mm³; the same legs the other way
/// round would leave 11,754.06, 0.40 mm³ less.
#[test]
fn an_unequal_chamfer_puts_its_distance_on_the_named_face() {
    let relief = |legs: &str| {
        build(&serde_json::from_str(&format!(
            r#"{{"units":"mm","root":2,"nodes":[
                {{"op":"cuboid","size":{{"x":40,"y":30,"z":10}}}},
                {{"op":"fillet","child":0,"radius":5,"selector":"|Z"}},
                {{"op":"chamfer","child":1,"distance":1.2,"selector":"<Z","unequal":{legs}}}]}}"#
        ))
        .unwrap())
    };
    let (a, b) = (1.2, 0.4);
    let plate = (1200.0 - (4.0 - std::f64::consts::PI) * 25.0) * 10.0;
    let removed = |a: f64, b: f64| b * ((50.0 + 5.0 * std::f64::consts::PI) * a - std::f64::consts::PI * a * a / 3.0);
    let built = relief(r#"{"face":"-z","other":0.4}"#).unwrap().signed_volume();
    assert!((built - (plate - removed(a, b))).abs() < 1e-6, "{built}");
    // 1.2 mm at atan(0.4 / 1.2) to the underside is the same bevel.
    let angled = relief(&format!(r#"{{"face":"-z","angle":{}}}"#, (b / a).atan().to_degrees())).unwrap().signed_volume();
    assert!((angled - built).abs() < 1e-6, "{angled} against {built}");
    // The walls face sideways: with the distance on them the legs trade places.
    let err = relief(r#"{"face":"+z","other":0.4}"#).err().expect("no selected edge has a face facing up").to_string();
    assert!(err.contains("has no face facing \"+z\"") && err.contains("adjacentTo: { faceNormal: \"+z\" }"), "{err}");
}

/// The legs a gate reads are the ones built: a bevel measured with its
/// legs traded, or at another angle, is named with both numbers, and one
/// within a micron passes.
#[test]
fn an_unequal_chamfer_built_with_other_legs_is_named() {
    let legs = |other: Option<f64>, angle: Option<f64>| {
        UnequalLegs::of(&ChamferLegs { face: ChamferFace::Normal(AxisDirection::NegZ), other, angle }, 1.2)
    };
    let built = |on: f64, across: f64, angle_deg: f64| {
        vec![MeasuredLegs { at: DVec3::new(20.0, 0.0, -5.0), on: Some(on), across: Some(across), angle_deg: Some(angle_deg) }]
    };
    let two = legs(Some(0.4), None);
    assert_eq!(two.fault(1.2, &built(1.2, 0.4000004, 18.43)), None);
    let traded = two.fault(1.2, &built(0.4, 1.2, 71.57)).expect("traded legs are a fault");
    assert!(traded.contains("measures 0.4000 mm on that face and 1.2000 mm across the edge, where 1.2 and 0.4 were asked"), "{traded}");
    // A probe at half the size is held to half of both legs.
    assert_eq!(two.fault(0.6, &built(0.6, 0.2, 18.43)), None);
    let angled = legs(None, Some(30.0));
    assert_eq!(angled.fault(1.2, &built(1.2, 0.6928, 30.0)), None);
    let steep = angled.fault(1.2, &built(1.2, 2.0785, 60.0)).expect("another angle is a fault");
    assert!(steep.contains("at 60.000° to it, where 1.2 mm at 30° were asked"), "{steep}");
    let unmeasured = vec![MeasuredLegs { at: DVec3::ZERO, on: None, across: None, angle_deg: None }];
    assert!(two.fault(1.2, &unmeasured).expect("no rail is a fault").contains("cannot be measured"));
}

/// Written cut-then-chamfer, built chamfer-then-cut: the chamfer's reach
/// meets the pocket, so the box is chamfered first and the pocket cut
/// through it. The kernel's own chamfer of the cut tray is the self-
/// crossing solid the test below refuses.
#[test]
fn a_chamfer_through_the_wall_behind_it_is_built_before_the_pocket() {
    let doc: Doc = serde_json::from_str(
        r#"{"root": 4, "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 40, "z": 20}},
            {"op": "cuboid", "size": {"x": 32.45, "y": 34.35, "z": 20}},
            {"op": "translate", "child": 1, "by": {"x": 0, "y": 0, "z": 1.63}},
            {"op": "difference", "base": 0, "tools": [2], "blend": 0},
            {"op": "chamfer", "child": 3, "distance": 5.41, "selector": "<Z"}]}"#,
    )
    .unwrap();
    let part = build_part(&doc).unwrap();
    let report = part.treatment_edges.get(&4).expect("the chamfer reports");
    assert_eq!(report.before_cuts, vec![3]);
    assert_eq!(report.edges, 4);
    part.shape.check_validity(true).unwrap();
    assert!(part.shape.signed_volume() > 0.0);
}

/// The kernel on its own: a tray chamfered deeper than its walls comes
/// back closed with its chamfer faces through the pocket, and the self-
/// intersection check refuses it with a size measured to build.
#[test]
fn a_chamfer_through_the_wall_behind_it_is_refused_with_a_size_that_builds() {
    let block = AdHocShape::make_box_point_point(DVec3::new(-20.0, -20.0, 0.0), DVec3::new(20.0, 20.0, 20.0)).0;
    let pocket = AdHocShape::make_box_point_point(
        DVec3::new(-16.225, -17.175, 1.63),
        DVec3::new(16.225, 17.175, 21.63),
    )
    .0;
    let tray = unified(block.subtract(&pocket).shape);
    let target = EdgeTarget::Edges { selector: EdgeSelector::Directional("<Z".to_owned()), expect: None };
    let doc = empty_doc();
    let selected = select_edge_target(&doc, &tray, &target, &EdgeLineage::default(), 4, "tray").unwrap();
    assert_eq!(selected.report.edges, 4);
    let err = apply_treatment(&doc, None, 4, "tray", TreatmentKind::Chamfer(5.41, None), BuiltShape::untracked(tray), &selected)
        .err()
        .map(|e| format!("{e:#}"))
        .expect("the kernel's own chamfer is refused");
    assert!(err.contains("chamfers 4 edge(s) by 5.41 mm") && err.contains("runs into itself"), "{err}");
    assert!(err.contains("Largest distance measured to build on these edges"), "{err}");
}

#[test]
fn a_blend_corner_that_folds_over_is_refused_by_its_own_face() {
    let err = refusal_of(
        r#"{"root": 5, "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}},
            {"op": "cuboid", "size": {"x": 3.26, "y": 40, "z": 11.21}},
            {"op": "translate", "child": 1, "by": {"x": 3.82, "y": 0, "z": 10}},
            {"op": "cylinder", "r": 3.67, "h": 30},
            {"op": "translate", "child": 3, "by": {"x": 1.11, "y": -0.36, "z": 0}},
            {"op": "difference", "base": 0, "tools": [2, 4], "blend": 0.4}]}"#,
    );
    assert!(err.contains("a face crosses itself"), "{err}");
}

/// Sixteen beads on a sphere, every rim rounded: each round is one
/// B-spline face closed by a seam, and the kernel's check of a face
/// against itself read that seam as a crossing at some radii — 0.1 and
/// 0.15 on arm64, 0.2 on x86_64 Windows (docs/DEV_GOTCHAS.md, "A closed fillet
/// ring was reported as crossing itself at its seam"). The volumes are the
/// bare union's 2152.326 mm³ plus what sixteen concave rounds fill.
#[test]
fn a_fillet_ring_closed_by_a_seam_does_not_cross_itself() {
    for (radius, volume) in [(0.1, 2152.350), (0.15, 2152.375), (0.2, 2152.408)] {
        let mut nodes = vec![serde_json::json!({"op": "sphere", "r": 8}), serde_json::json!({"op": "sphere", "r": 1})];
        for i in 0..16 {
            let angle = f64::from(i) * std::f64::consts::TAU / 16.0;
            nodes.push(serde_json::json!({"op": "translate", "child": 1,
                "by": {"x": 7.4 * angle.cos(), "y": 7.4 * angle.sin(), "z": 0}}));
        }
        nodes.push(serde_json::json!({"op": "union", "children": (2..18).collect::<Vec<_>>(), "blend": 0}));
        nodes.push(serde_json::json!({"op": "union", "children": [0, 18], "blend": 0}));
        nodes.push(serde_json::json!({"op": "fillet", "child": 19, "radius": radius,
            "selector": {"dihedral": "concave"}, "expect": {"count": 16}}));
        let doc: Doc = serde_json::from_value(serde_json::json!({"units": "mm", "root": 20, "nodes": nodes})).unwrap();
        let part = build_part(&doc).unwrap_or_else(|e| panic!("fillet {radius}: {e:#}"));
        assert!(part.shape.self_interference(0.0, 1).is_none(), "fillet {radius}: the whole-shape check");
        let measured = part.shape.signed_volume();
        assert!((measured - volume).abs() < 2e-3, "fillet {radius}: {measured} mm³");
    }
}

#[test]
fn a_treatment_attempt_leaves_the_shape_it_was_given_as_it_was() {
    // Two cylinders crossing: blends of their seam that build and fail
    // BRepCheck used to leave a vertex of the input at 42 mm tolerance
    // for every later attempt to inherit.
    let run = Shape::from(AdHocShape::make_cylinder(DVec3::new(-50.0, 0.0, 0.0), 21.0, 100.0).0)
        .rotated(DVec3::new(-50.0, 0.0, 0.0), DVec3::Y, std::f64::consts::FRAC_PI_2);
    let branch = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -10.0), 21.0, 60.0).0;
    let joined = BooleanShape::fuse_all(&run, [&branch]);
    let seam: Vec<Edge> = joined.new_edges().cloned().collect();
    let before = joined.shape.topology_report();
    let bounds = bbox(&joined.shape);
    // The sequence a refused 2 mm blend probes.
    for size in [2.0, 1.0, 1.5, 1.25] {
        let _ = attempt_treatment(&joined.shape, &seam, size, Treat::Fillet(BlendContinuity::Tangent), bounds);
        assert!(joined.shape.topology_report() == before, "the {size} mm attempt changed its input");
    }
}

#[test]
fn a_shell_of_a_treated_solid_is_hollow_by_exactly_its_cavity() {
    let doc: Doc = serde_json::from_str(
        r#"{"root": 2, "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}},
            {"op": "fillet", "child": 0, "radius": 5, "selector": "|Z"},
            {"op": "shell", "child": 1, "thickness": 2}]}"#,
    )
    .unwrap();
    let part = build_part(&doc).unwrap_or_else(|e| panic!("{e:#}"));
    let pi = std::f64::consts::PI;
    let expected = (1200.0 - (4.0 - pi) * 25.0) * 20.0 - (936.0 - (4.0 - pi) * 9.0) * 16.0;
    let measured = part.shape.signed_volume();
    assert!((measured - expected).abs() < 1e-5 * expected, "{measured} against {expected}");
}

#[test]
fn an_inside_out_solid_is_measured_and_turned_shell_by_shell() {
    // A box with a sealed cavity, reversed whole: the outside reads as
    // material, the outer shell encloses a negative volume and the void a
    // positive one. Each shell is turned on its own.
    let block = Shape::from(AdHocShape::make_box_point_point(DVec3::splat(-10.0), DVec3::splat(10.0)).0);
    let cavity = Shape::from(AdHocShape::make_box_point_point(DVec3::splat(-4.0), DVec3::splat(4.0)).0);
    let hollow = block.subtract(&cavity).shape;
    assert!(hollow.orientation_faults().is_empty(), "{:?}", hollow.orientation_faults());
    let inside_out = hollow.reversed();
    let faults = inside_out.orientation_faults();
    assert!(faults.len() == 1 && faults[0].contains("is inside its outer surface") && faults[0].contains("1 of its 1 inner shell"), "{faults:?}");
    let turned = facing_outward(inside_out, &|| "the test block".to_string()).unwrap_or_else(|e| panic!("{e:#}"));
    assert!((turned.signed_volume() - (8000.0 - 512.0)).abs() < 1e-6, "{}", turned.signed_volume());
    assert!(check_finished(&hollow.reversed(), "part").is_err());
}

#[test]
fn an_offset_of_a_filleted_body_comes_back_facing_outward() {
    let doc: Doc = serde_json::from_str(
        r#"{"root": 2, "nodes": [{"op": "cuboid", "size": {"x": 50, "y": 30, "z": 20}},
            {"op": "fillet", "child": 0, "radius": 5, "selector": "|Z"},
            {"op": "offset", "child": 1, "distance": 1}]}"#,
    )
    .unwrap();
    let part = build_part(&doc).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(part.shape.orientation_faults().is_empty());
    assert!(part.shape.signed_volume() > 0.0);
}

#[test]
fn a_hole_wall_is_made_by_the_cylinder_its_move_and_the_cut() {
    let made = made_by(&build_part(&drilled_plate()).unwrap());
    assert_eq!(made.len(), 7);
    for (kind, chains) in made {
        let expected: &[u32] = if kind == "cylinder" { &[1, 2, 3] } else { &[0, 3] };
        assert_eq!(chains, [expected.to_vec()], "a {kind} face");
    }
}

#[test]
fn a_chain_runs_through_a_rotation_and_names_the_fillet_that_made_a_blend() {
    let doc = graph(serde_json::json!({"units":"mm","root":2,"nodes":[
        {"op":"cuboid","size":{"x":20,"y":10,"z":10}},
        {"op":"rotate","child":0,"axis":{"x":0,"y":0,"z":1},"degrees":30},
        {"op":"fillet","child":1,"radius":2,"selector":"|Z"}
    ]}));
    let made = made_by(&build_part(&doc).unwrap());
    let blends = made.iter().filter(|(kind, _)| kind == "cylinder").count();
    assert_eq!((made.len(), blends), (10, 4));
    for (kind, chains) in made {
        let expected: &[u32] = if kind == "cylinder" { &[2] } else { &[0, 1, 2] };
        assert_eq!(chains, [expected.to_vec()], "a {kind} face");
    }
}

/// The part a tag run first lost faces on: an extrusion turned twice and
/// intersected with a box. The intersection used to keep no history.
#[test]
fn a_chain_runs_through_two_rotations_and_an_intersection() {
    let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"extrude","profile":[[-10,-10],[10,-10],[0,10]],"height":40,"draft":0,"tag":"glass"},
        {"op":"rotate","child":0,"axis":{"x":0,"y":1,"z":0},"degrees":90},
        {"op":"rotate","child":1,"axis":{"x":1,"y":0,"z":0},"degrees":90},
        {"op":"cuboid","size":{"x":20,"y":60,"z":60}},
        {"op":"intersection","children":[2,3],"blend":0}
    ]}));
    let part = build_part(&doc).unwrap();
    let made = part.names[0].made_by.clone();
    assert_eq!(made.len(), 5);
    assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 1, 2, 4]]).count(), 3, "the prism's three sides");
    assert_eq!(made.iter().filter(|chains| **chains == [vec![3, 4]]).count(), 2, "the box's two faces across it");
    let (_, glass) = part.names[0].tags.iter().find(|(tag, _)| tag == "glass").unwrap();
    assert_eq!(glass.len(), 3, "and the tag on the extrusion still names those sides");
}

/// Two boxes side by side with flush tops: the unify pass makes one top
/// face of the two, and it has two makers.
#[test]
fn a_face_merged_from_two_solids_names_both_makers() {
    let doc = graph(serde_json::json!({"units":"mm","root":3,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
        {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
        {"op":"translate","child":1,"by":{"x":5,"y":0,"z":0}},
        {"op":"union","children":[0,2],"blend":0}
    ]}));
    let made = build_part(&doc).unwrap().names[0].made_by.clone();
    assert_eq!(made.len(), 6);
    assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 3], vec![1, 2, 3]]).count(), 4, "top, bottom and both sides");
    assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 3]]).count(), 1);
    assert_eq!(made.iter().filter(|chains| **chains == [vec![1, 2, 3]]).count(), 1);
}

/// A shell's cavity comes from an offset that keeps no history, so the
/// shell made it; the outside is still the box's.
#[test]
fn a_shell_keeps_the_outside_and_makes_the_cavity() {
    let doc = graph(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":20,"y":20,"z":20}},
        {"op":"shell","child":0,"thickness":2}
    ]}));
    let made = build_part(&doc).unwrap().names[0].made_by.clone();
    assert_eq!(made.len(), 12);
    assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 1]]).count(), 6);
    assert_eq!(made.iter().filter(|chains| **chains == [vec![1]]).count(), 6);
}

/// The chamfer is built before the pocket it runs through and the pocket
/// cut again, and a chain still reads in the graph's order.
#[test]
fn a_treatment_built_before_its_cuts_still_comes_after_them_in_a_chain() {
    let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":40,"y":40,"z":20}},
        {"op":"cuboid","size":{"x":32.45,"y":34.35,"z":20}},
        {"op":"translate","child":1,"by":{"x":0,"y":0,"z":1.63}},
        {"op":"difference","base":0,"tools":[2],"blend":0},
        {"op":"chamfer","child":3,"distance":5.41,"selector":"<Z"}
    ]}));
    let part = build_part(&doc).unwrap();
    assert_eq!(part.treatment_edges[&4].before_cuts, vec![3]);
    let made = part.names[0].made_by.clone();
    let count = |chain: &[u32]| made.iter().filter(|chains| **chains == [chain.to_vec()]).count();
    assert_eq!(
        (count(&[4]), count(&[0, 3, 4]), count(&[1, 2, 3, 4]), made.len()),
        (8, 6, 5, 19),
        "the chamfer's faces, each cut in two by the pocket, the block's, the pocket's, and no others"
    );
}

#[test]
fn a_chain_ends_at_its_own_bodys_root() {
    let part = build_part(&two_body_doc(false)).unwrap();
    assert!(part.names[0].made_by.iter().all(|chains| *chains == [vec![0]]));
    assert!(part.names[1].made_by.iter().all(|chains| *chains == [vec![1, 2]]));
    assert_eq!((part.names[0].made_by.len(), part.names[1].made_by.len()), (6, 6));
}

/// The cache serves a subtree whatever its nodes are numbered, and the
/// chains it kept are in the numbers of the document that built it.
#[test]
fn a_reused_subtree_reports_its_makers_under_their_new_node_ids() {
    let renumbered = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"sphere","r":1},
        {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
        {"op":"cylinder","r":3,"h":20},
        {"op":"translate","child":2,"by":{"x":5,"y":0,"z":0}},
        {"op":"difference","base":1,"tools":[3],"blend":0}
    ]}));
    let first = drilled_plate();
    let mut cache = BuildCache::default();
    with_reuse(&mut cache, &first, || build_part(&first).unwrap());
    let kept = cache.len();
    let made = with_reuse(&mut cache, &renumbered, || made_by(&build_part(&renumbered).unwrap()));
    assert_eq!(cache.len(), kept, "nothing was built again");
    for (kind, chains) in made {
        let expected: &[u32] = if kind == "cylinder" { &[2, 3, 4] } else { &[1, 4] };
        assert_eq!(chains, [expected.to_vec()], "a {kind} face");
    }
}

/// One peg drilled in two places, then the same part with a peg of its
/// own for each hole: one cache key, and each hole's chain has to come
/// out on its own peg, which only the path through the moves can say.
#[test]
fn a_node_shared_when_cached_is_renumbered_along_each_path_to_it() {
    let shared = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cylinder","r":3,"h":20},
        {"op":"translate","child":0,"by":{"x":-8,"y":0,"z":0}},
        {"op":"translate","child":0,"by":{"x":8,"y":0,"z":0}},
        {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
        {"op":"difference","base":3,"tools":[1,2],"blend":0}
    ]}));
    let apart = graph(serde_json::json!({"units":"mm","root":5,"nodes":[
        {"op":"cylinder","r":3,"h":20},
        {"op":"cylinder","r":3,"h":20},
        {"op":"translate","child":0,"by":{"x":-8,"y":0,"z":0}},
        {"op":"translate","child":1,"by":{"x":8,"y":0,"z":0}},
        {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
        {"op":"difference","base":4,"tools":[2,3],"blend":0}
    ]}));
    let walls = |part: &BuiltPart| -> Vec<(bool, Vec<Vec<u32>>)> {
        crate::perceive::describe_faces(&part.shape)
            .into_iter()
            .zip(&part.names[0].made_by)
            .filter(|(face, _)| face.surface.kind == "cylinder")
            .map(|(face, chains)| (face.centroid[0] < 0.0, chains.clone()))
            .collect()
    };
    let mut cache = BuildCache::default();
    let mut before = with_reuse(&mut cache, &shared, || walls(&build_part(&shared).unwrap()));
    before.sort();
    assert_eq!(before, [(false, vec![vec![0, 2, 4]]), (true, vec![vec![0, 1, 4]])]);
    let kept = cache.len();
    let mut after = with_reuse(&mut cache, &apart, || walls(&build_part(&apart).unwrap()));
    after.sort();
    assert_eq!(cache.len(), kept, "nothing was built again");
    assert_eq!(after, [(false, vec![vec![1, 3, 5]]), (true, vec![vec![0, 2, 5]])]);
}

/// `FaceMakers::moved_onto` pairs a moved shape's faces with the
/// original's by position. Measured here on every transform the backend
/// applies: each face of the copy is the original's face in that place,
/// moved alone.
#[test]
fn a_moved_copy_lists_its_faces_in_the_originals_order() {
    let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":40,"y":30,"z":10}},
        {"op":"cylinder","r":3,"h":20},
        {"op":"translate","child":1,"by":{"x":5,"y":2,"z":0}},
        {"op":"difference","base":0,"tools":[2],"blend":0},
        {"op":"fillet","child":3,"radius":2,"selector":"|Z"}
    ]}));
    let part = build(&doc).unwrap();
    let originals = unique_faces(part.faces().collect());
    let moves: [(&str, &dyn Fn(&Shape) -> Shape); 5] = [
        ("move", &|shape| shape.translated(DVec3::new(3.0, -4.0, 5.0))),
        ("turn", &|shape| shape.rotated(DVec3::ZERO, DVec3::new(1.0, 2.0, 3.0).normalize(), 0.7)),
        ("mirror", &|shape| shape.scaled_uniform(DVec3::ZERO, -1.0).rotated(DVec3::ZERO, DVec3::X, std::f64::consts::PI)),
        ("scale", &|shape| shape.scaled_uniform(DVec3::ZERO, 2.5)),
        ("stretch", &|shape| shape.scaled_axes(DVec3::new(1.0, 2.0, 0.5)).unwrap()),
    ];
    for (name, moved) in moves {
        let copies = unique_faces(moved(&part).faces().collect());
        assert_eq!(copies.len(), originals.len(), "{name}");
        for (i, (original, copy)) in originals.iter().zip(&copies).enumerate() {
            let alone = Face::from_shape(&moved(&Shape::from(original.clone())));
            assert!(
                copy.center_of_mass().distance(alone.center_of_mass()) < 1e-5,
                "{name}: face {i} centroid"
            );
            assert_eq!(
                copy.surface_info().map(|s| s.kind),
                alone.surface_info().map(|s| s.kind),
                "{name}: face {i} surface kind"
            );
        }
    }
}

/// A tool holding one whole piece of a body leaves no seam and no face,
/// with its skin 3.5 mm from the piece: the cut is right, 300 mm³, and
/// was refused as a miss because the distance from a compound is from
/// its skin.
#[test]
fn a_tool_that_holds_a_whole_piece_removes_it() {
    let doc = two_pieces_less_a_compound([40.0, 40.0, 10.0], [-20.0, 0.0, 1.5]);
    let material = build_node(&doc, 4, DVec3::ZERO).unwrap().shape;
    let tool = build_node(&doc, 9, DVec3::ZERO).unwrap().shape;
    use opencascade::primitives::ShapeType::Compound;
    assert_eq!((material.shape_type(), tool.shape_type()), (Compound, Compound));
    let (gap, _, _) = tool.least_distance_to(&material).unwrap();
    assert!((gap - 3.5).abs() < 1e-9, "the skins are {gap} mm apart");
    assert!(!clear_of_material(&tool, &material));

    let part = build(&doc).unwrap();
    assert!((part.signed_volume() - 300.0).abs() < 1e-9, "{}", part.signed_volume());
    let (lo, hi) = bbox(&part);
    assert!(lo.distance(DVec3::new(5.0, -5.0, 0.0)) < 1e-9 && hi.distance(DVec3::new(15.0, 5.0, 3.0)) < 1e-9, "{lo:?}..{hi:?}");
}

/// The same compound tool where it holds nothing: in the gap between the
/// pieces, inside the body's box, and well off the part.
#[test]
fn a_compound_tool_that_holds_no_piece_is_still_a_miss() {
    for (at, apart) in [([0.0, 0.0, 1.5], "3.000 mm apart"), ([0.0, 40.0, 1.5], "33.136 mm apart")] {
        let error = match build(&two_pieces_less_a_compound([4.0, 4.0, 2.0], at)) {
            Ok(_) => panic!("a tool at {at:?} touches neither piece and must be refused"),
            Err(e) => e.to_string(),
        };
        assert!(
            error.contains("removed nothing") && error.contains("meet nowhere") && error.contains(apart),
            "got: {error}"
        );
    }
}

/// A tool inside the pocket another tool of the same cut makes lies in
/// the material, which the distance says only of a body in one piece.
#[test]
fn a_tool_inside_another_tools_pocket_is_no_miss_in_a_body_of_two_pieces() {
    let doc = graph(serde_json::json!({"units":"mm","root":9,"nodes":[
        {"op":"cuboid","size":{"x":20,"y":20,"z":6}},
        {"op":"translate","child":0,"by":{"x":-20,"y":0,"z":3}},
        {"op":"cuboid","size":{"x":20,"y":20,"z":6}},
        {"op":"translate","child":2,"by":{"x":20,"y":0,"z":3}},
        {"op":"union","children":[1,3],"blend":0},
        {"op":"cuboid","size":{"x":10,"y":10,"z":20}},
        {"op":"translate","child":5,"by":{"x":-20,"y":0,"z":3}},
        {"op":"cuboid","size":{"x":2,"y":2,"z":2}},
        {"op":"translate","child":7,"by":{"x":-20,"y":0,"z":3}},
        {"op":"difference","base":4,"tools":[6,8],"blend":0}
    ]}));
    let part = build(&doc).unwrap();
    assert!((part.signed_volume() - 4200.0).abs() < 1e-9, "{}", part.signed_volume());
}

/// `node_that_broke` follows only geometry children, never a reference shape queried solely for a frame.
#[test]
fn node_that_broke_ignores_reference_frame_children() {
    let doc = graph(serde_json::json!({"units":"mm","root":2,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":10},"tag":"part"},
        {"op":"cuboid","size":{"x":30,"y":30,"z":10},"tag":"ref_target"},
        {"op":"place","child":0,"tag":"placed",
         "target":{"kind":"of_face","shape":1,"selector":{"facing":"+z"}},"anchor":{"kind":"origin"}}
    ]}));
    // Predicate true of `placed` (hi.z = 10) and `ref_target` (width 30), false of `part` (width 10, hi.z = 5).
    let blamed = node_that_broke(&doc, 2, |shape| {
        let (lo, hi) = bbox(shape);
        hi.x - lo.x > 20.0 || hi.z > 6.0
    }, || false);
    assert_eq!(blamed, Some((2, "placed".to_string())));
}

/// The search asks for a child where its parent built it, so the build cache answers: read at the origin, this box
/// ends at x = 5 and the move above it would be blamed.
#[test]
fn node_that_broke_reads_a_child_where_the_part_has_it() {
    let doc = graph(serde_json::json!({"units":"mm","root":3,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":10},"tag":"far"},
        {"op":"translate","child":0,"by":{"x":20,"y":0,"z":0}},
        {"op":"cuboid","size":{"x":10,"y":10,"z":10},"tag":"near"},
        {"op":"union","children":[2,1],"blend":0,"tag":"both"}
    ]}));
    let reaches_out = |shape: &Shape| bbox(shape).1.x > 20.0;
    assert_eq!(node_that_broke(&doc, 3, reaches_out, || false), Some((0, "far".to_string())));
}

/// Out of time half way down, the search names nothing: the node it had reached may only carry its child's fault.
#[test]
fn node_that_broke_names_nothing_once_it_is_late() {
    let doc = graph(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":10,"z":10},"tag":"block"},
        {"op":"translate","child":0,"by":{"x":20,"y":0,"z":0},"tag":"moved"}
    ]}));
    let asked = std::cell::Cell::new(0);
    let late = || asked.replace(asked.get() + 1) > 0;
    assert_eq!(node_that_broke(&doc, 1, |_| true, late), None);
    assert_eq!(asked.get(), 2, "the root was read, and its child was not begun");
}

/// The refusal is ready before the search for its node begins. A hosted build stopped at 60 s while it searched lost
/// both; given no time, it is sent as it is.
#[test]
fn a_refusal_short_of_time_is_sent_without_its_node() {
    let request = |within_ms: Option<u64>| -> crate::protocol::Request {
        serde_json::from_value(serde_json::json!({
            "doc": {"units":"mm","root":3,"nodes":[
                {"op":"cylinder","r":10,"h":30,"tag":"tube"},
                {"op":"cylinder","r":9,"h":40,"tag":"bore"},
                {"op":"translate","child":1,"by":{"x":1,"y":0,"z":0}},
                {"op":"difference","base":0,"tools":[2],"blend":0,"tag":"tangent_cut"}
            ]},
            "deflection": 0.01, "step_path": null, "stl_path": null, "within_ms": within_ms
        }))
        .unwrap()
    };
    let refused = |within_ms: Option<u64>| match crate::serve::run(request(within_ms), &mut BuildCache::default()) {
        crate::protocol::Response::Error { message, .. } => message,
        other => panic!("expected a refusal, got {other:?}"),
    };
    let (named, hurried) = (refused(None), refused(Some(0)));
    assert!(named.contains("at node 3 (tangent_cut)"), "{named}");
    assert!(hurried.contains("meets itself along a line") && !hurried.contains("at node"), "{hurried}");
}

/// A touching refusal blames the touching cut, not an earlier sibling that only needed finer meshing to close.
#[test]
fn touching_refusal_blames_the_touching_op_not_a_sound_sibling_open_at_coarse_deflection() {
    let doc: Doc = serde_json::from_value(serde_json::json!({"units":"mm","root":5,"nodes":[
        {"op":"extrude","tag":"letter","height":1.2,"draft":0,"profile":[
            [-1.14,-3],[-0.1329,0.7671],{"bspline":[[-0.0986,0.9],[-0.0471,1.11]],"degree":2},[-0.03,1.2386],
            {"bspline":[[-0.0086,1.1143],[0.0471,0.8914]],"degree":2},[0.0814,0.7629],[1.1014,-3],[1.9714,-3],
            [3.27,3],[2.2543,3],[1.53,-0.5657],{"bspline":[[1.5,-0.6986],[1.4571,-0.9429]],"degree":2},
            [1.9357,-1.0586],{"bspline":[[1.4229,-0.9386],[1.3714,-0.69]],"degree":2},[1.3329,-0.5486],
            [0.3986,3],[-0.4329,3],[-1.3543,-0.5571],{"bspline":[[-1.3929,-0.7029],[-1.4529,-0.96]],"degree":2},
            [-1.4743,-1.0886],{"bspline":[[-1.4914,-0.9557],[-1.53,-0.7114]],"degree":2},[-1.5643,-0.5571],
            [-2.2414,3],[-3.27,3],[-2.0186,-3]
        ]},
        {"op":"cylinder","r":10,"h":30,"tag":"tube"},
        {"op":"cylinder","r":9,"h":40,"tag":"bore"},
        {"op":"translate","child":2,"by":{"x":1,"y":0,"z":0}},
        {"op":"difference","base":1,"tools":[3],"blend":0,"tag":"tangent_cut"},
        {"op":"union","children":[0,4],"blend":0,"tag":"joined"}
    ]})).unwrap();
    let request: crate::protocol::Request = serde_json::from_value(serde_json::json!({
        "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null
    })).unwrap();
    match crate::serve::run(request, &mut BuildCache::default()) {
        crate::protocol::Response::Error { message, .. } => {
            assert!(message.contains("meets itself along a line at node 4 (tangent_cut)"), "{message}");
        }
        other => panic!("expected touching refusal blaming node 4, got {other:?}"),
    }
}
