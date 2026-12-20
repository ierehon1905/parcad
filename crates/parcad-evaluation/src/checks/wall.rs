//! The `wall` check: no wall of the part thinner than a script asks for.

use super::*;

/// A wall is under `min` by what the reply shows: a wall drawn at 2.4 mm is
/// sampled a hair under it, and "2.4 against 2.4, failed" names no fix.
pub(super) fn judge_wall(
    check: &Check,
    wall: &mut dyn FnMut(f64) -> Result<ThicknessResult, String>,
) -> Result<Option<FailedCheck>, String> {
    let min = check.wall.as_ref().expect("wall").min;
    let result = wall(min)?;
    let skip_kind = |kind: ThinKind| match kind {
        // Beside every sharp edge and on every round: never a wall.
        ThinKind::Edge => true,
        ThinKind::Feather => check.ignore.iter().any(|i| i == "feather"),
        ThinKind::Wall => false,
    };
    let tagged = |sample: &ThicknessSample, names: &[String]| {
        sample.tags.iter().chain(&sample.opposite_tags).any(|t| names.contains(t))
    };
    // Bodies printed together are one wall where they bear on each other.
    let carried = |sample: &ThicknessSample| sample.beside.as_ref().is_some_and(|b| b.thickness_mm >= min);
    let counts = |sample: &ThicknessSample| {
        !skip_kind(sample.kind)
            && !carried(sample)
            && !tagged(sample, &check.ignore)
            && (check.on.is_empty() || tagged(sample, &check.on))
            && round_mm(sample.thickness_mm) < min
    };
    let worst = result
        .thin_spots
        .iter()
        .chain(result.min.iter())
        .filter(|s| counts(s))
        .min_by(|a, b| a.thickness_mm.total_cmp(&b.thickness_mm));
    Ok(worst.map(|s| {
        let mut f = FailedCheck::of(check);
        f.measured_mm = Some(round_mm(s.thickness_mm));
        f.at = Some([round_point(s.at), round_point(s.opposite)]);
        f.surface_of = s.tags.first().cloned();
        f.opposite_surface_of = s.opposite_tags.first().cloned();
        f
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::{judged, snapshot};
    use parcad_occt::protocol::Beside;

    /// A wall check reads the sweep at its own threshold, leaves edges out
    /// always, and leaves out what `ignore` and `on` say.
    #[test]
    fn a_wall_check_reads_the_sweep_and_honours_ignore_and_on() {
        let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
            { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 }, "tag": "cups" }
        ], "checks": [
            { "wall": { "min": 1.0 } },
            { "wall": { "min": 1.0 }, "ignore": ["feather"] },
            { "wall": { "min": 1.0 }, "on": ["cups"] },
            { "wall": { "min": 1.0 }, "ignore": ["cups"] }
        ] }))
        .unwrap();
        let sample = |kind: ThinKind, thickness_mm: f64, tag: &str| ThicknessSample {
            thickness_mm,
            at: [1.0, 2.0, 3.0],
            opposite: [1.0, 2.0, 3.5],
            inward: [0.0, 0.0, 1.0],
            tags: vec![tag.to_string()],
            opposite_tags: vec!["floor".to_string()],
            body: None,
            kind,
            wedge_deg: None,
            surface: None,
            opposite_surface: None,
            faces: (0, 1),
            samples: 1,
            extent_mm: None,
            span: None,
            seam: Vec::new(),
            corner: None,
            thread: None,
            beside: None,
        };
        let mut thresholds = Vec::new();
        let mut sweep = |min: f64| {
            thresholds.push(min);
            Ok(ThicknessResult {
                samples: 3,
                discarded: 0,
                min: Some(sample(ThinKind::Feather, 0.0, "cups")),
                below_threshold: 2,
                below_threshold_at_edges: 1,
                thin_spots: vec![
                    sample(ThinKind::Feather, 0.0, "cups"),
                    sample(ThinKind::Wall, 0.5, "lip"),
                    sample(ThinKind::Edge, 0.2, "cups"),
                ],
                spacing_mm: 0.5,
                edges_checked: 1,
                face_pairs_checked: 1,
                surfaces_skipped: Vec::new(),
            })
        };
        let report = judged(&doc, &snapshot(Vec::new()), &mut sweep).unwrap();
        assert_eq!(thresholds, [1.0; 4]);
        let measured: Vec<Option<f64>> = report.failed.iter().map(|f| f.measured_mm).collect();
        // Plain: the feather at 0. Ignoring feathers: the 0.5 wall. On cups:
        // only the feather is on cups. Ignoring cups: the 0.5 wall on lip.
        assert_eq!(measured, [Some(0.0), Some(0.5), Some(0.0), Some(0.5)]);
        assert_eq!(report.failed[0].surface_of.as_deref(), Some("cups"));
        assert_eq!(report.failed[1].check, "wall min 1 ignore feather");
    }

    #[test]
    fn a_wall_drawn_at_its_minimum_passes() {
        let doc = |min: f64| {
            parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } }
            ], "checks": [{ "wall": { "min": min } }] }))
            .unwrap()
        };
        let mut sweep = |_: f64| {
            let at_the_limit = ThicknessSample {
                thickness_mm: 2.399_999_6,
                at: [0.0; 3],
                opposite: [0.0, 0.0, 2.4],
                inward: [0.0, 0.0, 1.0],
                tags: Vec::new(),
                opposite_tags: Vec::new(),
                body: None,
                kind: ThinKind::Wall,
                wedge_deg: None,
                surface: None,
                opposite_surface: None,
                faces: (0, 1),
                samples: 1,
                extent_mm: None,
                span: None,
                seam: Vec::new(),
                corner: None,
                thread: None,
                beside: None,
            };
            Ok(ThicknessResult {
                samples: 1,
                discarded: 0,
                min: Some(at_the_limit.clone()),
                below_threshold: 1,
                below_threshold_at_edges: 0,
                thin_spots: vec![at_the_limit],
                spacing_mm: 0.5,
                edges_checked: 1,
                face_pairs_checked: 1,
                surfaces_skipped: Vec::new(),
            })
        };
        assert_eq!(judged(&doc(2.4), &snapshot(Vec::new()), &mut sweep).unwrap().verdict, "passed");
        let failed = judged(&doc(2.5), &snapshot(Vec::new()), &mut sweep).unwrap();
        assert_eq!(failed.failed[0].measured_mm, Some(2.4));
    }
    /// A colour's point beside a body it is printed with is a wall of both, as
    /// far as that body was measured and no further.
    #[test]
    fn a_wall_two_bodies_of_one_object_share_is_as_thick_as_the_thicker() {
        let judge = |min: f64, beside: Option<f64>| {
            let doc = parcad_core::envelope::parse_doc(serde_json::json!({ "units": "mm", "root": 0, "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } }
            ], "checks": [{ "wall": { "min": min } }] }))
            .unwrap();
            let tip = ThicknessSample {
                thickness_mm: 0.0,
                at: [1.0, 2.0, 3.0],
                opposite: [1.0, 2.0, 3.0],
                inward: [0.0, 0.0, 1.0],
                tags: Vec::new(),
                opposite_tags: Vec::new(),
                body: Some("wing".to_string()),
                kind: ThinKind::Feather,
                wedge_deg: Some(20.0),
                surface: None,
                opposite_surface: None,
                faces: (0, 1),
                samples: 1,
                extent_mm: None,
                span: None,
                seam: Vec::new(),
                corner: None,
                thread: None,
                beside: beside.map(|thickness_mm| Beside { body: "back".to_string(), thickness_mm }),
            };
            let mut sweep = |_: f64| {
                Ok(ThicknessResult {
                    samples: 1,
                    discarded: 0,
                    min: Some(tip.clone()),
                    below_threshold: 1,
                    below_threshold_at_edges: 0,
                    thin_spots: vec![tip.clone()],
                    spacing_mm: 0.5,
                    edges_checked: 1,
                    face_pairs_checked: 1,
                    surfaces_skipped: Vec::new(),
                })
            };
            judged(&doc, &snapshot(Vec::new()), &mut sweep).unwrap().verdict
        };
        assert_eq!(judge(0.8, Some(0.8)), "passed");
        assert_eq!(judge(0.8, Some(0.5)), "failed", "the body beside it is thin too");
        assert_eq!(judge(1.2, Some(0.8)), "failed", "nothing beside it was measured as thick as asked");
        assert_eq!(judge(0.8, None), "failed");
    }
}
