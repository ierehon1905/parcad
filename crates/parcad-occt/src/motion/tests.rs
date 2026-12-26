use super::*;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_point_to_a_triangle_in_the_plane() {
    let tri = [DVec2::new(0.0, 0.0), DVec2::new(4.0, 0.0), DVec2::new(0.0, 4.0)];
    assert!(close(distance_to_triangle(DVec2::new(1.0, 1.0), tri), 0.0));
    assert!(close(distance_to_triangle(DVec2::new(-3.0, 1.0), tri), 3.0));
    assert!(close(distance_to_triangle(DVec2::new(4.0, 4.0), tri), 8f64.sqrt()));
}

/// A turn's footprint keeps a triangle's band of radii and its extent
/// along the axis, and its reach is the furthest point per degree.
#[test]
fn a_footprint_keeps_what_a_turn_cannot_change() {
    let frame = Frame::new(&Motion::Turn { axis: [1.0, 0.0, 0.0], at: [0.0, -28.0, 16.2], degrees: [0.0, -90.0] });
    let tri = [DVec3::new(5.0, -28.0, 20.2), DVec3::new(7.0, -28.0, 20.2), DVec3::new(5.0, -24.0, 20.2)];
    let (rect, reach) = frame.footprint_of_triangle(tri);
    assert!(close(rect.lo.x, 5.0) && close(rect.hi.x, 7.0));
    assert!(close(rect.lo.y, 4.0), "nearest radius {}", rect.lo.y);
    assert!(close(rect.hi.y, 32f64.sqrt()), "farthest radius {}", rect.hi.y);
    assert!(close(reach, 32f64.sqrt().to_radians()));
    // A box straddling the axis reaches down to it.
    let (rect, _) = frame.footprint_of_box(DVec3::new(0.0, -1.0, -1.0), DVec3::new(1.0, 2.0, 3.0));
    assert!(close(rect.lo.y, 0.0) && close(rect.hi.y, 13f64.sqrt()));
    // The closed-form pose agrees with the kernel's about a point.
    let p = frame.affine(90.0).transform_point3(DVec3::new(5.0, -28.0, 20.2));
    assert!(close(p.x, 5.0) && close(p.y, -32.0) && close(p.z, 16.2), "{p}");
}

#[test]
fn a_long_sliver_splits_into_short_pieces() {
    let mut pieces = Vec::new();
    split([DVec3::ZERO, DVec3::new(100.0, 0.0, 0.0), DVec3::new(0.0, 1.0, 0.0)], 8.0, &mut pieces);
    assert!(pieces.len() >= 13, "{}", pieces.len());
    for [a, b, c] in &pieces {
        for (p, q) in [(a, b), (b, c), (c, a)] {
            assert!((*p - *q).length() <= 8.0 + 1e-9);
        }
    }
    let area: f64 = pieces.iter().map(|[a, b, c]| 0.5 * (*b - *a).cross(*c - *a).length()).sum();
    assert!(close(area, 50.0), "{area}");
}

fn linkage(json: serde_json::Value) -> Linkage {
    serde_json::from_value::<parcad_core::mechanism::Mechanism>(json).unwrap().resolve().unwrap()
}

/// The speed bound on a known chain: a slider carried on an arm. A point
/// 10 mm out along the arm, carried 20 mm further by the slide, turns at
/// up to 30 mm from the axis, so the bound counts the slide's rate once
/// and the turn's rate times that reach.
#[test]
fn a_chains_speed_sums_each_joints_rate_times_its_reach() {
    let linkage = linkage(serde_json::json!({ "joints": [
        { "body": "arm", "turns": { "about": "z", "at": [0, 0, 0] }, "knots": [[0, 0], [1, 90]] },
        { "body": "slider", "on": "arm", "slides": { "along": "x" }, "knots": [[0, 0], [0.5, 20], [1, 20]] }
    ] }));
    let chain = Chain::of(&linkage, "slider");
    assert_eq!(chain.joints.len(), 2);
    let radii = chain.radii(&[DVec3::new(10.0, 0.0, 0.0)], 0.0);
    assert!(close(radii[0], 1.0), "a slide carries every point 1 mm per mm");
    assert!(close(radii[1], 30.0), "10 mm out, plus the 20 mm the slide may already have carried it: {radii:?}");
    // Over the first half the slide runs at 40 mm per unit and the turn at 90°.
    let speed = chain.speed(&linkage, &radii, 0.0, 0.5);
    assert!(close(speed, 40.0 + 30.0 * 90f64.to_radians()), "{speed}");
    // Over the second half only the turn moves it.
    let speed = chain.speed(&linkage, &radii, 0.5, 1.0);
    assert!(close(speed, 30.0 * 90f64.to_radians()), "{speed}");
    // The arm's own point at 10 mm reaches only its own radius.
    let arm = Chain::of(&linkage, "arm");
    assert_eq!(arm.radii(&[DVec3::new(10.0, 0.0, 0.0)], 0.0), vec![10.0]);
    // A body the mechanism does not move has no chain and no speed.
    let still = Chain::of(&linkage, "base");
    assert!(still.joints.is_empty());
    assert!(close(still.speed(&linkage, &[], 0.0, 1.0), 0.0));
}

/// The pose the sweep applies to a shape agrees with the pose the core
/// computes for a point, and a box posed holds its corners.
#[test]
fn a_core_pose_is_applied_as_glam_reads_it() {
    let linkage = linkage(serde_json::json!({ "joints": [
        { "body": "lever", "turns": { "about": "y", "at": [-30, 0, 42] }, "knots": [[0, 0], [1, -18]] }
    ] }));
    let by = affine(linkage.pose_matrix("lever", 1.0));
    // The tip 50 mm out from the pin, turned -18° about +y, rises toward +z.
    let tip = by.transform_point3(DVec3::new(20.0, 0.0, 42.0));
    let expected = DVec3::new(-30.0 + 50.0 * 18f64.to_radians().cos(), 0.0, 42.0 + 50.0 * 18f64.to_radians().sin());
    assert!(close(tip.x, expected.x) && close(tip.y, expected.y) && close(tip.z, expected.z), "{tip} vs {expected}");
    let drawn = Box3 { lo: DVec3::new(0.0, -5.0, 40.0), hi: DVec3::new(20.0, 5.0, 44.0) };
    let posed = drawn.posed(by);
    assert!(posed.lo.x <= tip.x && tip.x <= posed.hi.x && posed.lo.z <= tip.z && tip.z <= posed.hi.z);
    assert!(close(Box3 { lo: DVec3::ZERO, hi: DVec3::ONE }.distance(&Box3 { lo: DVec3::new(3.0, 0.0, 0.0), hi: DVec3::new(4.0, 1.0, 1.0) }), 2.0));
}

/// A box from `lo` to `hi`, as two graph nodes: the cuboid and its move.
fn box_nodes(lo: [f64; 3], hi: [f64; 3]) -> [serde_json::Value; 2] {
    let size = |i: usize| hi[i] - lo[i];
    let mid = |i: usize| 0.5 * (lo[i] + hi[i]);
    [
        serde_json::json!({ "op": "cuboid", "size": { "x": size(0), "y": size(1), "z": size(2) } }),
        serde_json::json!({ "op": "translate", "child": 0, "by": { "x": mid(0), "y": mid(1), "z": mid(2) } }),
    ]
}

/// The lever's swing, degrees, over the drive.
const SWING: f64 = -18.0;
/// Where the lever's -y face stands in y above the point `x` when the
/// lever has turned `degrees` about +z through (-30, 0): the face is the
/// line of points 4 mm beside the lever's axis, which starts along +x.
fn lever_face_y(x: f64, degrees: f64) -> f64 {
    let (s, c) = degrees.to_radians().sin_cos();
    let along = (x + 30.0 - 4.0 * s) / c;
    along * s - 4.0 * c
}

/// A lever on a pin pushing a slider, in boxes: the `lever` (60 long, 8
/// wide, 6 tall) turns -18° about +z through (-30, 0, 0); the `pusher`
/// under its tip slides along y by the law that keeps its +y face 0.05 mm
/// below the lever's -y face at x = 12, sampled into knots as dsl.ts
/// would; a `rider` sits on the pusher; a `stop` stands in the lever's
/// path with its top at `stop_top`, 0.52 mm clear of the lever at the end
/// of the swing when -21, bitten when -20; the `base` lies 1 mm under all
/// of it. Checks as written in the script.
fn lever_and_pusher(stop_top: f64, checks: serde_json::Value) -> parcad_core::graph::Doc {
    let mut nodes = Vec::new();
    let mut bodies = Vec::new();
    for (name, lo, hi) in [
        ("base", [-40.0, -40.0, -6.0], [40.0, 10.0, -1.0]),
        ("lever", [-30.0, -4.0, 0.0], [30.0, 4.0, 6.0]),
        ("pusher", [5.0, -14.0, 0.0], [12.0, -4.05, 6.0]),
        ("rider", [6.0, -13.0, 7.0], [11.0, -6.0, 9.0]),
        ("stop", [14.0, stop_top - 10.0, 0.0], [20.0, stop_top, 6.0]),
    ] {
        let [cuboid, mut moved] = box_nodes(lo, hi);
        moved["child"] = serde_json::json!(nodes.len());
        nodes.push(cuboid);
        nodes.push(moved);
        bodies.push(serde_json::json!({ "name": name, "child": nodes.len() - 1 }));
    }
    nodes.push(serde_json::json!({ "op": "bodies", "bodies": bodies }));
    let law: Vec<[f64; 2]> = (0..=32)
        .map(|i| {
            let t = i as f64 / 32.0;
            [t, lever_face_y(12.0, SWING * t) + 4.0]
        })
        .collect();
    parcad_core::envelope::parse_doc(serde_json::json!({
        "units": "mm",
        "root": nodes.len() - 1,
        "nodes": nodes,
        "mechanism": { "drive": [0, 1], "joints": [
            { "body": "lever", "turns": { "about": "z", "at": [-30, 0, 0] }, "knots": [[0, 0], [1, SWING]] },
            { "body": "pusher", "slides": { "along": "y" }, "knots": law },
            { "body": "rider", "on": "pusher" }
        ] },
        "checks": checks,
    }))
    .unwrap()
}

/// The kernel's answer to every check of the doc, the way the judge asks.
fn measured(doc: &parcad_core::graph::Doc) -> Vec<MechanismMeasure> {
    let part = backend::build_part(doc).unwrap();
    let linkage = doc.mechanism.as_ref().unwrap().resolve().unwrap();
    let names = doc.names();
    let checks = doc
        .checks
        .iter()
        .map(|check| match &check.pushes {
            Some(pair) => MechanismCheck::Pushes { pair: pair.clone(), within_mm: check.within.unwrap() },
            None => MechanismCheck::Moves {
                pairs: check.moving_pairs(&linkage, &names, &doc.checks).into_iter().map(|[a, b]| [a.to_owned(), b.to_owned()]).collect(),
                at_least_mm: check.at_least.unwrap_or(0.0),
            },
        })
        .collect();
    measure_mechanisms(&part, &[MechanismSpec { linkage, checks }]).unwrap()
}

/// The lever and the stop, 0.52 mm apart at the end of the swing: a
/// moves check that passes reports that pair, that pose and that number,
/// certified; one asking for more fails on the same measurement; and the
/// pair whose relative motion is two joints — the lever against the
/// rider on the pusher — is swept along the drive and found nearest as
/// drawn.
#[test]
fn a_lever_clears_a_stop_by_what_the_sweep_measures() {
    let doc = lever_and_pusher(
        -21.0,
        serde_json::json!([
            { "moves": "all", "atLeast": 0.3 },
            { "pushes": ["lever", "pusher"], "within": 0.15 },
            { "moves": ["stop"], "atLeast": 0.8 },
            { "moves": ["rider"], "atLeast": 0.3 }
        ]),
    );
    let answers = measured(&doc);
    assert_eq!(answers.len(), 4);
    // The face slopes down toward +x, so the stop's top corner at x = 20
    // is nearest, square to the face.
    let expected = (lever_face_y(20.0, SWING) + 21.0) * SWING.to_radians().cos();
    let all = &answers[0];
    let least = all.least.as_ref().expect("a clearance was measured");
    assert_eq!((least.a.as_str(), least.b.as_str()), ("lever", "stop"));
    assert!((least.clearance_mm - expected).abs() < 0.01, "{} vs {expected}", least.clearance_mm);
    assert!((least.at_drive - 1.0).abs() < 1e-6, "{}", least.at_drive);
    assert!(all.deepest.is_none() && all.uncertified.is_none(), "{all:?}");
    let certified = all.certified_above_mm.expect("the whole drive is held");
    assert!(certified >= 0.3 && certified <= least.clearance_mm + 1e-9, "{certified}");
    // The closest points are on the two bodies in the part's frame: on
    // the stop's top corner, and 0.52 mm from it on the lever.
    let [on_lever, on_stop] = least.closest_mm;
    assert!((on_stop[1] + 21.0).abs() < 1e-6 && (on_stop[0] - 20.0).abs() < 1e-6, "{on_stop:?}");
    let apart = (0..3).map(|i| (on_lever[i] - on_stop[i]).powi(2)).sum::<f64>().sqrt();
    assert!((apart - least.clearance_mm).abs() < 1e-6);

    let stricter = &answers[2];
    let least = stricter.least.as_ref().unwrap();
    assert!((least.clearance_mm - expected).abs() < 0.01 && least.clearance_mm < 0.8);
    assert_eq!((least.a.as_str(), least.b.as_str()), ("lever", "stop"));

    let rider = &answers[3];
    let least = rider.least.as_ref().unwrap();
    assert_eq!((least.a.as_str(), least.b.as_str()), ("lever", "rider"));
    // As drawn the lever's -y face is 2 above the rider's top and its top
    // face 1 below the rider's underside; the pusher only carries the
    // rider further down the slope from there.
    assert!((least.clearance_mm - 5f64.sqrt()).abs() < 0.01, "{}", least.clearance_mm);
    assert!(least.at_drive.abs() < 0.02, "{}", least.at_drive);
    assert!(rider.certified_above_mm.is_some_and(|c| c >= 0.3), "{rider:?}");
}

/// The pusher tracks the lever's face 0.05 mm away by its sampled law:
/// a pushes check within 0.15 holds over the whole drive with the gap
/// and the depth both bounded, and one within 0.03 fails on the gap at
/// a measured pose, the two never biting.
#[test]
fn a_pusher_tracking_the_lever_is_proven_to_be_pushed() {
    let doc = lever_and_pusher(
        -21.0,
        serde_json::json!([
            { "pushes": ["lever", "pusher"], "within": 0.15 },
            { "pushes": ["lever", "pusher"], "within": 0.03 }
        ]),
    );
    let answers = measured(&doc);
    let held = &answers[0];
    assert!(held.uncertified.is_none(), "{held:?}");
    let gap = held.certified_gap_below_mm.expect("the gap is bounded");
    assert!(gap >= 0.05 && gap <= 0.15, "{gap}");
    // Never measured touching; what is proven of the depth is the slack
    // of the steps that held, under the limit.
    let depth = held.certified_depth_below_mm.expect("the depth is bounded");
    assert!(depth <= 0.15, "{depth}");
    assert!(held.deepest.is_none());
    let widest = held.widest_gap.as_ref().unwrap();
    assert!((widest.clearance_mm - 0.05).abs() < 0.002, "{}", widest.clearance_mm);
    assert_eq!((widest.a.as_str(), widest.b.as_str()), ("lever", "pusher"));
    assert!(held.measurements > 10);

    let failed = &answers[1];
    let widest = failed.widest_gap.as_ref().expect("the gap is past the limit somewhere");
    assert!(widest.clearance_mm > 0.03 && widest.clearance_mm < 0.06, "{}", widest.clearance_mm);
    assert!(failed.certified_gap_below_mm.is_none(), "a failed check proves nothing");
    assert!(failed.deepest.is_none());
}

/// With the stop 1 mm taller the lever's face bites it near the end of
/// the swing: the moves check reports the pair, the depth measured on
/// the whole solids and the drive value, and the pairs after it are not
/// posed.
#[test]
fn a_lever_biting_a_stop_fails_at_the_drive_value_it_bites() {
    let doc = lever_and_pusher(-20.0, serde_json::json!([{ "moves": ["stop"], "atLeast": 0.3 }]));
    let answers = measured(&doc);
    let bite = answers[0].deepest.as_ref().expect("the lever bites the stop");
    assert_eq!((bite.a.as_str(), bite.b.as_str()), ("lever", "stop"));
    assert!(bite.depth_mm > 0.05 && bite.depth_mm < 0.5, "{}", bite.depth_mm);
    // The face reaches y = -20 at x = 20 about 17.55° in, so from drive 0.975.
    assert!(bite.at_drive > 0.97 && bite.at_drive <= 1.0, "{}", bite.at_drive);
    assert!(bite.deepest_mm[1] < -19.5 && bite.deepest_mm[0] > 14.0, "{:?}", bite.deepest_mm);
    assert!(answers[0].certified_above_mm.is_none());
}

fn lever_turn(against: &[&str]) -> MotionSpec {
    MotionSpec {
        body: "lever".into(), frame: None,
        motion: Motion::Turn { axis: [0.0, 0.0, 1.0], at: [-30.0, 0.0, 0.0], degrees: [0.0, SWING] },
        against: against.iter().map(|&name| name.to_owned()).collect(),
        reading: MotionReading::Clear { at_least_mm: 0.3 },
    }
}

/// A check against several bodies is its pairs, each swept on its own and
/// side by side: the least of what each pair measures alone, at the same
/// pose, their measurements summed, and the least of what each proves.
/// A knob of a round cap and a pointer over a plate with a round boss on
/// it and a square post beside, the pair every shortcut of a turn is in:
/// bands the turn leaves still on either side, and pieces it moves.
fn knob_over_a_plate() -> BuiltPart {
    let [pointer, pointer_at] = box_nodes([11.0, -1.5, 10.0], [17.0, 1.5, 14.0]);
    let [slab, slab_at] = box_nodes([-40.0, -40.0, -2.0], [40.0, 40.0, 2.0]);
    let [post, post_at] = box_nodes([18.0, 1.0, 0.0], [24.0, 7.0, 20.0]);
    let on = |mut moved: serde_json::Value, child: usize| {
        moved["child"] = serde_json::json!(child);
        moved
    };
    let nodes = serde_json::json!([
        { "op": "cylinder", "r": 12.0, "h": 4.0 },
        { "op": "translate", "child": 0, "by": { "x": 0, "y": 0, "z": 12 } },
        pointer,
        on(pointer_at, 2),
        { "op": "union", "children": [1, 3], "blend": 0.0 },
        slab,
        on(slab_at, 5),
        { "op": "cylinder", "r": 8.0, "h": 11.0 },
        { "op": "translate", "child": 7, "by": { "x": 0, "y": 0, "z": 4 } },
        post,
        on(post_at, 9),
        { "op": "union", "children": [6, 8, 10], "blend": 0.0 },
        { "op": "bodies", "bodies": [{ "name": "knob", "child": 4 }, { "name": "plate", "child": 11 }] },
    ]);
    let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 12, "nodes": nodes })).unwrap();
    backend::build_part(&doc).unwrap()
}

fn knob_turn(at_least_mm: f64) -> MotionSpec {
    MotionSpec {
        body: "knob".into(), frame: None,
        motion: Motion::Turn { axis: [0.0, 0.0, 1.0], at: [0.0; 3], degrees: [0.0, 360.0] },
        against: vec!["plate".into()],
        reading: MotionReading::Clear { at_least_mm },
    }
}

/// The cap's underside is 0.5 mm over the boss at every angle, and the
/// sweep proves that without posing it at each.
#[test]
fn a_round_cap_over_a_round_boss_is_held_in_a_few_measurements() {
    let measured = &measure(&knob_over_a_plate(), &[knob_turn(0.3)]).unwrap()[0];
    assert!(measured.uncertified.is_none() && measured.deepest.is_none(), "{measured:?}");
    assert!(close(measured.least.as_ref().unwrap().clearance_mm, 0.5), "{measured:?}");
    // The pointer makes one face of its underside and the cap's, whose round rim is known to the mesh's deflection.
    assert!(measured.certified_above_mm.unwrap() >= 0.5 - SHOWN_DEFLECTION_MM - 1e-9, "{measured:?}");
    // 68 508 when every triangle was stepped against every other.
    assert!(measured.measurements < 600, "{} measurements", measured.measurements);
}

/// Asked for more than the boss leaves, the same sweep says so.
#[test]
fn a_band_nearer_than_allowed_is_still_found() {
    let measured = &measure(&knob_over_a_plate(), &[knob_turn(0.7)]).unwrap()[0];
    assert!(close(measured.least.as_ref().unwrap().clearance_mm, 0.5), "{measured:?}");
}

/// At every pose, the pieces the meshes leave in hold the nearest of all.
#[test]
fn the_pieces_the_meshes_leave_in_hold_the_nearest() {
    let part = knob_over_a_plate();
    let drawn = |name: &str| {
        let copy = body_of(&part, name).unwrap().bare_copy().unwrap();
        copy.mesh_with(&opencascade::mesh::MeshSettings { deflection: SHOWN_DEFLECTION_MM, ..Default::default() }).unwrap();
        copy
    };
    let relative = Relative::Single(Frame::new(&knob_turn(0.3).motion));
    let moving = Body::new("knob", &drawn("knob"), &relative, Side::Moving).unwrap();
    let fixed = Body::new("plate", &drawn("plate"), &relative, Side::Fixed).unwrap();
    let all: Vec<usize> = (0..fixed.pieces.len()).collect();
    let mut sweep = Sweep { moving, relative, range: [0.0, 360.0], unit: Unit::Degrees, measurements: 0, spent: 0, stop: None };
    let mut left_out = 0;
    for piece in 0..sweep.moving.pieces.len() {
        for t in [0.0, 11.0, 47.5, 180.0] {
            let nearby = sweep.nearby(piece, &fixed, &all, t).unwrap();
            let nearest = sweep.distance_to_pieces(piece, &fixed, &all, t).unwrap().0;
            let kept = sweep.distance_to_pieces(piece, &fixed, &nearby.pieces, t).unwrap().0;
            assert!((kept - nearest).abs() < 1e-7, "piece {piece} at {t}: {kept} against {nearest}");
            assert!(nearest >= nearby.at_least_mm && kept <= nearby.others_beyond_mm, "piece {piece} at {t}");
            left_out += all.len() - nearby.pieces.len();
        }
    }
    assert!(left_out > 0, "the meshes ruled nothing out");
}

#[test]
fn a_check_against_several_bodies_reads_what_each_pair_reads_alone() {
    let part = backend::build_part(&lever_and_pusher(-21.0, serde_json::json!([]))).unwrap();
    let together = &measure(&part, &[lever_turn(&["base", "stop"])]).unwrap()[0];
    let alone: Vec<MotionMeasure> =
        ["base", "stop"].iter().map(|&name| measure(&part, &[lever_turn(&[name])]).unwrap().remove(0)).collect();
    let nearest =
        alone.iter().filter_map(|m| m.least.as_ref()).min_by(|a, b| a.clearance_mm.total_cmp(&b.clearance_mm)).unwrap();
    let least = together.least.as_ref().unwrap();
    assert_eq!((least.clearance_mm, least.at, least.against.as_str()), (nearest.clearance_mm, nearest.at, nearest.against.as_str()));
    assert_eq!(together.measurements, alone.iter().map(|m| m.measurements).sum::<usize>());
    let proven = alone.iter().map(|m| m.certified_above_mm.unwrap()).fold(f64::INFINITY, f64::min);
    assert_eq!(together.certified_above_mm, Some(proven));
}

/// A long turn is swept in spans side by side, and finds what one sweep
/// of the whole range finds: the least clearance to within the
/// [`LOCATE_MM`] either locates it to, proven for the range, and a hit
/// where one sweep finds a hit.
#[test]
fn a_long_turn_swept_in_spans_finds_what_one_sweep_finds() {
    let measured = |stop_top: f64, against: &str| {
        let part = backend::build_part(&lever_and_pusher(stop_top, serde_json::json!([]))).unwrap();
        let spec = MotionSpec {
            motion: Motion::Turn { axis: [0.0, 0.0, 1.0], at: [-30.0, 0.0, 0.0], degrees: [0.0, -90.0] },
            ..lever_turn(&[against])
        };
        let in_spans = pairs(&part, std::slice::from_ref(&spec), &[]);
        assert_eq!(in_spans.len(), 2, "60 mm from the axis through 90° is 94 mm, two spans of at most 60");
        let whole = [Pair { span: Span::WHOLE, ..in_spans[0] }];
        let fold_of = |units: &[Pair]| {
            let swept = sweep(&part, units, vec![None; units.len()], &vec![None; units.len()], None, &mut HashMap::new());
            match fold(std::slice::from_ref(&spec), &[], units, swept).unwrap() {
                Folded::Measured(mut motions, _) => motions.remove(0),
                Folded::Waiting { .. } => unreachable!(),
            }
        };
        (fold_of(&in_spans), fold_of(&whole))
    };
    let (in_spans, whole) = measured(-21.0, "base");
    let (a, b) = (in_spans.least.unwrap(), whole.least.unwrap());
    assert!((a.clearance_mm - b.clearance_mm).abs() <= LOCATE_MM, "{} against {}", a.clearance_mm, b.clearance_mm);
    assert!(in_spans.certified_above_mm.unwrap() <= a.clearance_mm && whole.certified_above_mm.unwrap() <= b.clearance_mm);
    let (in_spans, whole) = measured(-21.0, "stop");
    assert!(in_spans.deepest.is_some() && whole.deepest.is_some(), "the lever swung past the stop hits it either way");
}

/// The first pair that hits decides its check: what the check reports is
/// that pair's sweep, and nothing of the pairs it names after it.
#[test]
fn the_first_pair_that_hits_decides_its_check() {
    let part = backend::build_part(&lever_and_pusher(-20.0, serde_json::json!([]))).unwrap();
    let decided = &measure(&part, &[lever_turn(&["stop", "base"])]).unwrap()[0];
    let stop = &measure(&part, &[lever_turn(&["stop"])]).unwrap()[0];
    let (hit, alone) = (decided.deepest.as_ref().expect("the lever bites the stop"), stop.deepest.as_ref().unwrap());
    assert_eq!((hit.depth_mm, hit.at, hit.against.as_str()), (alone.depth_mm, alone.at, "stop"));
    assert_eq!(decided.measurements, stop.measurements, "the base is not read");
    assert!(decided.certified_above_mm.is_none());
}

/// A one-joint mechanism is the same sweep as a `turns` check: the lever
/// against the base as a mechanism pair, and as a single-body turn,
/// measure the same least clearance at the same pose.
#[test]
fn a_one_joint_mechanism_measures_what_a_turns_check_does() {
    let doc = lever_and_pusher(-21.0, serde_json::json!([{ "moves": ["stop"], "atLeast": 0.3 }]));
    let part = backend::build_part(&doc).unwrap();
    let turn = MotionSpec {
        body: "lever".into(), frame: None,
        motion: Motion::Turn { axis: [0.0, 0.0, 1.0], at: [-30.0, 0.0, 0.0], degrees: [0.0, SWING] },
        against: vec!["stop".into()],
        reading: MotionReading::Clear { at_least_mm: 0.3 },
    };
    let single = &measure(&part, &[turn]).unwrap()[0];
    let spec = MechanismSpec {
        linkage: doc.mechanism.as_ref().unwrap().resolve().unwrap(),
        checks: vec![MechanismCheck::Moves { pairs: vec![["lever".into(), "stop".into()]], at_least_mm: 0.3 }],
    };
    let as_mechanism = &measure_mechanisms(&part, std::slice::from_ref(&spec)).unwrap()[0];
    let (one, both) = (single.least.as_ref().unwrap(), as_mechanism.least.as_ref().unwrap());
    assert!((one.clearance_mm - both.clearance_mm).abs() < 1e-9, "{} vs {}", one.clearance_mm, both.clearance_mm);
    assert!((one.at / SWING - both.at_drive).abs() < 1e-9);
    assert_eq!(single.certified_above_mm, as_mechanism.certified_above_mm);
    assert_eq!(single.measurements, as_mechanism.measurements);
}
