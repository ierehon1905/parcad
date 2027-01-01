use super::*;
use opencascade::inspect::{CurveType, SurfaceType};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

#[test]
fn curve_info_reads_exact_line_circle_arc_ellipse_and_bspline() {
    // 1. Exact line segment.
    let line = Edge::segment(DVec3::new(1.0, 2.0, 3.0), DVec3::new(1.0, 2.0, 13.0));
    let info = line.curve_info().expect("line curve_info");
    assert_eq!(info.kind, CurveType::Line);
    assert!(info.is_straight && !info.closed);
    assert!((info.length - 10.0).abs() < 1e-12);
    assert!(info.midpoint.distance(DVec3::new(1.0, 2.0, 8.0)) < 1e-12);
    assert!(info.line_direction.unwrap().distance(DVec3::Z) < 1e-12);
    assert!(info.circle.is_none());

    // 2. Exact closed circle.
    let circle = Edge::circle(DVec3::new(3.0, -4.0, 5.0), DVec3::Z, 6.0);
    let info = circle.curve_info().expect("circle curve_info");
    assert_eq!(info.kind, CurveType::Circle);
    assert!(!info.is_straight && info.closed);
    let c = info.circle.expect("circle data");
    assert!(c.closed);
    assert!(c.center.distance(DVec3::new(3.0, -4.0, 5.0)) < 1e-12);
    assert!(c.axis.dot(DVec3::Z).abs() > 1.0 - 1e-12);
    assert!((c.radius - 6.0).abs() < 1e-12);
    assert!((info.length - TAU * 6.0).abs() < 1e-12);
    assert!(info.centroid.distance(c.center) < 1e-12);
    assert!((info.midpoint.distance(c.center) - 6.0).abs() < 1e-12);

    // 3. Exact circular arc (semicircle from (5,0,0) through (0,5,0) to (-5,0,0)).
    let arc = Edge::arc(DVec3::new(5.0, 0.0, 0.0), DVec3::new(0.0, 5.0, 0.0), DVec3::new(-5.0, 0.0, 0.0));
    let info = arc.curve_info().expect("arc curve_info");
    assert_eq!(info.kind, CurveType::Circle);
    assert!(!info.closed);
    let c = info.circle.expect("arc circle data");
    assert!(!c.closed);
    assert!(c.center.distance(DVec3::ZERO) < 1e-12);
    assert!((c.radius - 5.0).abs() < 1e-12);
    assert!((info.length - PI * 5.0).abs() < 1e-10);
    assert!(info.midpoint.distance(DVec3::new(0.0, 5.0, 0.0)) < 1e-10);
    assert!(info.centroid.distance(info.midpoint) < 1e-12);

    // 4. Exact ellipse (cylinder cut obliquely by a 45° plane).
    let cyl = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -20.0), 5.0, 40.0).0;
    let cutter = AdHocShape::make_box_point_point(DVec3::new(-20.0, -20.0, 0.0), DVec3::new(20.0, 20.0, 20.0))
        .0
        .rotated(DVec3::ZERO, DVec3::Y, FRAC_PI_2 / 2.0);
    let sliced = cyl.subtract(&cutter).shape;
    let ellipses: Vec<_> = unique_edges(sliced.edges().collect())
        .into_iter()
        .filter_map(|e| e.curve_info())
        .filter(|i| i.kind == CurveType::Ellipse)
        .collect();
    assert_eq!(ellipses.len(), 1, "oblique cut produces one exact ellipse edge");
    assert!(ellipses[0].closed);
    // Semi-axes a = 5 * sqrt(2), b = 5; perimeter ≈ 38.2019779 mm.
    assert!((ellipses[0].length - 38.2019779).abs() < 1e-4, "got {}", ellipses[0].length);

    // 5. Non-uniformly parameterized B-spline: arc-length midpoint != parameter midpoint.
    let poles = [
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.2, 0.0, 0.0),
        DVec3::new(0.5, 0.0, 0.0),
        DVec3::new(10.0, 4.0, 0.0),
    ];
    let spline = Edge::bspline(&poles, &[0.0, 1.0], &[4, 4], 3).expect("bspline edge");
    let info = spline.curve_info().expect("bspline curve_info");
    assert_eq!(info.kind, CurveType::BSpline);
    assert!(!info.is_straight && !info.closed);
    let param_mid = spline.middle().0;
    // Parameter u=0.5 sits far left of arc-length 0.5 because early poles are clustered.
    assert!(
        info.midpoint.x - param_mid.x > 2.0,
        "arc-length midpoint {:?} must differ from parameter midpoint {:?}",
        info.midpoint,
        param_mid
    );
    // Verify midpoint splits arc length in half against dense polyline integration.
    let samples: Vec<DVec3> = spline.approximation_within(1e-4).collect();
    let poly_len: f64 = samples.windows(2).map(|w| w[0].distance(w[1])).sum();
    assert!((info.length - poly_len).abs() < 1e-3, "length {} vs poly {}", info.length, poly_len);
    let mut half_acc = 0.0;
    let mut best_dist = f64::INFINITY;
    let mut half_at = 0.0;
    for w in samples.windows(2) {
        let seg = w[0].distance(w[1]);
        let d = w[0].distance(info.midpoint);
        if d < best_dist {
            best_dist = d;
            half_at = half_acc;
        }
        half_acc += seg;
    }
    assert!(
        (half_at - 0.5 * info.length).abs() < 0.05,
        "midpoint at arc-length {half_at} vs half {}",
        0.5 * info.length
    );

    // 6. Non-uniformly scaled cuboid turns lines into B-splines; exact pole collinearity
    // still marks them straight so parallel/line selectors keep working.
    let stretched = AdHocShape::make_box_point_point(DVec3::splat(-5.0), DVec3::splat(5.0))
        .0
        .scaled_axes(DVec3::new(1.0, 2.0, 0.5))
        .expect("stretched box");
    let edges = selectable_edges(&stretched).unwrap();
    assert_eq!(edges.len(), 12);
    assert!(edges.iter().all(|e| e.curve == EdgeCurveKind::Line && e.direction.is_some()));
    let z_edges = select_edges(
        &empty_doc(),
        &stretched,
        &EdgeSelector::Directional("|Z".to_owned()),
        &EdgeLineage::default(),
        0,
        "stretched",
    )
    .unwrap();
    assert_eq!(z_edges.len(), 4);
    assert!(z_edges.iter().all(|e| (e.length - 5.0).abs() < 1e-6));
}

#[test]
fn surface_info_reads_exact_analytic_mirrored_and_bspline_surfaces() {
    // 1. Cuboid & mirrored cuboid: outward normals stay outward even after reflection.
    let doc = graph(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":10,"y":20,"z":30}},
        {"op":"mirror","child":0,"normal":{"x":1,"y":0,"z":0}}
    ]}));
    for shape in [build_node(&doc, 0, DVec3::ZERO).unwrap().shape, build(&doc).unwrap()] {
        let faces = unique_faces(shape.faces().collect());
        assert_eq!(faces.len(), 6);
        for face in &faces {
            let info = face.surface_info().expect("plane surface_info");
            assert_eq!(info.kind, SurfaceType::Plane);
            let normal = info.normal.expect("plane normal");
            let outward = face.center_of_mass().normalize();
            assert!(
                normal.dot(outward) > 1.0 - 1e-9,
                "expected outward normal {outward:?}, got {normal:?} (reversed={})",
                info.reversed
            );
        }
    }

    // 2. Cylinder, Sphere, Torus, Cone, BSpline.
    let cyl = AdHocShape::make_cylinder(DVec3::ZERO, 4.0, 12.0).0;
    let cyl_faces: Vec<_> = unique_faces(cyl.faces().collect())
        .into_iter()
        .filter_map(|f| f.surface_info())
        .collect();
    let cyl_wall = cyl_faces.iter().find(|s| s.kind == SurfaceType::Cylinder).expect("cylinder face");
    assert!((cyl_wall.radius.unwrap() - 4.0).abs() < 1e-12);
    assert!(cyl_wall.axis.unwrap().dot(DVec3::Z).abs() > 1.0 - 1e-12);

    let sph = AdHocShape::make_sphere(DVec3::new(1.0, 2.0, 3.0), 7.5).0;
    let sph_info = sph.faces().next().unwrap().surface_info().expect("sphere surface_info");
    assert_eq!(sph_info.kind, SurfaceType::Sphere);
    assert!((sph_info.radius.unwrap() - 7.5).abs() < 1e-12);
    assert!(sph_info.origin.unwrap().distance(DVec3::new(1.0, 2.0, 3.0)) < 1e-12);

    let torus_doc = graph(serde_json::json!({"units":"mm","root":0,"nodes":[
        {"op":"torus","major":15.0,"minor":3.0,"sweep":360.0}
    ]}));
    let torus = build(&torus_doc).unwrap();
    let tor_info = torus.faces().next().unwrap().surface_info().expect("torus surface_info");
    assert_eq!(tor_info.kind, SurfaceType::Torus);
    assert!((tor_info.radius.unwrap() - 15.0).abs() < 1e-12);
    assert!((tor_info.minor_radius.unwrap() - 3.0).abs() < 1e-12);
    assert!(tor_info.axis.unwrap().dot(DVec3::Z).abs() > 1.0 - 1e-12);

    let cone_doc = graph(serde_json::json!({"units":"mm","root":0,"nodes":[
        {"op":"revolve","profile":[[0.0,0.0],[10.0,0.0],[5.0,10.0],[0.0,10.0]]}
    ]}));
    let cone = build(&cone_doc).unwrap();
    let cone_faces: Vec<_> = unique_faces(cone.faces().collect())
        .into_iter()
        .filter_map(|f| f.surface_info())
        .collect();
    let cone_wall = cone_faces.iter().find(|s| s.kind == SurfaceType::Cone).expect("cone face");
    assert!(cone_wall.axis.unwrap().dot(DVec3::Z).abs() > 1.0 - 1e-12);
    assert!((cone_wall.semi_angle.unwrap().abs() - (5.0f64 / 10.0).atan()).abs() < 1e-9);

    let spline_doc = graph(serde_json::json!({"units":"mm","root":0,"nodes":[
        {"op":"extrude","profile":[[0,0],[10,0],{"bezier":[[12,5],[8,10],[0,10]]}],"height":5,"draft":0}
    ]}));
    let spl = build(&spline_doc).unwrap();
    let has_bspline = unique_faces(spl.faces().collect())
        .into_iter()
        .filter_map(|f| f.surface_info())
        .any(|s| s.kind == SurfaceType::BSpline);
    assert!(has_bspline, "extruded Bezier wall exposes SurfaceType::BSpline");
}

/// The face inspector writes `facing` from the described normal and the kernel
/// resolves it by `surface_info`'s, so a part turned over must not split them.
#[test]
fn a_described_plane_faces_the_way_its_selector_does() {
    for normal in [[1, 0, 0], [0, 0, 1], [1, 1, 0]] {
        let doc = graph(serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":20,"z":30}},
            {"op":"mirror","child":0,"normal":{"x":normal[0],"y":normal[1],"z":normal[2]}}
        ]}));
        let shape = build(&doc).unwrap();
        let described = crate::perceive::describe_faces(&shape);
        assert_eq!(described.len(), 6);
        for face in described {
            let direction = DVec3::from_array(face.surface.direction.expect("a plane has a normal"));
            let outward = DVec3::from_array(face.centroid).normalize();
            assert!(direction.dot(outward) > 1.0 - 1e-9, "mirrored across {normal:?}: {direction:?} at {outward:?}");
        }
    }
}

#[test]
fn edge_face_map_uses_exact_identity_and_midpoint_normals() {
    let body = AdHocShape::make_box_point_point(DVec3::new(-20.0, -20.0, -4.0), DVec3::new(20.0, 20.0, 4.0)).0;
    let cutter = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
    let drilled = body.subtract(&cutter).shape;
    let map = drilled.edge_face_map();

    assert_eq!(map.face_count(), 7);
    let mut circle_edges = 0;
    let mut seam_edges = 0;
    for i in 0..map.edge_count() {
        let edge = map.edge(i);
        assert_eq!(map.edge_index(&edge), Some(i), "IsSame round-trip");
        let faces = map.face_indices(&edge);
        if faces.len() == 1 {
            // Cylinder seam edge is deduplicated to 1 face and is NOT free.
            assert!(!map.is_free(&edge), "seam edge must not read as free");
            seam_edges += 1;
            continue;
        }
        assert_eq!(faces.len(), 2);
        let info = edge.curve_info().expect("edge curve_info");
        let adj = map.adjacent_faces(&edge);
        assert_eq!(adj.len(), 2);
        // Normals sampled at exact arc-length midpoint, not start_point().
        for side in &adj {
            assert!(
                side.at.distance(info.midpoint) < 1e-9,
                "adjacent face sampled at {:?}, expected arc-length midpoint {:?}",
                side.at,
                info.midpoint
            );
            assert!((side.normal.length() - 1.0).abs() < 1e-12);
            assert!((side.along.length() - 1.0).abs() < 1e-12);
        }
        if info.kind == CurveType::Circle {
            circle_edges += 1;
            // On a closed circle, midpoint (theta=pi) is opposite start_point (theta=0).
            assert!(adj[0].at.distance(info.start) > 5.0);
        }
    }
    assert_eq!(circle_edges, 2, "top and bottom hole rims");
    assert_eq!(seam_edges, 1, "cylinder seam deduplicated to one face");

    // Open surface: boundary edges are free, shared crease edges are not.
    let open_doc = graph(serde_json::json!({"units":"mm","root":0,"nodes":[
        {"op":"surface_extrude","curve":[[0,0],[10,0],[10,10]],"closed":false,"height":8}
    ]}));
    let open = build(&open_doc).unwrap();
    let open_map = open.edge_face_map();
    let free_count = (0..open_map.edge_count()).filter(|&i| open_map.is_free(&open_map.edge(i))).count();
    let shared_count = (0..open_map.edge_count()).filter(|&i| open_map.face_indices_at(i).len() == 2).count();
    assert_eq!((free_count, shared_count), (6, 1));
}

#[test]
fn shell_preserves_outer_face_tags_and_isolates_cavity_to_shell_tag() {
    // 1. NamedFaces & perceive::face_tags on a shelled tagged cuboid.
    let doc = graph(serde_json::json!({"units":"mm","root":1,"nodes":[
        {"op":"cuboid","size":{"x":20,"y":20,"z":20},"tag":"outer"},
        {"op":"shell","child":0,"thickness":2,"tag":"hollow"}
    ]}));
    let part = build_part(&doc).unwrap();
    let body = crate::perceive::Body::new(None, &part.shape, &part.names[0]);
    assert_eq!(body.face_tags.len(), 12);
    let outer_faces = body.face_tags.iter().filter(|t| t.iter().any(|s| s == "outer")).count();
    let cavity_only = body
        .face_tags
        .iter()
        .filter(|t| t.iter().any(|s| s == "hollow") && !t.iter().any(|s| s == "outer"))
        .count();
    assert_eq!(outer_faces, 6, "all 6 outer faces keep the pre-shell tag: {:?}", body.face_tags);
    assert_eq!(cavity_only, 6, "all 6 cavity faces carry only the shell's own tag: {:?}", body.face_tags);

    let (extents, unlocated) = crate::perceive::tag_extents(&part, &[body]);
    assert!(unlocated.is_empty());
    let outer_ext = extents.iter().find(|e| e.tag == "outer").expect("outer extent");
    assert_eq!(outer_ext.faces, 6);
    assert!((outer_ext.min[2] - (-10.0)).abs() < 1e-6 && (outer_ext.max[2] - 10.0).abs() < 1e-6);

    // 2. Selecting `on: "outer"` after Op::Shell selects ONLY outer edges (not cavity edges).
    let chamfered = graph(serde_json::json!({"units":"mm","root":2,"nodes":[
        {"op":"cuboid","size":{"x":20,"y":20,"z":20},"tag":"outer"},
        {"op":"shell","child":0,"thickness":2,"tag":"hollow"},
        {"op":"chamfer","child":1,"distance":1.0,
         "selector":{"on":"outer","at":{"z":"max"}},"expect":{"count":4}}
    ]}));
    let built = build_part(&chamfered).unwrap();
    assert_eq!(built.treatment_edges[&2].edges, 4);
    // 20^3 - 16^3 = 3904; 4 outer top edges chamfered by 1 mm removes 4 * 0.5 * 20 - 4 * (1/3) = 38.667
    // Wait: four chamfered edges meeting at four corners of a 20x20 square remove 4*(0.5*20) - 4*(2/3)?
    // Check exact volume drop is positive and strictly bounded.
    let hollow_vol = 20.0_f64.powi(3) - 16.0_f64.powi(3);
    assert!(built.shape.signed_volume() < hollow_vol - 30.0 && built.shape.signed_volume() > hollow_vol - 45.0);

    // 3. `between` across two outer features survives Op::Shell.
    let stepped = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":30,"y":30,"z":12},"tag":"base"},
        {"op":"cuboid","size":{"x":14,"y":14,"z":12},"tag":"boss"},
        {"op":"translate","child":1,"by":{"x":0,"y":0,"z":10}},
        {"op":"union","children":[0,2],"blend":0},
        {"op":"shell","child":3,"thickness":2,"tag":"shell"}
    ]}));
    let shelled = build_node(&stepped, 4, DVec3::ZERO).unwrap();
    let seam_edges = select_edges(
        &stepped,
        &shelled.shape,
        &EdgeSelector::Query(EdgeQuery {
            between: Some(["base".to_owned(), "boss".to_owned()]),
            ..Default::default()
        }),
        &shelled.lineage,
        4,
        "shell",
    )
    .unwrap();
    assert_eq!(seam_edges.len(), 4, "outer seam between base and boss survives shell");
}

#[test]
fn fillet_blend_inherits_adjacent_tags_while_keeping_fillet_as_maker() {
    let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":30,"y":16,"z":10},"tag":"hub"},
        {"op":"cuboid","size":{"x":10,"y":10,"z":14},"tag":"arm"},
        {"op":"translate","child":1,"by":{"x":0,"y":0,"z":10}},
        {"op":"union","children":[0,2],"blend":0},
        {"op":"fillet","child":3,"radius":2,"selector":{"between":["hub","arm"]},"tag":"blend"}
    ]}));
    let part = build_part(&doc).unwrap();
    let body = crate::perceive::Body::new(None, &part.shape, &part.names[0]);
    let summaries = crate::perceive::describe_faces(&part.shape);
    let mut blend_faces = 0;
    for ((summary, chains), tags) in summaries.iter().zip(&part.names[0].made_by).zip(&body.face_tags) {
        if chains == &[vec![4]] {
            blend_faces += 1;
            assert!(
                tags.iter().any(|t| t == "hub") && tags.iter().any(|t| t == "arm") && tags.iter().any(|t| t == "blend"),
                "blend face ({}) must carry hub, arm, and blend tags; got {tags:?}",
                summary.surface.kind
            );
        }
    }
    assert!(blend_faces >= 4, "expected at least 4 blend faces, got {blend_faces}");

    // Cache reuse in a renumbered doc preserves BOTH renumbered chains AND inherited extra_tags.
    let renumbered = graph(serde_json::json!({"units":"mm","root":5,"nodes":[
        {"op":"sphere","r":1},
        {"op":"cuboid","size":{"x":30,"y":16,"z":10},"tag":"hub"},
        {"op":"cuboid","size":{"x":10,"y":10,"z":14},"tag":"arm"},
        {"op":"translate","child":2,"by":{"x":0,"y":0,"z":10}},
        {"op":"union","children":[1,3],"blend":0},
        {"op":"fillet","child":4,"radius":2,"selector":{"between":["hub","arm"]},"tag":"blend"}
    ]}));
    let mut cache = BuildCache::default();
    with_reuse(&mut cache, &doc, || build_part(&doc).unwrap());
    let kept = cache.len();
    let hit = with_reuse(&mut cache, &renumbered, || build_part(&renumbered).unwrap());
    assert_eq!(cache.len(), kept, "subtree served from cache");
    let hit_body = crate::perceive::Body::new(None, &hit.shape, &hit.names[0]);
    let hit_blends: Vec<_> = hit.names[0]
        .made_by
        .iter()
        .zip(&hit_body.face_tags)
        .filter(|(chains, _)| *chains == &[vec![5]])
        .collect();
    assert_eq!(hit_blends.len(), blend_faces);
    for (_, tags) in hit_blends {
        assert!(tags.iter().any(|t| t == "hub") && tags.iter().any(|t| t == "arm") && tags.iter().any(|t| t == "blend"));
    }
}

#[test]
fn piece_preserves_makers_and_tags_via_identity() {
    let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":30,"y":10,"z":10},"tag":"bar"},
        {"op":"cuboid","size":{"x":6,"y":20,"z":20},"tag":"slot"},
        {"op":"difference","base":0,"tools":[1],"blend":0},
        {"op":"piece","child":2,"index":0,"of":2,"tag":"left"},
        {"op":"piece","child":2,"index":1,"of":2,"tag":"right"}
    ]}));
    let left_doc = graph(serde_json::json!({"units":"mm","root":3,"nodes": doc.nodes[..4].to_vec()}));
    let left = build_part(&left_doc).unwrap();
    let right = build_part(&doc).unwrap();
    for (part, side_tag) in [(&left, "left"), (&right, "right")] {
        let body = crate::perceive::Body::new(None, &part.shape, &part.names[0]);
        assert_eq!(body.face_tags.len(), 6);
        let bar_faces = body.face_tags.iter().filter(|t| t.iter().any(|s| s == "bar")).count();
        let slot_faces = body.face_tags.iter().filter(|t| t.iter().any(|s| s == "slot")).count();
        assert_eq!((bar_faces, slot_faces), (5, 1), "{side_tag}: {:?}", body.face_tags);
        assert!(body.face_tags.iter().all(|t| t.iter().any(|s| s == side_tag)));
        // Makers survive into Op::Piece (5 faces from bar node 0, 1 face from slot node 1).
        let from_bar = part.names[0].made_by.iter().filter(|c| c[0][0] == 0).count();
        let from_slot = part.names[0].made_by.iter().filter(|c| c[0][0] == 1).count();
        assert_eq!((from_bar, from_slot), (5, 1), "{side_tag}: {:?}", part.names[0].made_by);
    }
}

#[test]
fn generated_by_survives_transforms_and_shell_via_edge_identity() {
    // 1. Rotate + mirror preserve generatedBy edges via traversal-order rebinding and Edge::identity().
    let doc = graph(serde_json::json!({"units":"mm","root":5,"nodes":[
        {"op":"cuboid","size":{"x":30,"y":20,"z":8},"tag":"plate"},
        {"op":"cylinder","r":3,"h":16},
        {"op":"difference","base":0,"tools":[1],"blend":0,"tag":"drilled"},
        {"op":"rotate","child":2,"axis":{"x":0,"y":0,"z":1},"degrees":35},
        {"op":"mirror","child":3,"normal":{"x":1,"y":0,"z":0}},
        {"op":"chamfer","child":4,"distance":0.5,
         "selector":{"generatedBy":"drilled","curve":"circle","role":"hole"},
         "expect":{"count":2}}
    ]}));
    let part = build_part(&doc).unwrap();
    assert_eq!(part.treatment_edges[&5].edges, 2);

    // 2. Non-uniform scale and Op::Shell also preserve generatedBy via Edge::identity().
    let scaled_doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
        {"op":"cuboid","size":{"x":30,"y":20,"z":8},"tag":"plate"},
        {"op":"cylinder","r":3,"h":16},
        {"op":"difference","base":0,"tools":[1],"blend":0,"tag":"drilled"},
        {"op":"scale","child":2,"by":{"x":1.5,"y":1.0,"z":1.0}},
        {"op":"chamfer","child":3,"distance":0.4,
         "selector":{"generatedBy":"drilled"},"expect":{"count":2}}
    ]}));
    assert_eq!(build_part(&scaled_doc).unwrap().treatment_edges[&4].edges, 2);

    // 3. Every transform preserves kernel_edges traversal order 1-to-1.
    let base = build_node(&doc, 2, DVec3::ZERO).unwrap().shape;
    let orig_edges = kernel_edges(&base);
    let axis = DVec3::new(1.0, 2.0, 3.0).normalize();
    let quat = glam::DQuat::from_axis_angle(axis, 0.7);
    let moves: [(&str, &dyn Fn(&Shape) -> Shape, &dyn Fn(DVec3) -> DVec3); 5] = [
        ("move", &|s| s.translated(DVec3::new(3.0, -4.0, 5.0)), &|p| p + DVec3::new(3.0, -4.0, 5.0)),
        ("turn", &|s| s.rotated(DVec3::ZERO, axis, 0.7), &|p| quat * p),
        ("mirror", &|s| s.scaled_uniform(DVec3::ZERO, -1.0).rotated(DVec3::ZERO, DVec3::X, PI), &|p| DVec3::new(-p.x, p.y, p.z)),
        ("scale", &|s| s.scaled_uniform(DVec3::ZERO, 2.5), &|p| p * 2.5),
        ("stretch", &|s| s.scaled_axes(DVec3::new(1.0, 2.0, 0.5)).unwrap(), &|p| p * DVec3::new(1.0, 2.0, 0.5)),
    ];
    for (name, moved, moved_pt) in moves {
        let copy = moved(&base);
        let copy_edges = kernel_edges(&copy);
        assert_eq!(copy_edges.len(), orig_edges.len(), "{name}: edge count");
        for (i, (orig, cpy)) in orig_edges.iter().zip(&copy_edges).enumerate() {
            let a = orig.curve_info().unwrap();
            let b = cpy.curve_info().unwrap();
            let expected_s = moved_pt(a.start);
            let expected_e = moved_pt(a.end);
            let same_dir = b.start.distance(expected_s) < 1e-5 && b.end.distance(expected_e) < 1e-5;
            let rev_dir = b.start.distance(expected_e) < 1e-5 && b.end.distance(expected_s) < 1e-5;
            assert!(
                same_dir || rev_dir,
                "{name}: edge {i} endpoints ({:?}, {:?}) vs expected ({:?}, {:?})",
                b.start, b.end, expected_s, expected_e
            );
        }
    }
}
