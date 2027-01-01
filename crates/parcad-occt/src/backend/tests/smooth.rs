use super::*;

/// What a person means by a smooth corner, read off the rim of one: a phone's.
/// It starts 1.53 R out, its middle is the middle of fillet(R)'s arc, and its
/// curvature climbs once, holds still and falls once. The G2 check alone passes
/// a section with two humps and a dip between them, as `smooth()` once built.
#[test]
fn a_smooth_corner_is_a_phones() {
    let corner = |recipe: &str| {
        let doc: Doc = serde_json::from_str(&format!(
            r#"{{ "root": 1, "nodes": [
                {{ "op": "cuboid", "size": {{ "x": 40, "y": 30, "z": 10 }} }},
                {{ "op": "fillet", "child": 0, "radius": 4, "selector": "|Z and >X and >Y", "recipe": {{ {recipe} }} }}
            ] }}"#
        ))
        .unwrap();
        let built = build_node(&doc, doc.root, DVec3::ZERO).unwrap();
        // The rim's own points about the corner at (20, 15), by distance along the wall from it.
        let rim = built
            .shape
            .edges()
            .find(|edge| {
                let (from, to) = (edge.start_point(), edge.end_point());
                from.z > 4.9 && to.z > 4.9 && (from.x - to.x).abs() > 0.1 && (from.y - to.y).abs() > 0.1
            })
            .expect("the blend's rim on the top face");
        let from_corner = DVec3::new(20.0, 15.0, 5.0);
        rim.approximation_within(1e-6).map(|p| from_corner - p).collect::<Vec<_>>()
    };
    let start = |rim: &[DVec3]| rim[0].length();
    let depth = |rim: &[DVec3]| rim.iter().map(|p| p.length()).fold(f64::INFINITY, f64::min);

    let arc = corner(r#""continuity": "tangent""#);
    let smooth = corner(r#""continuity": "curvature""#);
    assert!((start(&arc) - 4.0).abs() < 1e-6 && (start(&smooth) - 6.12).abs() < 1e-6, "starts {} and {}", start(&arc), start(&smooth));
    assert!((depth(&arc) - depth(&smooth)).abs() < 1e-3, "middles {} and {}", depth(&arc), depth(&smooth));
    let longer = corner(r#""continuity": "curvature", "reach": 2"#);
    assert!((start(&longer) - 8.0).abs() < 1e-6 && (depth(&arc) - depth(&longer)).abs() < 1e-3);

    // Curvature by how far the heading turns over each of 24 equal stretches.
    let length: f64 = smooth.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let heading_at = |along: f64| {
        let mut left = along * length;
        for w in smooth.windows(2) {
            let step = w[1] - w[0];
            if left <= step.length() {
                return step.y.atan2(step.x);
            }
            left -= step.length();
        }
        let last = smooth[smooth.len() - 1] - smooth[smooth.len() - 2];
        last.y.atan2(last.x)
    };
    let turn: Vec<f64> = (0..24).map(|k| (heading_at((k as f64 + 1.0) / 24.0) - heading_at(k as f64 / 24.0)).abs()).collect();
    let most = turn.iter().cloned().fold(0.0, f64::max);
    assert!(turn[0] < 0.05 * most && turn[23] < 0.05 * most, "it leaves the wall at once: {turn:.3?}");
    assert!(turn[9..15].iter().all(|t| *t > 0.97 * most), "no arc in the middle: {turn:.3?}");
    assert!((most * 24.0 / length * 4.0 - 1.074).abs() < 0.02, "the phone's arc bends 1.074/R, this {:.3}", most * 24.0 / length * 4.0);

    // Where the pieces of an iOS corner of radius 1 meet, and its middle.
    for [x, y] in [[0.66993, 0.06550], [0.63149, 0.07491], [0.29151, 0.29151], [0.07491, 0.63149], [0.06550, 0.66993]] {
        let phone = DVec3::new(4.0 * x, 4.0 * y, 0.0);
        let gap = smooth.iter().map(|p| p.distance(phone)).fold(f64::INFINITY, f64::min);
        assert!(gap < 0.03, "{gap:.4} mm from the phone's corner at {phone}");
    }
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
