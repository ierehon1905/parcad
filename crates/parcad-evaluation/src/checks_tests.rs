use super::*;
use crate::{BodyReport, StandsOn};

pub(crate) fn snapshot(between: Vec<BodyFit>) -> EvaluationSnapshot {
    EvaluationSnapshot {
        verdicts: crate::Verdicts::default(),
        units: "mm".into(),
        kind: "solid",
        size: [40.0, 40.0, 25.0],
        bounds_min: [0.0; 3],
        bounds_max: [40.0, 40.0, 25.0],
        volume_mm3: Some(1000.0),
        area_mm2: 600.0,
        centroid: [0.0; 3],
        volume_note: None,
        surface: None,
        faces: Some(12),
        topological_edges: Some(24),
        triangles: 24,
        resolution_mm: 0.01,
        deviation_mm: None,
        curve_bound_mm: None,
        curve_bound: None,
        loft_wall_mm: None,
        facet_sag_mm: None,
        thickened_mm: None,
        offset_mm: None,
        patch_gap_mm: None,
        curvature_jump_per_mm: None,
        watertight: Some(true),
        non_manifold_edges: Some(0),
        bodies: 2,
        voids: 0,
        named_bodies: Vec::<BodyReport>::new(),
        between_bodies: between,
        mechanism: None,
        stands_on: Some(StandsOn { z_mm: 0.0, area_mm2: 1600.0, patches: 1, footprint_fraction: 1.0, tolerance_mm: 0.01 }),
        prints_on: Vec::new(),
        print_layout: None,
        tags: Vec::new(),
        tag_extents: Vec::new(),
        unlocated_tags: Vec::new(),
        anchors: Vec::new(),
        anchors_unmeasured: 0,
        holes: Vec::new(),
        holes_note: None,
        openings: Vec::new(),
        loosest: Vec::new(),
        collisions: Vec::new(),
        materials: 0,
        printed_apart: None,
        treatments: Vec::new(),
        uneven_finish: Vec::new(),
        unused_nodes: 0,
        notes: None,
        backend: "brep".into(),
        kernel_ms: 0,
        reused_build: false,
        views: Vec::new(),
    }
}

fn doc(checks: serde_json::Value) -> Doc {
    parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 2, "checks": checks, "nodes": [
        { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
        { "op": "cuboid", "size": { "x": 5, "y": 5, "z": 5 } },
        { "op": "bodies", "bodies": [{ "name": "top", "child": 0 }, { "name": "stacks", "child": 1 }] }
    ] }))
    .unwrap()
}

fn no_wall(_: f64) -> Result<ThicknessResult, String> {
    panic!("no wall check here")
}

/// Judged with a wall sweep and no holes to find.
pub(super) fn judged(
    doc: &Doc,
    snapshot: &EvaluationSnapshot,
    wall: &mut dyn FnMut(f64) -> Result<ThicknessResult, String>,
) -> Result<ChecksReport, String> {
    judge(doc, snapshot, Measures { wall, holes: &mut || panic!("no holes check here"), moving: &mut |_, _| panic!("no motion check here") })
        .and_then(Judged::done)
}

/// The B2 failure: a clearance of 0.13 against an atLeast of 0.2 is named
/// with its measurement, its points and the author's reason, and every
/// other check passes.
#[test]
fn a_failed_clearance_is_named_measured_and_located() {
    let doc = doc(serde_json::json!([
        { "clear": ["top", "stacks"], "atLeast": 0.2, "why": "coins must not bind on the plate" },
        { "size": { "max": [115, 65, 30] } },
        { "standsOn": { "atLeast": 0.3 } },
        { "bodies": 2 },
        { "watertight": true }
    ]));
    let snapshot = snapshot(vec![BodyFit {
        a: "top".into(),
        b: "stacks".into(),
        verdict: "clear".into(),
        interference_mm3: 0.0,
        clearance_mm: Some(0.13),
        closest_mm: Some([[25.95, 21.675, 12.32], [25.95, 21.675, 12.19]]),
        depth_mm: None,
        deepest_mm: None,
        contact_mm2: None,
        contact_patches: None,
        contact_center_mm: None,
        gap_mm: None,
        gap_at_mm: None,
        loosest_mm: None,
        loosest_at_mm: None,
        is_uncut: false,
        clearance_at_least_mm: None,
        press_fit: None,
    }]);
    let report = judged(&doc, &snapshot, &mut no_wall).unwrap();
    assert_eq!(report.verdict, "failed");
    assert_eq!(report.passed, 4);
    assert_eq!(report.failed.len(), 1);
    let f = &report.failed[0];
    assert_eq!(f.check, "clear top↔stacks atLeast 0.2");
    assert_eq!(f.measured_mm, Some(0.13));
    assert_eq!(f.at.unwrap()[0], [25.95, 21.675, 12.32]);
    assert_eq!(f.why.as_deref(), Some("coins must not bind on the plate"));
    assert_eq!(f.sentence(), "clear top↔stacks atLeast 0.2 measured 0.13 mm (coins must not bind on the plate)");
    // The verdict is the first thing in the reply's text.
    let mut with = snapshot;
    with.verdicts.checks = Some(report);
    let text = serde_json::to_string(&with).unwrap();
    assert!(text.starts_with("{\"checks\":{\"verdict\":\"failed\",\"passed\":4,\"failed\":[{\"check\":\"clear top↔stacks atLeast 0.2\",\"measured_mm\":0.13"), "{text}");
}

#[test]
fn a_part_whose_checks_hold_says_so_in_four_words() {
    let doc = doc(serde_json::json!([
        { "interferes": ["top", "stacks"], "atLeast": 1, "why": "the catch must bite" },
        { "touching": ["stacks", "top"] }
    ]));
    let bite = snapshot(vec![BodyFit {
        a: "top".into(),
        b: "stacks".into(),
        verdict: "interfering".into(),
        interference_mm3: 1.23,
        clearance_mm: None,
        closest_mm: None,
        depth_mm: Some(0.08),
        deepest_mm: Some([25.95, 21.675, 12.3]),
        contact_mm2: None,
        contact_patches: None,
        contact_center_mm: None,
        gap_mm: None,
        gap_at_mm: None,
        loosest_mm: None,
        loosest_at_mm: None,
        is_uncut: false,
        clearance_at_least_mm: None,
        press_fit: None,
    }]);
    let report = judged(&doc, &bite, &mut no_wall).unwrap();
    assert_eq!(report.verdict, "failed");
    assert_eq!(report.passed, 1);
    assert_eq!(report.failed[0].check, "touching stacks↔top");
    assert_eq!(report.failed[0].measured, Some(serde_json::json!("interfering")));
    assert_eq!(report.failed[0].measured_mm3, Some(1.23));
    let text = serde_json::to_string(&ChecksReport { verdict: "passed", passed: 5, failed: Vec::new(), motions: Vec::new(), mechanism: Vec::new() }).unwrap();
    assert_eq!(text, "{\"verdict\":\"passed\",\"passed\":5}");
}

/// The two quantities a verdict leaves out, asserted: a volume large
/// enough with a bite too shallow fails on the depth, and a touch over
/// too little surface fails on the area. docs/COIN_HOLDER_REVIEW.md §2.3.
#[test]
fn a_depth_and_a_contact_are_judged_on_their_own_numbers() {
    let graze = snapshot(vec![BodyFit {
        a: "coin".into(),
        b: "arm".into(),
        verdict: "interfering".into(),
        interference_mm3: 0.002,
        clearance_mm: None,
        closest_mm: None,
        depth_mm: Some(0.002),
        deepest_mm: Some([25.0, 0.0, 3.0]),
        contact_mm2: None,
        contact_patches: None,
        contact_center_mm: None,
        gap_mm: None,
        gap_at_mm: None,
        loosest_mm: None,
        loosest_at_mm: None,
        is_uncut: false,
        clearance_at_least_mm: None,
        press_fit: None,
    }]);
    let catch = doc(serde_json::json!([
        { "interferes": ["coin", "arm"], "deeperThan": 0.3, "why": "the arm must block the coin" }
    ]));
    let report = judged(&catch, &graze, &mut no_wall).unwrap();
    assert_eq!(report.verdict, "failed");
    assert_eq!(report.failed[0].measured_mm, Some(0.002));
    assert!(report.failed[0].sentence().contains("measured 0.002 mm ("), "{}", report.failed[0].sentence());
    // The same pair passes the check that only asks for an overlap.
    let any = doc(serde_json::json!([{ "interferes": ["coin", "arm"] }]));
    assert_eq!(judged(&any, &graze, &mut no_wall).unwrap().verdict, "passed");

    let corner = snapshot(vec![BodyFit {
        a: "coin".into(),
        b: "arm".into(),
        verdict: "touching".into(),
        interference_mm3: 0.0,
        clearance_mm: Some(0.0),
        closest_mm: Some([[45.0, 0.0, 12.32], [45.0, 0.0, 12.32]]),
        depth_mm: None,
        deepest_mm: None,
        contact_mm2: Some(0.0),
        contact_patches: Some(0),
        contact_center_mm: Some([45.0, 0.0, 12.32]),
        gap_mm: None,
        gap_at_mm: None,
        loosest_mm: None,
        loosest_at_mm: None,
        is_uncut: false,
        clearance_at_least_mm: None,
        press_fit: None,
    }]);
    let seat = doc(serde_json::json!([{ "touching": ["coin", "arm"], "contactAtLeast": 500 }]));
    let report = judged(&seat, &corner, &mut no_wall).unwrap();
    assert_eq!(report.verdict, "failed");
    assert_eq!(report.failed[0].measured_mm2, Some(0.0));
    assert_eq!(report.failed[0].measured, Some(serde_json::json!("touching over 0 mm² in 0 patch(es)")));
}

/// A lid seated on its box touches it whether its lip is 0.3 mm from the
/// wall or 2: the gap beside the contact is what a seated fit is held to.
#[test]
fn a_seated_fit_is_judged_on_the_gap_beside_its_contact() {
    let seated = |gap_mm: Option<f64>| {
        snapshot(vec![BodyFit {
            a: "base".into(),
            b: "lid".into(),
            verdict: "touching".into(),
            interference_mm3: 0.0,
            clearance_mm: Some(0.0),
            closest_mm: Some([[-30.0, -20.0, 20.0], [-30.0, -20.0, 20.0]]),
            depth_mm: None,
            deepest_mm: None,
            contact_mm2: Some(384.0),
            contact_patches: Some(1),
            contact_center_mm: Some([0.0, 0.0, 20.0]),
            gap_mm,
            gap_at_mm: gap_mm.map(|gap| [[28.0, 0.0, 18.0], [28.0 - gap, 0.0, 18.0]]),
            loosest_mm: None,
            loosest_at_mm: None,
            is_uncut: false,
            clearance_at_least_mm: None,
            press_fit: None,
        }])
    };
    let fit = doc(serde_json::json!([
        { "touching": ["lid", "base"], "contactAtLeast": 380, "gapAtLeast": 0.2, "gapAtMost": 0.5 }
    ]));
    assert_eq!(judged(&fit, &seated(Some(0.3)), &mut no_wall).unwrap().verdict, "passed");

    let loose = judged(&fit, &seated(Some(2.0)), &mut no_wall).unwrap();
    assert_eq!(loose.verdict, "failed");
    assert_eq!(loose.failed[0].measured_mm, Some(2.0));
    assert_eq!(loose.failed[0].measured, Some(serde_json::json!("touching, 2 mm apart beside the contact")));
    assert_eq!(loose.failed[0].at, Some([[28.0, 0.0, 18.0], [26.0, 0.0, 18.0]]));

    let none = judged(&fit, &seated(None), &mut no_wall).unwrap();
    assert_eq!(none.verdict, "failed");
    assert!(none.failed[0].measured.as_ref().unwrap().as_str().unwrap().contains("no gap was found beside the contact"));

    // With no gap asked, a seat with none beside it still holds.
    let seat = doc(serde_json::json!([{ "touching": ["lid", "base"], "contactAtLeast": 380 }]));
    assert_eq!(judged(&seat, &seated(None), &mut no_wall).unwrap().verdict, "passed");
}

/// A keyway of any width clears a key, and the least gap alone says so.
#[test]
fn the_widest_gap_fails_a_hole_that_is_not_the_shape_of_its_shaft() {
    let standing = |loosest_mm: Option<f64>| {
        let bodies: BodyFit = (&parcad_occt::BodyFit::bounded("top", "stacks", 0.0)).into();
        snapshot(vec![BodyFit {
            verdict: "clear".into(),
            clearance_mm: Some(0.1),
            loosest_mm,
            loosest_at_mm: loosest_mm.map(|_| [[3.0, 5.81, 0.0], [1.5, 5.81, 0.0]]),
            is_uncut: false,
            ..bodies
        }])
    };
    let fit = doc(serde_json::json!([{ "clear": ["top", "stacks"], "atLeast": 0.05, "atMost": 0.2 }]));
    assert_eq!(judged(&fit, &standing(Some(0.201)), &mut no_wall).unwrap().verdict, "passed");
    let wide = judged(&fit, &standing(Some(1.5)), &mut no_wall).unwrap();
    assert_eq!(wide.verdict, "failed");
    assert_eq!(wide.failed[0].check, "clear top↔stacks atLeast 0.05 atMost 0.2");
    assert_eq!(wide.failed[0].measured_mm, Some(1.5));
    let said = |judged: &ChecksReport| judged.failed[0].measured.as_ref().unwrap().as_str().unwrap().to_owned();
    assert!(said(&wide).starts_with("the gap is 1.5 mm wide at (3, 5.81, 0) on the hole's wall"), "{}", said(&wide));
    let beside = judged(&fit, &standing(None), &mut no_wall).unwrap();
    assert!(said(&beside).contains("neither top nor stacks stands in a hole or pocket of the other"), "{}", said(&beside));
}

/// The bench's plate, misread: one Ø12 hole where four Ø6 were asked, and
/// a notch on the 50 mm edge. Each check says what differs in words and
/// lists what the part has; the size, which the misread kept, holds.
#[test]
fn a_request_written_as_checks_fails_on_the_misread_and_says_what_is_there() {
    let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
        { "op": "cuboid", "size": { "x": 80, "y": 50, "z": 6 }, "tag": "notch" }
    ], "checks": [
        { "size": { "is": [40, 40, 25] } },
        { "size": { "is": [80, 50, 6] } },
        { "holes": { "diameter": 6, "through": true, "at": [[-30, -15], [30, -15], [-30, 15], [30, 15]] } },
        { "holes": { "diameter": 12 } },
        { "feature": { "tag": "notch", "size": [10, 8, 6], "center": [0, 21, 0] } }
    ] }))
    .unwrap();
    let mut snap = snapshot(Vec::new());
    snap.tag_extents.push(crate::TagExtent {
        tag: "notch".into(),
        bounds_min: [32.0, -5.0, -3.0],
        bounds_max: [40.0, 5.0, 3.0],
        size: [8.0, 10.0, 6.0],
        center: [36.0, 0.0, 0.0],
        faces: 3,
        nodes: 1,
    });
    let twelve = HoleMeasure {
        diameter_mm: 12.0,
        axis: [0.0, 0.0, 1.0],
        center: [0.0, 0.0, 0.0],
        length_mm: 6.0,
        through: Some(true),
        body: None,
    };
    let mut asked = 0;
    let mut holes = || {
        asked += 1;
        Ok(vec![twelve.clone()])
    };
    let report = judge(&doc, &snap, Measures { wall: &mut no_wall, holes: &mut holes, moving: &mut |_, _| panic!("no motion check here") }).and_then(Judged::done).unwrap();
    assert_eq!(asked, 1, "two holes checks, one measurement");
    let failed: Vec<(&str, Option<&str>)> =
        report.failed.iter().map(|f| (f.check.as_str(), f.mismatch.as_deref())).collect();
    assert_eq!(
        failed,
        [
            ("size is 80×50×6", Some("x is 40, not 80; y is 40, not 50; z is 25, not 6")),
            (
                "holes Ø6 ×4 through along z at (-30, -15) (30, -15) (-30, 15) (30, 15)",
                Some("0 Ø6 holes along z, not 4; none at (-30, -15); none at (30, -15); none at (-30, 15); none at (30, 15)")
            ),
            ("feature notch size 10×8×6 center (0, 21, 0)", Some("size is 8×10×6, not 10×8×6; center is (36, 0, 0), not (0, 21, 0)")),
        ]
    );
    assert_eq!(report.passed, 2);
    assert_eq!(
        report.failed[1].measured,
        Some(serde_json::json!([{ "diameter": 12.0, "along": "z", "at": [0.0, 0.0], "through": true, "length_mm": 6.0 }]))
    );
    assert_eq!(
        report.failed[1].sentence(),
        "holes Ø6 ×4 through along z at (-30, -15) (30, -15) (-30, 15) (30, 15) measured 0 Ø6 holes along z, not 4; \
         none at (-30, -15); none at (30, -15); none at (-30, 15); none at (30, 15)"
    );
}

/// A hole of the right size in the right place that stops short fails on
/// through alone, and one along another axis is not counted along z.
#[test]
fn a_blind_hole_fails_a_through_check_and_an_axis_is_its_own() {
    let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
        { "op": "cuboid", "size": { "x": 80, "y": 50, "z": 6 } }
    ], "checks": [
        { "holes": { "diameter": 6, "count": 1, "through": true } },
        { "holes": { "diameter": 6, "count": 1, "axis": "x", "at": [[0, 0]] } }
    ] }))
    .unwrap();
    let hole = |axis: [f64; 3], through| HoleMeasure {
        diameter_mm: 6.0,
        axis,
        center: [10.0, 5.0, 1.5],
        length_mm: 3.0,
        through: Some(through),
        body: None,
    };
    let mut holes = || Ok(vec![hole([0.0, 0.0, 1.0], false), hole([1.0, 0.0, 0.0], true)]);
    let report = judge(&doc, &snapshot(Vec::new()), Measures { wall: &mut no_wall, holes: &mut holes, moving: &mut |_, _| panic!("no motion check here") }).and_then(Judged::done).unwrap();
    let mismatches: Vec<Option<&str>> = report.failed.iter().map(|f| f.mismatch.as_deref()).collect();
    assert_eq!(mismatches, [Some("the one at (10, 5) is blind"), Some("none at (0, 0)")]);
}

/// A hole that is not round is counted by its two widths, and a diameter
/// asked of one names the check that reads it.
#[test]
fn a_hole_that_is_not_round_is_checked_by_its_two_widths() {
    let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
        { "op": "cylinder", "r": 20, "h": 18 }
    ], "checks": [
        { "holes": { "across": [6, 5.5], "count": 1, "through": true, "at": [[0, 0]] } },
        { "holes": { "diameter": 6 } }
    ] }))
    .unwrap();
    let bore = |across_mm: [f64; 2], center| OpeningMeasure {
        body: None,
        across_mm,
        bar_mm: across_mm[0],
        round: false,
        axis: [0.0, 0.0, 1.0],
        center,
        depth_mm: 18.0,
        through: true,
        tags: Vec::new(),
        faces: Vec::new(),
        holds: Vec::new(),
    };
    let judged = |opening: OpeningMeasure| {
        let mut snap = snapshot(Vec::new());
        snap.openings = vec![opening];
        judge(&doc, &snap, Measures { wall: &mut no_wall, holes: &mut || Ok(Vec::new()), moving: &mut |_, _| panic!("no motion check here") })
            .and_then(Judged::done)
            .unwrap()
    };
    let right = judged(bore([5.5, 6.0], [0.0, 0.0, 9.0]));
    assert_eq!(right.failed.len(), 1);
    let round = &right.failed[0];
    assert_eq!(
        round.mismatch.as_deref(),
        Some(
            "no Ø6 hole along z; a hole that is not round is checked by its two widths, the ones asked for: \
             { holes: { across: [least width, the width square to it] } }"
        )
    );
    assert_eq!(
        round.measured,
        Some(serde_json::json!([{ "across": [5.5, 6.0], "along": "z", "at": [0.0, 0.0], "through": true, "length_mm": 18.0 }]))
    );
    let slit = judged(bore([0.4998, 3.3166], [0.0, 2.75, 9.0]));
    assert_eq!(slit.failed[0].mismatch.as_deref(), Some("0 holes 6×5.5 across along z, not 1; none at (0, 0)"));
}

/// Two bores of one width, one with ribs in it, are told apart by the bar
/// that goes in; and a round hole through a ball, with no circular rim, is
/// still a Ø10 hole.
#[test]
fn a_hole_is_checked_by_the_bar_that_goes_in() {
    let bore = |bar_mm: f64, x: f64| OpeningMeasure {
        body: None,
        across_mm: [10.0, 10.0],
        bar_mm,
        round: true,
        axis: [0.0, 0.0, 1.0],
        center: [x, 0.0, 9.0],
        depth_mm: 18.0,
        through: true,
        tags: Vec::new(),
        faces: Vec::new(),
        holds: Vec::new(),
    };
    let judged = |holes: serde_json::Value| {
        let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 }
        ], "checks": [{ "holes": holes }] }))
        .unwrap();
        let mut snap = snapshot(Vec::new());
        snap.openings = vec![bore(9.8, 0.0), bore(10.0, 20.0)];
        judge(&doc, &snap, Measures { wall: &mut no_wall, holes: &mut || Ok(Vec::new()), moving: &mut |_, _| panic!("no motion check here") })
            .and_then(Judged::done)
            .unwrap()
            .failed
            .into_iter()
            .next()
            .map(|f| (f.mismatch.unwrap(), f.measured.unwrap()))
    };
    let (_, listed) = judged(serde_json::json!({ "diameter": 12 })).unwrap();
    let hole = |x: f64| serde_json::json!({ "diameter": 10.0, "along": "z", "at": [x, 0.0], "through": true, "length_mm": 18.0 });
    let mut ribbed = hole(0.0);
    ribbed["bar"] = serde_json::json!(9.8);
    assert_eq!(listed, serde_json::json!([ribbed, hole(20.0)]), "a hole with no circular rim is still listed");
    let judged = |holes| judged(holes).map(|(mismatch, _)| mismatch);
    assert_eq!(judged(serde_json::json!({ "diameter": 10, "count": 2, "through": true })), None);
    assert_eq!(judged(serde_json::json!({ "diameter": 10, "bar": 9.8, "count": 1, "at": [[0, 0]] })), None);
    assert_eq!(
        judged(serde_json::json!({ "diameter": 10, "bar": 9.8, "at": [[20, 0]] })).as_deref(),
        Some("none at (20, 0); the one at (20, 0) lets a Ø10 bar in")
    );
    assert_eq!(
        judged(serde_json::json!({ "diameter": 10, "bar": 9.5 })).as_deref(),
        Some("no Ø10 hole letting a Ø9.5 bar in along z; the one at (0, 0) lets a Ø9.8 bar in; the one at (20, 0) lets a Ø10 bar in")
    );
}

/// Both lugs of a clevis are one square hole, as two rims are one round one;
/// a hole on the same line in another body is another hole.
#[test]
fn a_hole_through_two_walls_of_a_body_is_one_and_through_two_bodies_is_two() {
    let lug = |body: &str, x: f64, through: bool| OpeningMeasure {
        body: Some(body.into()),
        across_mm: [6.0, 6.0],
        bar_mm: 6.0,
        round: false,
        axis: [1.0, 0.0, 0.0],
        center: [x, 0.0, 9.0],
        depth_mm: 4.0,
        through,
        tags: Vec::new(),
        faces: Vec::new(),
        holds: Vec::new(),
    };
    let judged = |holes: serde_json::Value, openings: Vec<OpeningMeasure>| {
        let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
            { "op": "cylinder", "r": 20, "h": 18 }
        ], "checks": [{ "holes": holes }] }))
        .unwrap();
        let mut snap = snapshot(Vec::new());
        snap.openings = openings;
        judge(&doc, &snap, Measures { wall: &mut no_wall, holes: &mut || Ok(Vec::new()), moving: &mut |_, _| panic!("no motion check here") })
            .and_then(Judged::done)
            .unwrap()
            .failed
            .into_iter()
            .next()
            .and_then(|f| f.mismatch)
    };
    let one = serde_json::json!({ "across": [6, 6], "axis": "x", "count": 1, "through": true });
    assert_eq!(judged(one.clone(), vec![lug("fork", -13.0, true), lug("fork", 13.0, true)]), None);
    assert_eq!(judged(one.clone(), vec![lug("fork", -13.0, true), lug("fork", 13.0, false)]).as_deref(), Some("the one at (0, 9) is blind"));
    assert_eq!(judged(one, vec![lug("fork", -13.0, true), lug("link", 13.0, true)]).as_deref(), Some("2 holes 6×6 across along x, not 1"));
    let pockets = serde_json::json!({ "across": [6, 6], "axis": "x", "count": 2, "through": false });
    assert_eq!(judged(pockets, vec![lug("fork", -13.0, false), lug("fork", 13.0, false)]), None, "one drill stops once");
    let with_bar = serde_json::json!({ "across": [6, 6], "bar": 6, "axis": "x", "count": 2 });
    assert_eq!(judged(with_bar, vec![lug("fork", -13.0, true), lug("link", 13.0, true)]), None);
}

/// The key-hook mechanism's checks against what a sweep measured: the
/// pairs the kernel is asked for, the sentences a failure is written in,
/// the poses a viewer jumps to, and a budget that ran out judged
/// uncertified rather than passed.
#[test]
fn a_mechanism_check_is_judged_on_its_worst_pair_at_its_drive_value() {
    use parcad_occt::protocol::{PairClearance, PairInterference};
    let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 3, "nodes": [
        { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
        { "op": "cuboid", "size": { "x": 5, "y": 5, "z": 5 } },
        { "op": "cuboid", "size": { "x": 2, "y": 2, "z": 2 } },
        { "op": "bodies", "bodies": [{ "name": "box", "child": 0 }, { "name": "lever", "child": 1 }, { "name": "pusher", "child": 2 }] }
    ], "mechanism": { "joints": [
        { "body": "lever", "turns": { "about": "y", "at": [-30, 0, 42] }, "knots": [[0, 0], [1, -18]] },
        { "body": "pusher", "slides": { "along": "x" }, "knots": [[0, 0], [1, 12]] }
    ] }, "checks": [
        { "moves": "all", "atLeast": 0.3 },
        { "pushes": ["lever", "pusher"], "within": 0.15, "why": "the lever must drive the pusher" },
        { "moves": ["lever"], "atLeast": 1 },
        { "moves": ["pusher"], "atLeast": 0.3 },
        { "pushes": ["lever", "pusher"], "within": 0.5 }
    ] }))
    .unwrap();
    let pair = |a: &str, b: &str, clearance_mm: f64, at_drive: f64| PairClearance {
        a: a.into(),
        b: b.into(),
        clearance_mm,
        at_drive,
        closest_mm: [[1.0, 2.0, 3.0], [1.0, 2.0, 3.5]],
    };
    let mut asked = Vec::new();
    let mut moving = |_: &[MotionSpec], spec: Option<&MechanismSpec>| {
        asked = spec.expect("the part declares a mechanism").checks.clone();
        let mechanism = vec![
            MechanismMeasure { least: Some(pair("box", "lever", 0.5214, 1.0)), certified_above_mm: Some(0.48), measurements: 812, ..Default::default() },
            MechanismMeasure { widest_gap: Some(pair("lever", "pusher", 0.4, 0.62)), measurements: 40, ..Default::default() },
            MechanismMeasure { least: Some(pair("box", "lever", 0.5214, 1.0)), certified_above_mm: Some(0.48), measurements: 812, ..Default::default() },
            MechanismMeasure {
                least: Some(pair("box", "pusher", 0.31, 0.5)),
                uncertified: Some("between drive 0.5 and drive 0.75 pusher is 0.31 mm from box at the middle and may come nearer in between".into()),
                measurements: 400_000,
                ..Default::default()
            },
            MechanismMeasure {
                deepest: Some(PairInterference { a: "lever".into(), b: "pusher".into(), depth_mm: 0.62, at_drive: 0.4, deepest_mm: [3.0, 0.0, 1.0] }),
                measurements: 90,
                ..Default::default()
            },
        ];
        Ok(Moved::Measured { motions: Vec::new(), mechanism })
    };
    let report = judge(&doc, &snapshot(Vec::new()), Measures { wall: &mut no_wall, holes: &mut || panic!("no holes check here"), moving: &mut moving })
        .and_then(Judged::done)
        .unwrap();
    assert_eq!(asked.len(), 5);
    assert_eq!(asked[0], MechanismCheck::Moves { pairs: vec![["box".into(), "lever".into()], ["box".into(), "pusher".into()]], at_least_mm: 0.3 });
    assert_eq!(asked[1], MechanismCheck::Pushes { pair: ["lever".into(), "pusher".into()], within_mm: 0.15 });
    assert_eq!(asked[2], MechanismCheck::Moves { pairs: vec![["box".into(), "lever".into()]], at_least_mm: 1.0 });
    assert_eq!(report.verdict, "failed");
    assert_eq!(report.passed, 1);
    let verdicts: Vec<(&str, &str)> = report.mechanism.iter().map(|m| (m.kind, m.verdict)).collect();
    assert_eq!(verdicts, [("moves", "passed"), ("pushes", "failed"), ("moves", "failed"), ("moves", "uncertified"), ("pushes", "failed")]);
    let mismatches: Vec<Option<&str>> = report.failed.iter().map(|f| f.mismatch.as_deref()).collect();
    assert_eq!(
        mismatches,
        [
            Some("lever and pusher open 0.4 mm apart at drive 0.62, past 0.15"),
            Some("box and lever come within 0.521 mm at drive 1, under 1"),
            Some("between drive 0.5 and drive 0.75 pusher is 0.31 mm from box at the middle and may come nearer in between"),
            Some("lever bites 0.62 mm into pusher at drive 0.4, past 0.5"),
        ]
    );
    assert_eq!(
        report.failed[0].sentence(),
        "pushes lever↔pusher within 0.15 measured lever and pusher open 0.4 mm apart at drive 0.62, past 0.15 (the lever must drive the pusher)"
    );
    assert_eq!(report.failed[0].measured_mm, Some(0.4));
    assert_eq!(report.failed[3].measured_mm, Some(0.62));
    assert_eq!(report.failed[3].at, Some([[3.0, 0.0, 1.0]; 2]));
    let passed = &report.mechanism[0];
    assert_eq!(passed.check, "moves all atLeast 0.3");
    assert_eq!((passed.a.as_deref(), passed.b.as_deref(), passed.at_drive), (Some("box"), Some("lever"), Some(1.0)));
    assert_eq!(passed.least_clearance_mm, Some(0.521));
    assert_eq!(passed.certified_above_mm, Some(0.48));
    // Every moving body's pose at that drive value, the lever's a turn of
    // -18° about y through its pin, the pusher's 12 mm along x.
    assert_eq!(passed.poses.keys().collect::<Vec<_>>(), ["lever", "pusher"]);
    let pusher = passed.poses["pusher"];
    assert_eq!(pusher[3], 12.0);
    let lever = passed.poses["lever"];
    assert!((lever[0] - 18f64.to_radians().cos()).abs() < 1e-12 && (lever[2] - (-18f64).to_radians().sin()).abs() < 1e-12, "{lever:?}");
    let uncertified = &report.mechanism[3];
    assert_eq!(uncertified.verdict, "uncertified");
    assert_eq!(uncertified.at_drive, Some(0.5));
    assert!(uncertified.uncertified.is_some() && uncertified.certified_above_mm.is_none());
    let text = serde_json::to_string(&report.mechanism[1]).unwrap();
    assert!(text.starts_with("{\"check\":\"pushes lever↔pusher within 0.15\",\"verdict\":\"failed\",\"kind\":\"pushes\",\"a\":\"lever\",\"b\":\"pusher\",\"widest_gap_mm\":0.4,\"at_drive\":0.62,"), "{text}");

    // The resolved mechanism a viewer plays, checked or not.
    let path = MechanismPath::from(&doc.mechanism.as_ref().unwrap().resolve().unwrap());
    let text = serde_json::to_string(&path).unwrap();
    assert_eq!(
        text,
        "{\"drive\":[0.0,1.0],\"joints\":[{\"body\":\"lever\",\"kind\":\"turn\",\"axis\":[0.0,1.0,0.0],\"at\":[-30.0,0.0,42.0],\"knots\":[[0.0,0.0],[1.0,-18.0]]},\
         {\"body\":\"pusher\",\"kind\":\"slide\",\"axis\":[1.0,0.0,0.0],\"knots\":[[0.0,0.0],[1.0,12.0]]}]}"
    );
}
