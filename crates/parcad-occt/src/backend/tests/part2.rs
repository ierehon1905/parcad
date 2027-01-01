use super::*;

#[test]
fn corner_vertex_expands_to_its_three_incident_box_edges() {
    let shape = AdHocShape::make_box_point_point(
        DVec3::new(-5.0, -5.0, -5.0),
        DVec3::new(5.0, 5.0, 5.0),
    )
    .0;
    let target = EdgeTarget::Vertices {
        vertices: VertexSelector::Directional(">X and >Y and >Z".to_owned()),
        expect: Some(EdgeExpectation { count: Some(1), ..Default::default() }),
    };

    let selected = select_edge_target(&empty_doc(), &shape, &target, &EdgeLineage::default(), 0, "body")
        .unwrap();
    assert_eq!(selected.edges.len(), 3);
    assert_eq!(selected.vertices, [DVec3::new(5.0, 5.0, 5.0)]);
}

#[test]
fn fillets_one_selected_box_corner() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "fillet",
                    "child": 0,
                    "radius": 1,
                    "vertices": ">X and >Y and >Z",
                    "expect": { "count": 1 }
                }
            ]
        }"#,
    )
    .unwrap();

    let target = inspect_edge_target(&doc, 1).unwrap();
    assert_eq!(target.edges.len(), 3);
    assert_eq!(target.vertices.len(), 1);
    assert_eq!(target.vertices[0].point, [5.0, 5.0, 5.0]);
    build(&doc).unwrap();
}

/// A fillet whose trim line on the floor ends exactly on a hole's rim, put
/// to the kernel directly: stock OCCT returns the floor face with its
/// outer wire touching the hole at a point no vertex marks, which
/// `BRepCheck` rejects. The vendored kernel patch 0007 has the fillet
/// builder cut both edges there, sharing one vertex, and the volume is the
/// one a point contact gives — the same part with the hole clear.
/// docs/DEV_GOTCHAS.md, "A fillet that ends exactly on a hole's rim". Through
/// the graph the same part is built before its cut (see
/// `treat_before_cuts`), which is why this test does not go that way.
#[test]
fn a_fillet_ending_on_a_hole_rim_builds_valid_with_the_touch_as_a_vertex() {
    let part = |hole_x: f64| -> Shape {
        let base = AdHocShape::make_box_point_point(DVec3::new(-20.0, -15.0, 0.0), DVec3::new(20.0, 15.0, 5.0)).0;
        let fin = AdHocShape::make_box_point_point(DVec3::new(-1.5, -15.0, 5.0), DVec3::new(1.5, 15.0, 20.0)).0;
        let body = unified(base.union(&fin).shape);
        let hole = AdHocShape::make_cylinder(DVec3::new(hole_x, 0.0, -5.0), 2.5, 20.0).0;
        let mut cut = unified(body.subtract(&hole).shape);
        let roots: Vec<Edge> = cut
            .edges()
            .filter(|e| {
                let (p, _) = e.middle();
                (p.x.abs() - 1.5).abs() < 1e-6 && (p.z - 5.0).abs() < 1e-6 && p.y.abs() < 1e-6
            })
            .collect();
        let unique = unique_edges(roots);
        assert_eq!(unique.len(), 2, "the fin's two root edges");
        cut.fillet_edges_with_history(2.0, &unique, BlendContinuity::Tangent).expect("the fillet builds");
        cut
    };
    let touching = part(6.0);
    let clear = part(8.0);
    touching.check_validity(true).expect("BRepCheck accepts the builder's own result");
    let touched = touching.signed_volume();
    let cleared = clear.signed_volume();
    assert!((touched - cleared).abs() < 1e-3, "touching {touched} vs clear {cleared}");
    assert!((touched - 7303.330).abs() < 1e-3, "{touched}");
    assert_eq!(touching.faces().count(), clear.faces().count());
    // The floor's trim line and the rim are each cut in two at the touch;
    // the explorer visits an edge once per face, so two edges in two faces.
    assert_eq!(touching.edges().count(), clear.edges().count() + 4);
}

/// A post whose fillet or chamfer just reaches the side of its plate, put
/// to the kernel directly: patch 0014, docs/DEV_GOTCHAS.md, "A foot that
/// touches the plate's own edge". Turned to angles no axis lines up with as
/// well, because the faulty face passed `BRepCheck` at some and not at others.
#[test]
fn a_foot_touching_the_plates_edge_builds_valid_wherever_it_touches() {
    use std::f64::consts::PI;
    let post_radius = 9.0;
    let post_above_plate = 25.0;
    let blend = 4.0;
    let plate_and_post = 60.0 * 60.0 * 10.0 + PI * post_radius * post_radius * post_above_plate;
    let corner_square = blend * blend;
    let corner_quarter_disc = PI * corner_square / 4.0;
    let fillet_section = corner_square - corner_quarter_disc;
    let quarter_disc_centroid = blend - 4.0 * blend / (3.0 * PI);
    let fillet_centroid = (corner_square * blend / 2.0 - corner_quarter_disc * quarter_disc_centroid) / fillet_section;
    let filleted = plate_and_post + 2.0 * PI * (post_radius + fillet_centroid) * fillet_section;
    let chamfered = plate_and_post + 2.0 * PI * (post_radius + blend / 3.0) * corner_square / 2.0;

    let root_blended = |post: DVec3, turn_deg: f64, chamfer: bool| -> Shape {
        let plate = AdHocShape::make_box_point_point(DVec3::new(-30.0, -30.0, 0.0), DVec3::new(30.0, 30.0, 10.0)).0;
        let post_shape = AdHocShape::make_cylinder(post, post_radius, 30.0).0;
        let turn_axis = DVec3::new(1.0, 2.0, 3.0).normalize();
        let mut part = unified(plate.union(&post_shape).shape).rotated(DVec3::ZERO, turn_axis, turn_deg.to_radians());
        let turned = glam::DQuat::from_axis_angle(turn_axis, turn_deg.to_radians());
        let root_centre = turned * DVec3::new(post.x, post.y, 10.0);
        let root: Vec<Edge> = unique_edges(
            part.edges()
                .filter(|e| {
                    describe_edge(e.clone())
                        .is_some_and(|d| (DVec3::from(d.centre) - root_centre).length() < 1e-6)
                })
                .collect(),
        );
        assert_eq!(root.len(), 1, "the post's root edge");
        if chamfer {
            part.chamfer_edges_with_history(blend, &root).expect("the chamfer builds");
        } else {
            part.fillet_edges_with_history(blend, &root, BlendContinuity::Tangent).expect("the fillet builds");
        }
        part
    };

    let clear_edges = root_blended(DVec3::new(0.0, 0.0, 5.0), 0.0, false).edges().count();
    // The explorer visits an edge once per face, so each edge more counts twice.
    let touching = [
        ("where the foot starts", DVec3::new(17.0, 0.0, 5.0), 9, 2),
        ("half a turn on", DVec3::new(-17.0, 0.0, 5.0), 9, 4),
        ("a quarter on", DVec3::new(0.0, 17.0, 5.0), 9, 4),
        ("two sides, one where it starts", DVec3::new(17.0, 17.0, 5.0), 10, 6),
        ("two sides", DVec3::new(-17.0, -17.0, 5.0), 10, 8),
    ];
    for (name, post, faces, more_edges) in touching {
        for chamfer in [false, true] {
            for turn_deg in [0.0, 17.0, 101.0, 223.0] {
                let part = root_blended(post, turn_deg, chamfer);
                let what = format!("{name}, chamfer {chamfer}, turned {turn_deg}");
                part.check_validity(true).unwrap_or_else(|e| panic!("{what}: {e}"));
                let expected = if chamfer { chamfered } else { filleted };
                let volume = part.signed_volume();
                assert!((volume - expected).abs() < 1e-3, "{what}: {volume} vs {expected}");
                assert_eq!(part.faces().count(), faces, "{what}");
                assert_eq!(part.edges().count(), clear_edges + more_edges, "{what}");
            }
        }
    }
}

/// A port whose flat floor is tangent to a bore under it, its seam at each of the two points where the bore's holes in
/// the port's wall touch the floor's circle, and clear of them, plus a closed non-periodic B-spline wall. A chamfer or
/// fillet on the rim and a later cut all build that wall again, and patch 0016 is why it is not torn where the seam
/// meets such a point: docs/DEV_GOTCHAS.md, "A vertex on the seam that no seam edge reaches". The volumes are closed forms
/// but for the bore and port's overlap, integrated here.
#[test]
fn a_port_wall_pinched_on_its_seam_is_built_again_whole() {
    use std::f64::consts::PI;
    const BORE_RADIUS: f64 = 4.0;
    const PORT_RADIUS: f64 = 5.0;
    const LEAD_IN: f64 = 1.0;
    const SLAB: f64 = 10.0;
    const STEPS: u32 = 20_000;
    let step = PI / f64::from(STEPS);
    let overlap: f64 = (0..STEPS)
        .map(|k| {
            let across = -PI / 2.0 + step * (f64::from(k) + 0.5);
            let chord = (PORT_RADIUS.powi(2) - (BORE_RADIUS * across.sin()).powi(2)).sqrt();
            4.0 * (BORE_RADIUS * across.cos()).powi(2) * chord * step
        })
        .sum();
    let port_section = PI * PORT_RADIUS.powi(2);
    let drilled = 80.0 * 50.0 * 40.0 - PI * BORE_RADIUS.powi(2) * 80.0 - port_section * 24.0 + overlap;
    let ring = PI * (PORT_RADIUS * LEAD_IN.powi(2) + LEAD_IN.powi(3) / 3.0);
    let fillet_ring = 2.0 * PI * LEAD_IN.powi(2) * (PORT_RADIUS * (1.0 - PI / 4.0) + LEAD_IN * (5.0 / 6.0 - PI / 4.0));
    let slab = (80.0 * 50.0 - port_section) * SLAB;

    let block: Shape = AdHocShape::make_box_point_point(DVec3::new(-40.0, -25.0, -20.0), DVec3::new(40.0, 25.0, 20.0)).0.into();
    let bore: Shape = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -48.0), BORE_RADIUS, 96.0).0.into();
    let bore = bore.rotated(DVec3::ZERO, DVec3::Y, PI / 2.0);
    let port_foot = DVec3::new(-22.0, 0.0, -BORE_RADIUS);
    let port: Shape = AdHocShape::make_cylinder(port_foot, PORT_RADIUS, 50.0).0.into();
    let top: Shape = AdHocShape::make_box_point_point(DVec3::new(-50.0, -30.0, 20.0 - SLAB), DVec3::new(50.0, 30.0, 30.0)).0.into();
    let turn_axis = DVec3::new(1.0, 2.0, 3.0).normalize();
    for seam_deg in [0.0, 90.0, 180.0_f64] {
        for turn_deg in [0.0, 101.0_f64] {
            let turned = |shape: &Shape| shape.rotated(DVec3::ZERO, turn_axis, turn_deg.to_radians());
            let part = unified(block.subtract(&bore).shape);
            let part = turned(&unified(part.subtract(&port.rotated(port_foot, DVec3::Z, seam_deg.to_radians())).shape));
            let holds = |what: &str, shape: &Shape, volume: f64| {
                let what = format!("{what}, seam at {seam_deg}, turned {turn_deg}");
                assert_eq!(shape.check_validity(false), Ok(()), "{what}");
                let built = shape.signed_volume();
                assert!((built - volume).abs() < 1e-3, "{what}: {built} against {volume}");
                assert_eq!(open_mesh_edges(shape, crate::protocol::SHOWN_DEFLECTION_MM), 0, "{what}, meshed");
            };
            holds("the drilled block", &part, drilled);
            let rim: Vec<Edge> = selectable_edges(&part)
                .unwrap()
                .into_iter()
                .filter(|e| (e.length - 2.0 * PI * PORT_RADIUS).abs() < 1e-6 && e.dihedral == Some(Dihedral::Convex))
                .flat_map(|e| e.edges)
                .collect();
            assert_eq!(rim.len(), 1);
            let led_in = attempt_treatment(&part, &rim, LEAD_IN, Treat::Chamfer, bbox(&part)).unwrap();
            holds("a lead-in", &led_in, drilled - ring);
            let filleted =
                attempt_treatment(&part, &rim, LEAD_IN, Treat::Fillet(BlendContinuity::Tangent), bbox(&part)).unwrap();
            holds("a fillet", &filleted, drilled - fillet_ring);
            holds("a slab cut off the top", &unified(part.subtract(&turned(&top)).shape), drilled - slab);
        }
    }

    // B-spline walls of semi-axes PORT_RADIUS x BSPLINE_Y, the seam still on the bore contact at y = 0, z = -BORE_RADIUS:
    // the port scaled along y, a rational surface that is periodic, and a closed fit extruded, which is closed and is not.
    const BSPLINE_Y: f64 = 6.0;
    let bspline_overlap: f64 = (0..STEPS)
        .map(|k| {
            let across = -PI / 2.0 + step * (f64::from(k) + 0.5);
            let half_x = PORT_RADIUS * (1.0 - (BORE_RADIUS * across.sin() / BSPLINE_Y).powi(2)).sqrt();
            4.0 * (BORE_RADIUS * across.cos()).powi(2) * half_x * step
        })
        .sum();
    let bspline_section = PI * PORT_RADIUS * BSPLINE_Y;
    let bspline_drilled =
        80.0 * 50.0 * 40.0 - PI * BORE_RADIUS.powi(2) * 80.0 - bspline_section * 24.0 + bspline_overlap;
    let bspline_slab = (80.0 * 50.0 - bspline_section) * SLAB;
    let bspline_port: Shape = AdHocShape::make_cylinder(DVec3::ZERO, PORT_RADIUS, 50.0)
        .0
        .scaled_axes(DVec3::new(1.0, BSPLINE_Y / PORT_RADIUS, 1.0))
        .unwrap()
        .translated(port_foot)
        .into();
    assert!(
        bspline_port
            .faces()
            .any(|f| f.surface_info().is_some_and(|s| s.kind == opencascade::inspect::SurfaceType::BSpline)),
        "expected non-uniformly scaled port wall to be a B-spline surface"
    );
    let ellipse: Vec<[f64; 2]> = (0..48)
        .map(|k| 2.0 * PI * f64::from(k) / 48.0)
        .map(|at| [PORT_RADIUS * at.cos(), BSPLINE_Y * at.sin()])
        .collect();
    let fitted = serde_json::json!({"units": "mm", "root": 0, "nodes": [
        {"op": "extrude", "profile": [{"fit": ellipse, "tolerance": 1e-4}], "height": 50, "draft": 0}
    ]});
    let fitted_port = build_part(&serde_json::from_value(fitted).unwrap()).unwrap().shape.translated(port_foot + DVec3::Z * 25.0);
    let drilled_block = unified(block.subtract(&bore).shape);
    for (wall, port) in [("periodic", &bspline_port), ("closed", &fitted_port)] {
        for seam_deg in [0.0, 180.0_f64] {
            for turn_deg in [0.0, 101.0_f64] {
                let turned = |shape: &Shape| shape.rotated(DVec3::ZERO, turn_axis, turn_deg.to_radians());
                let port = port.rotated(port_foot, DVec3::Z, seam_deg.to_radians());
                let bspline_part = turned(&unified(drilled_block.subtract(&port).shape));
                assert_eq!(
                    bspline_part.check_validity(false),
                    Ok(()),
                    "{wall} port drilled block, seam at {seam_deg}, turned {turn_deg}"
                );
                // `signed_volume` integrates B-spline faces adaptively to 1e-7 relative error (~0.015 mm3 here).
                let got_drilled = bspline_part.signed_volume();
                assert!(
                    (got_drilled - bspline_drilled).abs() < 0.05,
                    "{wall} drilled, seam at {seam_deg}, turned {turn_deg}: {got_drilled} vs {bspline_drilled}"
                );
                let bspline_cut = unified(bspline_part.subtract(&turned(&top)).shape);
                assert_eq!(
                    bspline_cut.check_validity(false),
                    Ok(()),
                    "{wall} port slab cut, seam at {seam_deg}, turned {turn_deg}"
                );
                let got_cut = bspline_cut.signed_volume();
                assert!(
                    (got_cut - (bspline_drilled - bspline_slab)).abs() < 0.05,
                    "{wall} cut, seam at {seam_deg}, turned {turn_deg}: {got_cut} vs {}",
                    bspline_drilled - bspline_slab
                );
                assert_eq!(
                    open_mesh_edges(&bspline_cut, crate::protocol::SHOWN_DEFLECTION_MM),
                    0,
                    "{wall} port slab cut, seam at {seam_deg}, turned {turn_deg}, meshed"
                );
            }
        }
    }
}

/// What a fillet's foot can meet on the face it trims, 0.01 mm short of it,
/// on it and 0.01 mm past it, put to the kernel and the checks every
/// treatment goes through, then meshed at the finest and coarsest a reply uses.
/// The volumes are not the kernel's: closed forms, and where the foot has
/// passed an edge the section the kernel defines there, integrated here.
/// The refused rows are the limits docs/DEV_GOTCHAS.md states ("A foot that
/// touches the plate's own edge"); one that starts to build is moved there.
#[test]
fn a_foot_meeting_an_edge_a_corner_or_another_foot_builds_or_is_refused_as_documented() {
    use std::f64::consts::PI;
    const POST_RADIUS: f64 = 9.0;
    const BLEND: f64 = 4.0;
    const FOOT_RADIUS: f64 = POST_RADIUS + BLEND;
    const EVERY: [bool; 3] = [true, true, true];
    const NOT_PAST: [bool; 3] = [true, true, false];
    const ONLY_SHORT: [bool; 3] = [true, false, false];

    struct Contact {
        name: &'static str,
        /// The part before the fillet, its foot this far past the contact.
        part: Box<dyn Fn(f64) -> Shape>,
        blend: f64,
        /// The post's root alone, where the part has other inside corners.
        only_root: bool,
        volume: Box<dyn Fn(f64) -> f64>,
        builds: [bool; 3],
    }

    fn block(from: [f64; 3], to: [f64; 3]) -> Shape {
        AdHocShape::make_box_point_point(DVec3::from(from), DVec3::from(to)).0.into()
    }
    fn rod(foot: [f64; 3], radius: f64, height: f64) -> Shape {
        AdHocShape::make_cylinder(DVec3::from(foot), radius, height).0.into()
    }
    fn post(x: f64, y: f64) -> Shape {
        rod([x, y, 5.0], POST_RADIUS, 30.0)
    }
    fn join(a: &Shape, b: &Shape) -> Shape {
        unified(a.union(b).shape)
    }
    fn less(a: &Shape, b: &Shape) -> Shape {
        unified(a.subtract(b).shape)
    }
    /// The ring a blend adds round a post of `radius` on a face with room for it.
    fn ring(radius: f64, blend: f64) -> f64 {
        let quarter_disc = PI * blend * blend / 4.0;
        let quarter_disc_centroid = radius + blend - 4.0 * blend / (3.0 * PI);
        let square_ring = PI * ((radius + blend).powi(2) - radius * radius) * blend;
        square_ring - 2.0 * PI * quarter_disc_centroid * quarter_disc
    }
    /// The same ring where the face stops `reach(azimuth)` from the axis: in
    /// each plane through the axis, the arc of the blend's radius tangent to the
    /// post that ends on the face's edge. That is the kernel's definition past an
    /// edge. A ball kept out of the solid leaves more: 1.31 mm³ at the corner.
    fn ring_resting_on(reach: impl Fn(f64) -> f64) -> f64 {
        const SECTORS: u32 = 40_000;
        let sector = 2.0 * PI / f64::from(SECTORS);
        let disc_under = |u: f64| (u * (BLEND * BLEND - u * u).max(0.0).sqrt() + BLEND * BLEND * (u / BLEND).min(1.0).asin()) / 2.0;
        let moment_under = |u: f64| -(BLEND * BLEND - u * u).max(0.0).powf(1.5) / 3.0;
        (0..SECTORS)
            .map(|k| {
                let foot = reach(sector * (f64::from(k) + 0.5)).min(FOOT_RADIUS);
                let short_by = FOOT_RADIUS - foot;
                let arc_centre_height = (BLEND * BLEND - short_by * short_by).sqrt();
                let square = arc_centre_height * (foot * foot - POST_RADIUS * POST_RADIUS) / 2.0;
                let disc = FOOT_RADIUS * (disc_under(BLEND) - disc_under(short_by));
                let moment = moment_under(BLEND) - moment_under(short_by);
                (square - (disc - moment)) * sector
            })
            .sum()
    }
    /// How far the axis is from a straight side `distance` away in the direction `side`.
    fn to_side(distance: f64, side: f64) -> impl Fn(f64) -> f64 {
        move |azimuth| {
            let towards = (azimuth - side).cos();
            if towards > 0.0 { distance / towards } else { f64::INFINITY }
        }
    }

    let post_volume = PI * POST_RADIUS * POST_RADIUS * 25.0;
    let blended_post = post_volume + ring(POST_RADIUS, BLEND);
    let strip = BLEND * BLEND * (1.0 - PI / 4.0);
    let rim_volume = move |past: f64| {
        let off_centre = 17.0 + past;
        let to_rim = |azimuth: f64| (900.0 - (off_centre * azimuth.sin()).powi(2)).sqrt() - off_centre * azimuth.cos();
        PI * 9000.0 + post_volume + ring_resting_on(to_rim)
    };
    let square_plate = || block([-30.0, -30.0, 0.0], [30.0, 30.0, 10.0]);
    let long_plate = || block([-40.0, -30.0, 0.0], [40.0, 30.0, 10.0]);
    let square_volume = 36_000.0;
    let long_volume = 48_000.0;
    let at_corner = 30.0 - FOOT_RADIUS / 2f64.sqrt();
    let at_corner_volume = move |past: f64| {
        let gap = 30.0 - at_corner - past;
        let side = to_side(gap, 0.0);
        let other_side = to_side(gap, PI / 2.0);
        square_volume + post_volume + ring_resting_on(|azimuth| side(azimuth).min(other_side(azimuth)))
    };
    let pocketed = move |past: f64| less(&join(&long_plate(), &post(-10.0, 0.0)), &block([3.0 - past, -10.0, -10.0], [13.0 - past, 10.0, 20.0]));
    let pocket = 2000.0;
    let pocket_corners = 4.0 * strip * 10.0;
    // A foot round the wall's sharp upright corner runs on until the two strips meet.
    let mitred_corner = BLEND.powi(3) * (5.0 / 3.0 - PI / 2.0);

    let contacts = [
        Contact {
            name: "a straight side, where the foot starts",
            part: Box::new(move |past| join(&square_plate(), &post(17.0 + past, 0.0))),
            blend: BLEND,
            only_root: true,
            volume: Box::new(move |past| square_volume + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, 0.0))),
            builds: EVERY,
        },
        Contact {
            name: "a straight side, partway round the foot",
            part: Box::new(move |past| join(&square_plate(), &post(0.0, 17.0 + past))),
            blend: BLEND,
            only_root: true,
            volume: Box::new(move |past| square_volume + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, PI / 2.0))),
            builds: EVERY,
        },
        Contact {
            name: "a round plate's rim",
            part: Box::new(move |past| join(&rod([0.0; 3], 30.0, 10.0), &post(17.0 + past, 0.0))),
            blend: BLEND,
            only_root: true,
            volume: Box::new(rim_volume),
            builds: EVERY,
        },
        Contact {
            name: "a round plate's rim, away from where either circle starts",
            part: Box::new(move |past| {
                let towards_rim = 40.0_f64.to_radians();
                let at = DVec3::new(towards_rim.cos(), towards_rim.sin(), 0.0) * (17.0 + past);
                join(&rod([0.0; 3], 30.0, 10.0), &post(at.x, at.y).rotated(at, DVec3::Z, PI / 4.0))
            }),
            blend: BLEND,
            only_root: true,
            volume: Box::new(rim_volume),
            builds: EVERY,
        },
        Contact {
            name: "a corner of the plate",
            part: Box::new(move |past| join(&square_plate(), &post(at_corner + past, at_corner + past))),
            blend: BLEND,
            only_root: true,
            volume: Box::new(at_corner_volume),
            builds: EVERY,
        },
        Contact {
            name: "a corner of the plate, where the foot starts",
            part: Box::new(move |past| {
                let at = DVec3::new(at_corner + past, at_corner + past, 0.0);
                join(&square_plate(), &post(at.x, at.y).rotated(at, DVec3::Z, PI / 4.0))
            }),
            blend: BLEND,
            only_root: true,
            volume: Box::new(at_corner_volume),
            builds: EVERY,
        },
        Contact {
            name: "four sides at once, the foot starting between two",
            part: Box::new(move |past| {
                let half = FOOT_RADIUS - past;
                let plate = block([-half, -half, 0.0], [half, half, 10.0]);
                join(&plate, &post(0.0, 0.0).rotated(DVec3::ZERO, DVec3::Z, PI / 4.0))
            }),
            blend: BLEND,
            only_root: true,
            volume: Box::new(move |past| {
                let half = FOOT_RADIUS - past;
                let to_any_side = |azimuth: f64| half / azimuth.cos().abs().max(azimuth.sin().abs());
                4.0 * half * half * 10.0 + post_volume + ring_resting_on(to_any_side)
            }),
            builds: EVERY,
        },
        Contact {
            name: "a pocket's edge",
            part: Box::new(pocketed),
            blend: BLEND,
            only_root: true,
            volume: Box::new(move |past| long_volume - pocket + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, 0.0))),
            builds: EVERY,
        },
        Contact {
            name: "a pocket's edge, the pocket's corners in the same fillet",
            part: Box::new(pocketed),
            blend: BLEND,
            only_root: false,
            volume: Box::new(move |past| {
                long_volume - pocket + pocket_corners + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, 0.0))
            }),
            builds: EVERY,
        },
        Contact {
            name: "a hole's rim",
            part: Box::new(move |past| less(&join(&long_plate(), &post(-10.0, 0.0)), &rod([6.0 - past, 0.0, -15.0], 3.0, 40.0))),
            blend: BLEND,
            only_root: true,
            volume: Box::new(move |_| long_volume - PI * 90.0 + blended_post),
            builds: EVERY,
        },
        Contact {
            name: "a straight foot and a hole's rim",
            part: Box::new(|past| {
                let finned = join(&block([-20.0, -15.0, 0.0], [20.0, 15.0, 5.0]), &block([-1.5, -15.0, 5.0], [1.5, 15.0, 20.0]));
                less(&finned, &rod([6.0 - past, 0.0, -5.0], 2.5, 20.0))
            }),
            blend: 2.0,
            only_root: false,
            volume: Box::new(|_| 7350.0 + 60.0 * 4.0 * (1.0 - PI / 4.0) - PI * 2.5 * 2.5 * 5.0),
            builds: EVERY,
        },
        Contact {
            name: "two round feet",
            part: Box::new(move |past| join(&join(&long_plate(), &post(-13.0, 0.0)), &post(13.0 - past, 0.0))),
            blend: BLEND,
            only_root: true,
            volume: Box::new(move |_| long_volume + 2.0 * blended_post),
            builds: NOT_PAST,
        },
        Contact {
            name: "a round foot and a straight one",
            part: Box::new(move |past| join(&join(&long_plate(), &post(-10.0, 0.0)), &block([7.0 - past, -30.0, 5.0], [13.0 - past, 30.0, 35.0]))),
            blend: BLEND,
            only_root: false,
            volume: Box::new(move |_| long_volume + blended_post + 6.0 * 60.0 * 25.0 + 2.0 * 60.0 * strip),
            builds: NOT_PAST,
        },
        Contact {
            name: "three feet at once, in a tray whose corners are rounded as well",
            part: Box::new(|past| {
                let tray = less(&block([-40.0, -30.0, 0.0], [40.0, 30.0, 20.0]), &block([-10.0, -7.0, 12.0], [10.0, 7.0, 40.0]));
                join(&tray, &rod([3.0 + past, 0.0, 10.0], 3.0, 30.0))
            }),
            blend: 2.0,
            only_root: false,
            volume: Box::new(|_| {
                let round = 4.0 * (1.0 - PI / 4.0);
                let three_rounds_meeting = 8.0 * (1.0 - PI / 6.0);
                let floor = 2.0 * (16.0 + 10.0) * round;
                let uprights = 4.0 * (8.0 - 2.0) * round;
                let tray = 80.0 * 60.0 * 20.0 - 20.0 * 14.0 * 8.0 + floor + uprights + 4.0 * three_rounds_meeting;
                tray + PI * 9.0 * 28.0 + ring(3.0, 2.0)
            }),
            builds: NOT_PAST,
        },
        Contact {
            name: "two straight feet, the face between them used up",
            part: Box::new(move |past| {
                let one = join(&long_plate(), &block([-10.0, -30.0, 5.0], [-4.0, 30.0, 35.0]));
                join(&one, &block([4.0 - past, -30.0, 5.0], [10.0 - past, 30.0, 35.0]))
            }),
            blend: BLEND,
            only_root: false,
            volume: Box::new(move |_| long_volume + 2.0 * 6.0 * 60.0 * 25.0 + 4.0 * 60.0 * strip),
            builds: ONLY_SHORT,
        },
        Contact {
            name: "a side the foot runs along, the face beyond it used up",
            part: Box::new(move |past| join(&square_plate(), &block([-30.0, 16.0 + past, 5.0], [30.0, 26.0 + past, 30.0]))),
            blend: BLEND,
            only_root: false,
            volume: Box::new(move |_| square_volume + 60.0 * 10.0 * 20.0 + 2.0 * 60.0 * strip),
            builds: ONLY_SHORT,
        },
        Contact {
            name: "a side a short wall's foot runs along",
            part: Box::new(move |past| join(&square_plate(), &block([-10.0, 16.0 + past, 5.0], [10.0, 26.0 + past, 30.0]))),
            blend: BLEND,
            only_root: false,
            volume: Box::new(move |_| square_volume + 20.0 * 10.0 * 20.0 + 60.0 * strip + 4.0 * mitred_corner),
            builds: ONLY_SHORT,
        },
        Contact {
            name: "a round recess the foot fills",
            part: Box::new(|past| {
                let cup = less(&rod([0.0; 3], 30.0, 20.0), &rod([0.0, 0.0, 10.0], FOOT_RADIUS - past, 20.0));
                join(&cup, &rod([0.0, 0.0, 5.0], POST_RADIUS, 20.0))
            }),
            blend: BLEND,
            only_root: true,
            volume: Box::new(|past| {
                PI * (900.0 * 20.0 - (FOOT_RADIUS - past).powi(2) * 10.0) + PI * 81.0 * 15.0 + ring(POST_RADIUS, BLEND)
            }),
            builds: ONLY_SHORT,
        },
        Contact {
            name: "a post no taller than its blend",
            part: Box::new(move |past| join(&square_plate(), &rod([0.0, 0.0, 5.0], POST_RADIUS, 5.0 + BLEND - past))),
            blend: BLEND,
            only_root: true,
            volume: Box::new(move |past| square_volume + PI * 81.0 * (BLEND - past) + ring(POST_RADIUS, BLEND)),
            builds: ONLY_SHORT,
        },
    ];

    let turn_axis = DVec3::new(1.0, 2.0, 3.0).normalize();
    for contact in &contacts {
        for (step, past) in [-0.01, 0.0, 0.01].into_iter().enumerate() {
            for turn_deg in [0.0, 101.0_f64] {
                let what = format!("{}, {past} mm past, turned {turn_deg}", contact.name);
                let part = (contact.part)(past).rotated(DVec3::ZERO, turn_axis, turn_deg.to_radians());
                let inside_corners: Vec<Edge> = selectable_edges(&part)
                    .unwrap()
                    .into_iter()
                    .filter(|e| e.dihedral == Some(Dihedral::Concave))
                    .filter(|e| !contact.only_root || (e.length - 2.0 * PI * POST_RADIUS).abs() < 0.1)
                    .flat_map(|e| e.edges)
                    .collect();
                let kind = Treat::Fillet(BlendContinuity::Tangent);
                let built = attempt_treatment(&part, &inside_corners, contact.blend, kind, bbox(&part));
                assert_eq!(built.is_ok(), contact.builds[step], "{what}: {:?}", built.as_ref().err());
                if let Ok(built) = built {
                    let expected = (contact.volume)(past);
                    let volume = built.signed_volume();
                    assert!((volume - expected).abs() < 1e-3, "{what}: {volume} vs {expected}");
                    for deflection in [crate::protocol::SHOWN_DEFLECTION_MM, crate::protocol::MEASURING_DEFLECTION_MAX_MM] {
                        assert_eq!(open_mesh_edges(&built, deflection), 0, "{what}, meshed at {deflection}");
                    }
                }
            }
        }
    }
}

/// A contact is a distance in millimetres. On a cylinder the kernel's
/// parameter is an angle, and 1e-7 of it at a radius of 1000 mm is 1e-4 mm:
/// a hole's rim 5e-5 mm clear of a rib's fillet was joined to it.
#[test]
fn a_foot_just_clear_of_an_edge_on_a_wide_cylinder_is_not_joined_to_it() {
    const DRUM_RADIUS: f64 = 1000.0;
    const HALF_RIB: f64 = 5.0;
    const HOLE_RADIUS: f64 = 6.0;
    const BLEND: f64 = 4.0;
    const HEIGHT: f64 = 60.0;

    let edges_with_rim_clear_by = |clear: f64| {
        let drum: Shape = AdHocShape::make_cylinder(DVec3::ZERO, DRUM_RADIUS, HEIGHT).0.into();
        let rib: Shape = AdHocShape::make_box_point_point(
            DVec3::new(-HALF_RIB, 0.9 * DRUM_RADIUS, 0.0),
            DVec3::new(HALF_RIB, DRUM_RADIUS + 20.0, HEIGHT),
        )
        .0
        .into();
        let ribbed = unified(drum.union(&rib).shape);

        let foot_angle = ((HALF_RIB + BLEND) / (DRUM_RADIUS + BLEND)).asin();
        let hole_half_angle = (HOLE_RADIUS / DRUM_RADIUS).asin();
        let hole_angle = foot_angle + hole_half_angle + clear / DRUM_RADIUS;
        let upright: Shape = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, 0.9 * DRUM_RADIUS), HOLE_RADIUS, 0.2 * DRUM_RADIUS).0.into();
        let along_y = upright.rotated(DVec3::ZERO, DVec3::X, -std::f64::consts::FRAC_PI_2);
        let hole = along_y
            .rotated(DVec3::ZERO, DVec3::Z, -hole_angle)
            .translated(DVec3::Z * (HEIGHT / 2.0));
        let part = unified(ribbed.subtract(&hole).shape);

        let root_middle = DVec3::new(HALF_RIB, (DRUM_RADIUS * DRUM_RADIUS - HALF_RIB * HALF_RIB).sqrt(), HEIGHT / 2.0);
        let root: Vec<Edge> = selectable_edges(&part)
            .unwrap()
            .into_iter()
            .filter(|e| (e.centre - root_middle).length() < 1e-4)
            .flat_map(|e| e.edges)
            .collect();
        assert_eq!(root.len(), 1, "the rib's root beside the hole, {clear} mm clear");
        let kind = Treat::Fillet(BlendContinuity::Tangent);
        let built = attempt_treatment(&part, &root, BLEND, kind, bbox(&part)).unwrap_or_else(|e| panic!("{clear} mm clear: {e}"));
        built.edges().count()
    };

    let apart = edges_with_rim_clear_by(1.0);
    assert_eq!(edges_with_rim_clear_by(5e-5), apart, "5e-5 mm is a gap");
    assert!(edges_with_rim_clear_by(0.0) > apart, "touching, both curves are cut at the contact");
}

/// The coincident-face trap, measured as topology. A cutter 0.004 mm short
/// of the face it enters does not make a thin-lidded pocket — it makes no
/// pocket at all: one solid, two shells, the tool's own shape sealed inside.
/// The two safe rows of the docs/GOTCHAS.md table stay at zero voids, which
/// is what lets the refusal fire on the accident and not on `v-block.js`.
#[test]
fn a_buried_cutter_seals_a_void_and_a_flush_or_proud_one_does_not() {
    let plate = AdHocShape::make_box_point_point(
        DVec3::new(-30.0, -20.0, -10.0),
        DVec3::new(30.0, 20.0, 10.0),
    )
    .0;
    assert_eq!(plate.internal_void_count(), 0);

    let pocket_to = |top: f64| {
        AdHocShape::make_box_point_point(
            DVec3::new(-15.0, -10.0, 6.0),
            DVec3::new(15.0, 10.0, top),
        )
        .0
    };

    // 0.004 mm short of the top face: the shipped field defect.
    assert_eq!(plate.subtract(&pocket_to(9.996)).shape.internal_void_count(), 1);
    // Exactly on the face, and 3 mm proud of it: correct open pockets.
    assert_eq!(plate.subtract(&pocket_to(10.0)).shape.internal_void_count(), 0);
    assert_eq!(plate.subtract(&pocket_to(13.0)).shape.internal_void_count(), 0);
    // A blind pocket short of the *far* face is an ordinary feature.
    assert_eq!(
        plate
            .subtract(&AdHocShape::make_box_point_point(
                DVec3::new(-15.0, -10.0, 6.0),
                DVec3::new(15.0, 10.0, 13.0),
            ).0)
            .shape
            .internal_void_count(),
        0
    );
}

#[test]
fn a_cut_that_seals_a_void_is_refused_with_the_overshoot_rule() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 2,
            "nodes": [
                { "op": "cuboid", "size": { "x": 60, "y": 40, "z": 20 } },
                { "op": "cuboid", "size": { "x": 30, "y": 20, "z": 3.996 } },
                { "op": "difference", "base": 0, "tools": [3], "blend": 0.0 },
                { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 7.998 } }
            ]
        }"#,
    )
    .unwrap();

    let err = match build(&doc) {
        Ok(_) => panic!("a cut that seals a void must refuse, not build"),
        Err(e) => e.to_string(),
    };
    assert!(
        err.contains("sealed 1 closed void(s)") && err.contains("holeFor"),
        "the refusal must name the void and the overshoot fix, got: {err}"
    );
}

#[test]
fn growth_slip_is_one_sided() {
    let before = (DVec3::splat(-5.0), DVec3::splat(5.0));
    // Shrinking is the normal outcome of a fillet and must read as zero.
    let shrunk = (DVec3::splat(-4.0), DVec3::splat(4.0));
    assert_eq!(growth_slip(before, shrunk), 0.0);

    // Growing on any single axis, in either direction, is the failure.
    let grew_up = (DVec3::splat(-5.0), DVec3::new(5.0, 5.0, 5.4));
    assert!((growth_slip(before, grew_up) - 0.4).abs() < 1e-9);
    let grew_down = (DVec3::new(-5.3, -5.0, -5.0), DVec3::splat(5.0));
    assert!((growth_slip(before, grew_down) - 0.3).abs() < 1e-9);
}

#[test]
fn fillet_larger_than_the_material_is_rejected_not_returned() {
    // OCCT answers this one with a shape instead of an error, and the shape
    // is a 10 mm cube that came back roughly 14.95 x 14.10 x 10.54 mm. The
    // post-condition is the only thing standing between that and the user.
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                { "op": "fillet", "child": 0, "radius": 8, "selector": ">Z" }
            ]
        }"#,
    )
    .unwrap();

    // `Shape` is not Debug, so unwrap_err() is unavailable here.
    let err = match build(&doc) {
        Ok(_) => panic!("the kernel returned a shape for a fillet that cannot fit"),
        Err(e) => e.to_string(),
    };
    assert!(
        err.contains("outside the solid it started from"),
        "expected a containment refusal, got: {err}"
    );
}

#[test]
fn chamfers_one_selected_box_corner() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "chamfer",
                    "child": 0,
                    "distance": 1,
                    "vertices": ">X and >Y and >Z",
                    "expect": { "count": 1 }
                }
            ]
        }"#,
    )
    .unwrap();

    let target = inspect_edge_target(&doc, 1).unwrap();
    assert_eq!(target.edges.len(), 3);
    assert_eq!(target.vertices.len(), 1);
    build(&doc).unwrap();
}

#[test]
fn chamfers_one_selected_box_edge() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "chamfer",
                    "child": 0,
                    "distance": 1,
                    "selector": ">Z and >Y and |X",
                    "expect": { "count": 1 }
                }
            ]
        }"#,
    )
    .unwrap();

    let unchamfered_edges = build_node(&doc, 0, DVec3::ZERO)
        .unwrap()
        .shape
        .edges()
        .count();
    let chamfered_edges = build(&doc).unwrap().edges().count();

    // The selected edge is replaced by the new bevel-face boundary.
    assert_eq!(chamfered_edges, unchamfered_edges + 6);
}

#[test]
fn target_preview_resolves_the_pre_treatment_edge() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "units": "mm",
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 80, "y": 60, "z": 8 } },
                {
                    "op": "fillet",
                    "child": 0,
                    "radius": 2,
                    "selector": ">Z and >Y and |X"
                }
            ]
        }"#,
    )
    .unwrap();

    let target = inspect_edge_target(&doc, 1).unwrap();
    assert_eq!(target.edges.len(), 1);
    assert!(target.vertices.is_empty());
    assert_eq!(target.edges[0].id, "target@1.0");
    assert!((target.edges[0].length_mm - 80.0).abs() < 1e-3);
}

#[test]
fn target_preview_follows_a_parent_translation() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 2,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "fillet",
                    "child": 0,
                    "radius": 1,
                    "selector": ">Z and >Y and |X"
                },
                { "op": "translate", "child": 1, "by": { "x": 20, "y": 0, "z": 0 } }
            ]
        }"#,
    )
    .unwrap();

    let target = inspect_edge_target(&doc, 1).unwrap();
    assert_eq!(target.edges.len(), 1);
    assert!((target.edges[0].center[0] - 20.0).abs() < 1e-3);
}

#[test]
fn vertex_target_preview_follows_a_parent_translation() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 2,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "fillet",
                    "child": 0,
                    "radius": 1,
                    "vertices": ">X and >Y and >Z",
                    "expect": { "count": 1 }
                },
                { "op": "translate", "child": 1, "by": { "x": 20, "y": 0, "z": 0 } }
            ]
        }"#,
    )
    .unwrap();

    let target = inspect_edge_target(&doc, 1).unwrap();
    assert_eq!(target.vertices.len(), 1);
    assert_eq!(target.vertices[0].id, "target-vertex@1.0");
    assert_eq!(target.vertices[0].point, [25.0, 5.0, 5.0]);
}

#[test]
fn target_preview_follows_parent_rotation_and_scale() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 3,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "fillet",
                    "child": 0,
                    "radius": 1,
                    "selector": ">Z and >Y and |X"
                },
                {
                    "op": "rotate",
                    "child": 1,
                    "axis": { "x": 0, "y": 0, "z": 1 },
                    "degrees": 90
                },
                { "op": "scale", "child": 2, "by": { "x": 2, "y": 2, "z": 2 } }
            ]
        }"#,
    )
    .unwrap();

    let target = inspect_edge_target(&doc, 1).unwrap();
    assert_eq!(target.edges.len(), 1);
    assert!((target.edges[0].center[0] + 10.0).abs() < 1e-3);
    assert!(target.edges[0].center[1].abs() < 1e-3);
    assert!((target.edges[0].center[2] - 10.0).abs() < 1e-3);
    assert!((target.edges[0].length_mm - 20.0).abs() < 1e-3);
}

#[test]
fn unsupported_fillet_recipe_is_rejected_before_kernel_work() {
    let doc: Doc = serde_json::from_str(
        r#"{
            "root": 1,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                {
                    "op": "fillet",
                    "child": 0,
                    "radius": 1,
                    "selector": ">Z and |X",
                    "recipe": { "continuity": "tangent", "corner": "setback" }
                }
            ]
        }"#,
    )
    .unwrap();

    let error = match build_node(&doc, doc.root, DVec3::ZERO) {
        Ok(_) => panic!("setback corners must not be silently accepted"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("currently supports only \"rollingBall\""));
}

/// A box's four vertical edges run face to face and build curvature
/// continuous, measured; all twelve meet three at a corner and are refused
/// before the kernel is asked, naming a corner.
#[test]
fn smoothed_edges_are_measured_curvature_continuous_or_refused_at_a_corner() {
    let smooth = |selector: &str| -> Doc {
        serde_json::from_str(&format!(
            r#"{{
                "root": 1,
                "nodes": [
                    {{ "op": "cuboid", "size": {{ "x": 40, "y": 30, "z": 10 }} }},
                    {{
                        "op": "fillet",
                        "child": 0,
                        "radius": 4,
                        "selector": {selector},
                        "recipe": {{ "continuity": "curvature", "corner": "rollingBall" }}
                    }}
                ]
            }}"#
        ))
        .unwrap()
    };

    let doc = smooth(r#""|Z""#);
    let (built, measured) = measuring_fits(|| build_node(&doc, doc.root, DVec3::ZERO));
    let built = built.expect("four vertical edges smooth");
    assert_eq!(built.shape.faces().count(), 10);
    let jump = measured.curvature_jump_per_mm.expect("a smooth() records its curvature step");
    assert!(jump < 1e-9, "curvature step {jump}/mm where a fillet's would be 0.25");

    let doc = smooth(r#"{ "dihedral": "convex" }"#);
    let error = match build_node(&doc, doc.root, DVec3::ZERO) {
        Ok(_) => panic!("three smoothed edges at a corner must be refused"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("3 of them meet at") && error.contains("fillet() the ones"), "{error}");
}
