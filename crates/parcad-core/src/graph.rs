//! The intent graph: what the user *asked for*, independent of any geometry kernel.
//!
//! Nothing in this module knows how a shape is actually computed. A script builds
//! one of these, and a kernel (the `parcad-occt` crate) turns it into geometry.
//! That separation is what let the exact B-rep kernel land, and later become
//! the only one, without invalidating a single script.

use crate::frame_ref::{
    blank_frame_refs_in_json, edge_selector_referenced_nodes, face_selector_referenced_nodes,
    vertex_selector_referenced_nodes, FrameRef, PlacementAnchor,
};
use crate::section::{self, BSpline, Section, SectionEntry};
use crate::selectors::{AxisDirection, EdgeExpectation, EdgeSelector, FaceTarget, VertexSelector};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// Index into [`Doc::nodes`].
pub type NodeId = usize;

/// How the fillet surface meets its neighbouring faces.
///
/// This is deliberately separate from edge selection and corner handling. A
/// future vertex/corner fillet can use the same continuity contract without
/// pretending that a vertex is an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilletContinuity {
    /// Tangent (G1) continuity: the rolling ball's circle.
    Tangent,
    /// Curvature (G2) continuity: see [`FilletRecipe::reach`].
    Curvature,
}

impl Default for FilletContinuity {
    fn default() -> Self {
        Self::Tangent
    }
}

/// How a fillet resolves the corner where several selected edges meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilletCorner {
    /// Extend spherical rolling-ball patches through the corner.
    RollingBall,
    /// Trim the adjacent fillets back from the corner by an explicit setback.
    ///
    /// The distance parameter for this mode will be added with the first exact
    /// implementation; accepting it now would be a misleading no-op.
    Setback,
}

impl Default for FilletCorner {
    fn default() -> Self {
        Self::RollingBall
    }
}

/// The geometric recipe for a constant-radius edge fillet.
///
/// Target selection belongs to the feature's target kind (an edge set today;
/// corner vertices and full-round face sets later). Keeping this recipe
/// independent makes those additions additive rather than variants of an edge
/// selector.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilletRecipe {
    #[serde(default)]
    pub continuity: FilletContinuity,
    #[serde(default)]
    pub corner: FilletCorner,
    /// How many times further from the edge than a fillet of the same radius a
    /// curvature-continuous blend starts. Absent is [`FilletRecipe::REACH`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<f64>,
}

impl FilletRecipe {
    /// Where a phone's corner starts, and room enough to ease in, run along an arc
    /// and ease out (docs/ARCHITECTURE.md, "Edge treatments are a feature family").
    pub const REACH: f64 = 1.53;
    /// Below the first the curvature overshoots and sags between its eases, two
    /// bands in a reflection; past the second the eases leave little arc between them.
    pub const REACHES: std::ops::RangeInclusive<f64> = 1.25..=2.0;

    pub fn is_default(recipe: &Self) -> bool {
        *recipe == Self::default()
    }
}

/// The geometry that an edge treatment changes.
///
/// This enum is untagged so selected-edge JSON stays source-compatible: its
/// `selector` and `expect` fields remain directly on the feature node. A
/// vertex/corner target and a full-round face-set target can therefore become
/// new variants without reinterpreting an edge selector as some other entity.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum EdgeTarget {
    /// A selected set of B-rep edges, optionally guarded by its cardinality.
    Edges {
        selector: EdgeSelector,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect: Option<EdgeExpectation>,
    },
    /// A selected set of B-rep vertices, expanded to their incident edges.
    ///
    /// This asks for a corner treatment without pretending OCCT's 3D fillet
    /// builder accepts a vertex directly. The backend passes its exact incident
    /// edge set to that builder, which constructs the shared corner patch.
    Vertices {
        vertices: VertexSelector,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect: Option<EdgeExpectation>,
    },
}

/// By hand, and each error prefixed with its field (see [`LOCATED`]): a derived
/// untagged enum says only that no variant matched, and serde reads a flattened
/// field after checking every other, so no probe can find the one that failed.
impl<'de> Deserialize<'de> for EdgeTarget {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut fields = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        let mut take = |name: &str| fields.remove(name).filter(|value| !value.is_null());
        let (expect, selector, vertices) = (take("expect"), take("selector"), take("vertices"));
        let expect = expect
            .map(|value| read::<D, EdgeExpectation>("expect", value))
            .transpose()?;
        if let Some(problem) = expect.as_ref().and_then(|e| e.check().err()) {
            return Err(D::Error::custom(format!("{LOCATED}expect\": {problem}")));
        }
        match (selector, vertices) {
            (Some(selector), None) => Ok(Self::Edges {
                selector: read::<D, _>("selector", selector)?,
                expect,
            }),
            (None, Some(vertices)) => Ok(Self::Vertices {
                vertices: read::<D, _>("vertices", vertices)?,
                expect,
            }),
            (None, None) => Err(D::Error::missing_field("selector")),
            (Some(_), Some(_)) => Err(D::Error::custom(format!(
                "{LOCATED}vertices\": a treatment takes selector for edges or vertices for corners, \
                 not both; remove one"
            ))),
        }
    }
}

/// How an error inside a flattened field starts, before the field's name and
/// a closing quote; `envelope::parse_doc` puts the node in front of it.
pub const LOCATED: &str = "field \"";

fn read<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    field: &str,
    value: Value,
) -> Result<T, D::Error> {
    serde_json::from_value(value)
        .map_err(|error| D::Error::custom(format!("{LOCATED}{field}\": {error}")))
}

/// How planar chamfers join where several selected edges meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChamferCorner {
    /// Continue the planar bevel through the shared corner.
    Chamfer,
    /// Meet bevels at a miter point. Reserved for the exact backend.
    Miter,
    /// Blend the bevel into neighbouring faces. Reserved for the exact backend.
    Blend,
}

impl Default for ChamferCorner {
    fn default() -> Self {
        Self::Chamfer
    }
}

/// The geometric recipe for an equal-distance edge chamfer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChamferRecipe {
    #[serde(default)]
    pub corner: ChamferCorner,
}

impl ChamferRecipe {
    pub fn is_default(recipe: &Self) -> bool {
        *recipe == Self::default()
    }
}

/// Which of an edge's two faces a chamfer's `distance` is measured on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChamferFace {
    /// The face whose outward normal is this direction: `"-z"` is an underside.
    Normal(AxisDirection),
    /// The face that carries this tag.
    Tagged { on: String },
}

impl ChamferFace {
    /// As a script writes it: `"-z"`, or `{ on: "lip" }`.
    pub fn written(&self) -> String {
        match self {
            Self::Normal(direction) => serde_json::to_string(direction).unwrap_or_default(),
            Self::Tagged { on } => format!("{{ on: {on:?} }}"),
        }
    }
}

/// A chamfer whose two legs differ: the node's `distance` lies on `face`,
/// and exactly one of `other` and `angle` says how far the bevel reaches on
/// the face across the edge. docs/GOTCHAS.md, "A chamfer with unequal legs
/// is measured".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChamferLegs {
    pub face: ChamferFace,
    /// The distance on each edge's other face, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<f64>,
    /// The angle between the bevel and `face`, degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
}

impl ChamferLegs {
    /// As a script writes it: `{ face: "-z", other: 0.4 }`.
    pub fn written(&self) -> String {
        let second = match (self.other, self.angle) {
            (Some(other), _) => format!("other: {other}"),
            (None, Some(angle)) => format!("angle: {angle}"),
            (None, None) => "other: ?".to_owned(),
        };
        format!("{{ face: {}, {second} }}", self.face.written())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors(json: &str) -> Vec<Option<String>> {
        let doc: Doc = serde_json::from_str(json).unwrap();
        doc.body_materials().into_iter().map(|m| m.map(|m| m.color.clone())).collect()
    }

    /// Each refusal names the setting and the range it runs over.
    #[test]
    fn a_material_out_of_range_is_refused_by_name() {
        let refusal = |look: &str| {
            let doc: Doc = serde_json::from_str(&format!(
                r#"{{"units":"mm","root":0,"nodes":[{{"op":"sphere","r":1,"material":{look}}}]}}"#
            ))
            .unwrap();
            doc.topo_order().map(|_| String::new()).unwrap_or_else(|e| e.to_string())
        };
        assert_eq!(refusal(r##"{"color":"#aabbcc","opacity":0.4,"emissive":"#30ff60","clearcoat":1}"##), "");
        assert!(refusal(r##"{"color":"#aabbcc","opacity":0}"##).contains("opacity 0"));
        assert!(refusal(r##"{"color":"#aabbcc","clearcoat":1.5}"##).contains("clearcoat 1.5"));
        assert!(refusal(r##"{"color":"#aabbcc","emissive":"green"}"##).contains("emissive \"green\""));
    }

    /// The demo that looked wrong: a blue wall unioned into a steel plate
    /// is one solid, and one solid wears one material — the plate's, first,
    /// even under a red boss unioned on one level nearer the root.
    #[test]
    fn a_body_wears_one_material_and_never_a_cutters() {
        let plate_and_wall = r##"{"units":"mm","root":5,"nodes":[
            {"op":"cuboid","size":{"x":80,"y":60,"z":8},"material":{"color":"#8a9099"}},
            {"op":"cuboid","size":{"x":8,"y":60,"z":40}},
            {"op":"translate","child":1,"by":{"x":-36,"y":0,"z":20},"material":{"color":"#3a6ea5"}},
            {"op":"union","children":[0,2],"blend":0},
            {"op":"cylinder","r":4,"h":60,"material":{"color":"#ff00ff"}},
            {"op":"difference","base":3,"tools":[4],"blend":0}]}"##;
        assert_eq!(colors(plate_and_wall), [Some("#8a9099".to_owned())]);

        let painted_on_top = plate_and_wall
            .replace(r#""root":5"#, r#""root":6"#)
            .replace(
                r#""blend":0}]}"#,
                r##""blend":0},
            {"op":"translate","child":5,"by":{"x":0,"y":0,"z":0},"material":{"color":"#c83c32"}}]}"##,
            );
        assert_eq!(colors(&painted_on_top), [Some("#c83c32".to_owned())]);

        let only_the_cutter = r##"{"units":"mm","root":2,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"cylinder","r":2,"h":20,"material":{"color":"#ff00ff"}},
            {"op":"difference","base":0,"tools":[1],"blend":0}]}"##;
        assert_eq!(colors(only_the_cutter), [None]);

        let two_bodies = r##"{"units":"mm","root":2,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10},"material":{"color":"#8a9099"}},
            {"op":"cylinder","r":2,"h":20},
            {"op":"bodies","bodies":[{"name":"base","child":0},{"name":"pin","child":1}]}]}"##;
        assert_eq!(colors(two_bodies), [Some("#8a9099".to_owned()), None]);

        let bracket_with_red_boss = r##"{"units":"mm","root":7,"nodes":[
            {"op":"cuboid","size":{"x":80,"y":60,"z":8},"material":{"color":"#8a9099"}},
            {"op":"cuboid","size":{"x":8,"y":60,"z":40}},
            {"op":"union","children":[0,1],"blend":0},
            {"op":"cylinder","r":10,"h":12},
            {"op":"translate","child":3,"by":{"x":12,"y":0,"z":10},"material":{"color":"#c83c32"}},
            {"op":"union","children":[2,4],"blend":0},
            {"op":"cylinder","r":4,"h":60},
            {"op":"difference","base":5,"tools":[6],"blend":0}]}"##;
        assert_eq!(colors(bracket_with_red_boss), [Some("#8a9099".to_owned())]);
    }

    #[test]
    fn old_fillet_json_defaults_to_the_supported_recipe() {
        let op: Op = serde_json::from_str(
            r#"{"op":"fillet","child":0,"radius":2,"selector":">Z and |X"}"#,
        )
        .unwrap();

        let Op::Fillet { recipe, target, .. } = op else {
            panic!("expected a fillet operation");
        };
        assert_eq!(recipe, FilletRecipe::default());
        assert!(matches!(target, EdgeTarget::Edges { .. }));
    }

    fn square() -> Vec<SectionEntry> {
        [[-20.0, -20.0], [20.0, -20.0], [20.0, 20.0], [-20.0, 20.0]]
            .map(SectionEntry::Point)
            .to_vec()
    }

    #[test]
    fn a_re_entrant_outline_builds_and_a_crossed_one_names_its_edges() {
        let l: Vec<SectionEntry> = [[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [10.0, 10.0], [10.0, 25.0], [0.0, 25.0]]
            .map(SectionEntry::Point)
            .to_vec();
        assert_eq!(Op::validate_outline(&l).unwrap().area, 450.0);
        let bow: Vec<SectionEntry> = [[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]].map(SectionEntry::Point).to_vec();
        let err = Op::validate_outline(&bow).unwrap_err().to_string();
        assert!(err.contains("crosses itself") && err.contains("point 0") && err.contains("point 2"), "{err}");
        let err = Op::draft_inset(&l, 10.0, 3.0).unwrap_err().to_string();
        assert!(err.contains("needs a convex outline of straight edges"), "{err}");
    }

    #[test]
    fn an_arc_that_bulges_past_the_axis_is_refused() {
        let dome: Vec<SectionEntry> =
            serde_json::from_str("[[0,0],[10,0],{\"through\":[7.07,7.07]},[0,10]]").unwrap();
        Op::validate_profile(&dome).unwrap();
        let past: Vec<SectionEntry> = serde_json::from_str("[[0,-10],[5,0],[0,10],{\"through\":[-3,0]}]").unwrap();
        let err = Op::validate_profile(&past).unwrap_err().to_string();
        assert!(err.contains("left of the axis"), "{err}");
    }

    #[test]
    fn loft_sections_pair_edges_and_may_end_on_a_point() {
        let circle: Vec<SectionEntry> =
            serde_json::from_str("[[10,0],{\"through\":[0,10]},[-10,0],{\"through\":[0,-10]}]").unwrap();
        let apex = LoftSection { outline: vec![], z: 10.0, point: Some([0.0, 0.0]) };
        let base = LoftSection { outline: circle.clone(), z: 0.0, point: None };
        Op::validate_loft(&[base.clone(), apex.clone()], false).unwrap();
        let err = Op::validate_loft(&[base.clone(), LoftSection { z: 10.0, ..LoftSection { outline: square(), z: 0.0, point: None } }], false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("same number of edges") && err.contains("has 4, section 0 has 2"), "{err}");
        let err = Op::validate_loft(&[base, apex.clone(), LoftSection { outline: circle, z: 20.0, point: None }], false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("only the first or last"), "{err}");
    }

    #[test]
    fn a_wall_takes_fitted_sections_of_one_count_with_room_for_its_floors() {
        let fitted = |n: usize, z: f64| {
            let points: Vec<[f64; 2]> = (0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / n as f64;
                    [10.0 * a.cos(), 10.0 * a.sin()]
                })
                .collect();
            LoftSection { outline: vec![SectionEntry::Fit { points, tolerance: 0.01 }], z, point: None }
        };
        let check = |sections: &[LoftSection], wall: LoftWall| {
            let resolved = Op::validate_loft(sections, false).unwrap();
            Op::validate_loft_wall(sections, &resolved, &wall).map_err(|e| e.to_string())
        };
        let open = LoftWall { thickness: 2.0, bottom: WallEnd::Open, top: WallEnd::Open };
        check(&[fitted(40, 0.0), fitted(40, 10.0)], open).unwrap();
        let err = check(&[fitted(40, 0.0), fitted(30, 10.0)], open).unwrap_err();
        assert!(err.contains("resample every section to the same count"), "{err}");
        let squares = [
            LoftSection { outline: square(), z: 0.0, point: None },
            LoftSection { outline: square(), z: 10.0, point: None },
        ];
        let err = check(&squares, open).unwrap_err();
        assert!(err.contains("{ fit: points, tolerance }"), "{err}");
        let closed = LoftWall { thickness: 6.0, bottom: WallEnd::Closed, top: WallEnd::Closed };
        let err = check(&[fitted(40, 0.0), fitted(40, 10.0)], closed).unwrap_err();
        assert!(err.contains("no room inside"), "{err}");
        let err = check(&[fitted(40, 0.0), fitted(40, 10.0)], LoftWall { thickness: 0.0, ..open }).unwrap_err();
        assert!(err.contains("positive thickness"), "{err}");
        let wall: LoftWall = serde_json::from_str(r#"{"thickness":1.6,"bottom":"closed"}"#).unwrap();
        assert_eq!(wall, LoftWall { thickness: 1.6, bottom: WallEnd::Closed, top: WallEnd::Open });
        assert_eq!(serde_json::to_string(&wall).unwrap(), r#"{"thickness":1.6,"bottom":"closed"}"#);
    }

    #[test]
    fn a_spline_path_tighter_than_its_section_is_refused() {
        let path = [V3::new(0.0, 0.0, 0.0), V3::new(10.0, 3.0, 0.0), V3::new(20.0, 0.0, 0.0)];
        Op::validate_sweep(&[], 1.0, &[], 0.0, None, &path, 1.0).unwrap();
        let err = Op::validate_sweep(&[], 12.0, &[], 0.0, None, &path, 1.0).unwrap_err().to_string();
        assert!(err.contains("inside the section's own 12.00 mm reach"), "{err}");
    }

    #[test]
    fn a_positive_draft_pulls_the_top_in() {
        // The direction is the whole point: a mould releases upward, and a
        // frustum has the same volume either way up, so nothing downstream
        // would catch this being backwards.
        let (_, inset, top) = Op::draft_inset(&square(), 20.0, 5.0).unwrap();
        let top = top.unwrap();
        assert!((inset - 20.0 * 5f64.to_radians().tan()).abs() < 1e-12);
        assert_eq!(top.len(), 4);
        for [x, y] in top {
            assert!((x.abs() - (20.0 - inset)).abs() < 1e-9, "{x}");
            assert!((y.abs() - (20.0 - inset)).abs() < 1e-9, "{y}");
        }
    }

    #[test]
    fn a_negative_draft_pushes_it_out() {
        let (_, inset, top) = Op::draft_inset(&square(), 20.0, -5.0).unwrap();
        let top = top.unwrap();
        assert!(inset < 0.0);
        assert!(top.iter().all(|[x, _]| x.abs() > 20.0));
    }

    #[test]
    fn too_much_draft_reports_the_angle_that_would_work() {
        // A 10 mm wide rib cannot carry 30° over 40 mm: the walls meet at 20.
        let rib: Vec<SectionEntry> = [[-5.0, -5.0], [5.0, -5.0], [5.0, 5.0], [-5.0, 5.0]].map(SectionEntry::Point).to_vec();
        let err = Op::draft_inset(&rib, 40.0, 30.0)
            .unwrap_err()
            .to_string();
        assert!(err.contains("closes this outline"), "{err}");
        // atan(5 / 40) = 7.13°, and the message must name it rather than
        // leaving the reader to bisect by hand.
        assert!(err.contains("7.1"), "{err}");
    }

    #[test]
    fn fillet_recipe_round_trips_without_changing_legacy_json() {
        let op: Op = serde_json::from_str(
            r#"{"op":"fillet","child":0,"radius":2,"selector":">Z and |X","recipe":{"continuity":"curvature","corner":"setback"}}"#,
        )
        .unwrap();
        let json = serde_json::to_value(op).unwrap();

        assert_eq!(json["recipe"]["continuity"], "curvature");
        assert_eq!(json["recipe"]["corner"], "setback");
        assert!(json["recipe"].get("reach").is_none(), "a reach nobody set is not written");
    }

    #[test]
    fn chamfer_has_the_same_selected_edge_target_contract() {
        let op: Op = serde_json::from_str(
            r#"{"op":"chamfer","child":0,"distance":1,"selector":">Z and |X"}"#,
        )
        .unwrap();

        let Op::Chamfer { recipe, target, .. } = op else {
            panic!("expected a chamfer operation");
        };
        assert_eq!(recipe, ChamferRecipe::default());
        assert!(matches!(target, EdgeTarget::Edges { .. }));
    }

    /// A chamfer saved before unequal legs reads and writes as it did, and the two new forms round-trip.
    #[test]
    fn a_chamfer_with_one_distance_keeps_its_json_and_unequal_legs_round_trip() {
        let equal = r#"{"op":"chamfer","child":0,"distance":1.0,"selector":"<Z"}"#;
        let op: Op = serde_json::from_str(equal).unwrap();
        assert!(matches!(&op, Op::Chamfer { unequal: None, .. }));
        assert_eq!(serde_json::to_string(&op).unwrap(), equal);

        for (legs, written) in [
            (r#"{"face":"-z","other":0.4}"#, r#"{ face: "-z", other: 0.4 }"#),
            (r#"{"face":{"on":"lip"},"angle":30.0}"#, r#"{ face: { on: "lip" }, angle: 30 }"#),
        ] {
            let json = format!(r#"{{"op":"chamfer","child":0,"distance":1.2,"selector":"<Z","unequal":{legs}}}"#);
            let op: Op = serde_json::from_str(&json).unwrap();
            assert_eq!(serde_json::to_string(&op).unwrap(), json);
            let Op::Chamfer { unequal: Some(unequal), .. } = op else { panic!("expected unequal legs") };
            assert_eq!(unequal.written(), written);
        }
        assert!(serde_json::from_str::<Op>(
            r#"{"op":"chamfer","child":0,"distance":1,"selector":"<Z","unequal":{"face":"-z","othr":0.4}}"#
        )
        .is_err());
    }

    /// A trick saved before `on` reads and writes as it did; `on` round-trips,
    /// and the call is written back the way a script writes it.
    #[test]
    fn a_print_trick_keeps_its_json_and_on_round_trips() {
        for (json, call) in [
            (r#"{"op":"teardrop_holes","child":0}"#, ".teardropHoles()"),
            (r#"{"op":"teardrop_holes","child":0,"flat":true,"on":["axle_bore"]}"#, r#".teardropHoles({ on: "axle_bore", flat: true })"#),
            (r#"{"op":"bridge_holes","child":0,"layer":0.2,"on":["head","bolt"]}"#, r#".bridgeHoles({ on: ["head", "bolt"] })"#),
            (r#"{"op":"bridge_holes","child":0,"layer":0.15}"#, ".bridgeHoles({ layer: 0.15 })"),
            (r#"{"op":"teardrop_holes","child":0,"on":["øse \"a\""]}"#, r#".teardropHoles({ on: "øse \"a\"" })"#),
        ] {
            let op: Op = serde_json::from_str(json).unwrap();
            assert_eq!(serde_json::to_string(&op).unwrap(), json);
            assert_eq!(op.print_trick_call().as_deref(), Some(call));
        }
    }

    #[test]
    fn a_sweep_written_before_helices_round_trips_unchanged() {
        let json = r#"{"op":"sweep","profile":[[-1.0,-1.0],[1.0,-1.0],[1.0,1.0],[-1.0,1.0]],"path":[{"x":0.0,"y":0.0,"z":0.0},{"x":9.0,"y":0.0,"z":0.0}]}"#;
        let op: Op = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&op).unwrap(), json);
    }

    fn horn(end: f64, taper: f64) -> anyhow::Result<()> {
        let helix = Helix { radius: 12.0, end_radius: Some(end), pitch: 10.0, turns: 3.0, hand: Hand::Right };
        Op::validate_sweep(&[], 2.0, &[], 0.0, Some(&helix), &[], taper).map(|_| ())
    }

    #[test]
    fn a_horn_is_checked_against_the_axis_at_both_ends() {
        // 2 mm of section on a 1.5 mm radius crosses the axis, unless the taper
        // has shrunk it by the time the helix gets there.
        let err = horn(1.5, 1.0).unwrap_err().to_string();
        assert!(err.contains("at its end") && err.contains("above 2.00 mm"), "{err}");
        horn(1.5, 0.1).unwrap();
    }

    #[test]
    fn a_coil_through_its_own_turns_names_the_pitch_that_clears() {
        let helix = Helix { radius: 10.0, end_radius: None, pitch: 2.0, turns: 3.0, hand: Hand::Left };
        let err = Op::validate_sweep(&[], 1.0, &[], 0.0, Some(&helix), &[], 1.0).unwrap_err().to_string();
        assert!(err.contains("Use a pitch above 2.00 mm"), "{err}");
        let loose = Helix { pitch: 2.1, ..helix };
        Op::validate_sweep(&[], 1.0, &[], 0.0, Some(&loose), &[], 1.0).unwrap();
        // A single turn has no neighbour to run into.
        let single = Helix { turns: 1.0, ..helix };
        Op::validate_sweep(&[], 1.0, &[], 0.0, Some(&single), &[], 1.0).unwrap();
    }

    #[test]
    fn a_thread_form_agrees_with_its_independent_closed_form() {
        // eval/scripts/thread-m8-8-turns.js derives these by quadrature.
        let m8 = ThreadForm { diameter: 8.0, pitch: 1.25, shift: 0.0, hand: Hand::Right };
        assert!((m8.minor_radius() - 3.323418).abs() < 1e-6);
        assert!((m8.volume(10.0) - 413.596572).abs() < 1e-5);
        let bolt = ThreadForm { shift: -0.2, ..m8 };
        assert!((bolt.volume(20.0) - 738.740412).abs() < 1e-5);
        // The sweep starts a whole pitch below, and ends one above, whole pitches.
        assert_eq!(m8.sweep_span(-5.0, 5.0), (-6.25, 10));
        assert_eq!(m8.sweep_span(-8.5, 0.5), (-10.0, 10));
    }

    /// Held to a plain sum over radius, which knows nothing of the kinks.
    #[test]
    fn a_thread_end_agrees_with_its_independent_closed_form() {
        use ThreadEnd::{Chamfer, Countersink, Square};
        let bolt = ThreadForm { diameter: 8.0, pitch: 1.25, shift: -0.2, hand: Hand::Right };
        let quadrature = |from: f64, to: f64, bottom: ThreadEnd, top: ThreadEnd, form: ThreadForm| {
            let n = 400_000;
            let reach = form.mouth_radius() + 1.0;
            let dr = reach / f64::from(n);
            (0..n)
                .map(|i| {
                    let r = (f64::from(i) + 0.5) * dr;
                    let one = |end: ThreadEnd, at: f64| match end {
                        Square => 0.0,
                        Chamfer => (r - form.land_radius()).max(0.0),
                        Countersink { face } => (form.mouth_radius() + (at - face).abs() - r).max(0.0),
                    };
                    let cones = (one(bottom, from) + one(top, to)).min(to - from);
                    let opened = [bottom, top].iter().any(|e| matches!(e, Countersink { .. }));
                    let share = if opened { form.filled(r) - 1.0 } else { form.filled(r) };
                    -2.0 * std::f64::consts::PI * r * cones * share * dr
                })
                .sum::<f64>()
        };
        let nut = ThreadForm { shift: 0.2, ..bolt };
        for (form, from, to, bottom, top) in [
            (bolt, -10.0, 10.0, Square, Chamfer),
            (bolt, -10.0, 10.0, Chamfer, Chamfer),
            (bolt, -0.5, 0.5, Chamfer, Chamfer),
            (nut, -8.5, 0.5, Countersink { face: -8.0 }, Countersink { face: 0.0 }),
            (nut, -8.0, 0.5, Square, Countersink { face: 0.0 }),
            (nut, -1.0, 0.5, Countersink { face: -0.5 }, Countersink { face: 0.0 }),
        ] {
            let closed = form.ends_volume(from, to, bottom, top);
            let summed = quadrature(from, to, bottom, top, form);
            assert!((closed - summed).abs() < 1e-4, "{bottom:?} {top:?}: {closed} against {summed}");
        }
        assert_eq!(bolt.ends_volume(-10.0, 10.0, Square, Square), 0.0);
        assert!(bolt.validate_ends(-10.0, 10.0, Chamfer, Countersink { face: 0.0 }).is_err());
    }

    #[test]
    fn a_thread_refuses_what_would_not_hold_and_names_the_limit() {
        let m8 = ThreadForm { diameter: 8.0, pitch: 1.25, shift: -0.4, hand: Hand::Right };
        let err = m8.validate(-5.0, 5.0).unwrap_err().to_string();
        assert!(err.contains("Keep the clearance under 0.338"), "{err}");
        let coarse = ThreadForm { diameter: 2.0, pitch: 2.5, shift: 0.0, hand: Hand::Right };
        let err = coarse.validate(-1.0, 1.0).unwrap_err().to_string();
        assert!(err.contains("through its own axis"), "{err}");
        let err = ThreadForm { shift: 0.0, ..m8 }.validate(1.0, 1.0).unwrap_err().to_string();
        assert!(err.contains("no length"), "{err}");
    }

    fn two_bodies(root: NodeId) -> Doc {
        serde_json::from_value(serde_json::json!({
            "root": root,
            "nodes": [
                { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                { "op": "translate", "child": 0, "by": { "x": 30, "y": 0, "z": 0 } },
                { "op": "bodies", "bodies": [
                    { "name": "left", "child": 0 },
                    { "name": "right", "child": 1 }
                ] },
                { "op": "translate", "child": 2, "by": { "x": 1, "y": 0, "z": 0 } }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn a_bodies_root_names_its_bodies_and_orders_every_one() {
        let doc = two_bodies(2);
        let names: Vec<_> = doc.bodies().unwrap().iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["left", "right"]);
        let order = doc.topo_order().unwrap();
        assert_eq!(order.last(), Some(&2));
        assert!(order.contains(&0) && order.contains(&1));
        assert!(two_bodies(1).bodies().is_none());
    }

    #[test]
    fn bodies_under_an_operation_are_refused_by_name() {
        // A translation of the group: the one shape of graph a script could
        // never write, and the one every backend would otherwise fuse.
        let err = two_bodies(3).topo_order().unwrap_err().to_string();
        assert!(err.contains("not the root"), "{err}");
        assert!(err.contains("return { base, lid }"), "{err}");
    }

    #[test]
    fn bodies_need_distinct_non_empty_names() {
        let mut doc = two_bodies(2);
        let Op::Bodies { bodies } = &mut doc.nodes[2].op else { unreachable!() };
        bodies[1].name = "left".into();
        let err = doc.topo_order().unwrap_err().to_string();
        assert!(err.contains("both named \"left\""), "{err}");

        let Op::Bodies { bodies } = &mut doc.nodes[2].op else { unreachable!() };
        bodies[1].name = " ".into();
        let err = doc.topo_order().unwrap_err().to_string();
        assert!(err.contains("empty name"), "{err}");

        let Op::Bodies { bodies } = &mut doc.nodes[2].op else { unreachable!() };
        bodies.clear();
        let err = doc.topo_order().unwrap_err().to_string();
        assert!(err.contains("returns no bodies"), "{err}");
    }

    #[test]
    fn a_body_is_one_of_printed_made_bought_or_a_reference() {
        let doc = two_bodies(2);
        fn body(doc: &mut Doc) -> &mut NamedBody {
            let Op::Bodies { bodies } = &mut doc.nodes[2].op else { unreachable!() };
            &mut bodies[1]
        }
        let err = |doc: &Doc| doc.topo_order().unwrap_err().to_string();

        let mut made = doc.clone();
        body(&mut made).made = serde_json::from_str(r#"{"kind":"sheet","thickness_mm":18,"material":"birch plywood"}"#).unwrap();
        made.topo_order().unwrap();
        assert!(!made.bodies().unwrap()[1].printed() && made.bodies().unwrap()[0].printed());
        assert_eq!(made.bodies().unwrap()[1].made.as_ref().unwrap().describe(), "sheet, 18 mm birch plywood");

        let mut both = made.clone();
        body(&mut both).bought = Some("magnet".into());
        assert!(err(&both).contains("more than one of .reference(), .made() and .bought()"), "{}", err(&both));

        let mut turned = made.clone();
        body(&mut turned).printed_up = Some(V3::new(0.0, 0.0, -1.0));
        assert!(err(&turned).contains("leave .printedUp() off it"), "{}", err(&turned));

        let mut flat = made.clone();
        body(&mut flat).made = Some(Process::Sheet { thickness_mm: 0.0, material: None });
        assert!(err(&flat).contains("as sheet(18)"), "{}", err(&flat));

        let mut nameless = doc.clone();
        body(&mut nameless).bought = Some(" ".into());
        assert!(err(&nameless).contains(".bought(\"608 bearing\")"), "{}", err(&nameless));

        let unknown: Result<Process, _> = serde_json::from_str(r#"{"kind":"sheet","thickness_mm":18,"kerf":4}"#);
        assert!(unknown.is_err(), "a field this host does not read is refused, not dropped");
    }

    #[test]
    fn bodies_printed_together_are_two_or_more_printed_bodies_one_way_up() {
        let doc = two_bodies(2);
        fn bodies(doc: &mut Doc) -> &mut Vec<NamedBody> {
            let Op::Bodies { bodies } = &mut doc.nodes[2].op else { unreachable!() };
            bodies
        }
        let err = |doc: &Doc| doc.topo_order().unwrap_err().to_string();
        let mut together = doc.clone();
        for body in bodies(&mut together).iter_mut() {
            body.printed_together = Some("tag".into());
        }
        together.topo_order().unwrap();

        let mut alone = doc.clone();
        bodies(&mut alone)[0].printed_together = Some("tag".into());
        assert!(err(&alone).contains("prints only body"), "{}", err(&alone));

        let mut turned = together.clone();
        bodies(&mut turned)[1].printed_up = Some(V3::new(0.0, 0.0, -1.0));
        assert!(err(&turned).contains("face different ways up"), "{}", err(&turned));
        let mut both_turned = turned.clone();
        bodies(&mut both_turned)[0].printed_up = Some(V3::new(0.0, 0.0, -1.0));
        both_turned.topo_order().unwrap();

        let mut reference = together.clone();
        bodies(&mut reference)[1].reference = true;
        assert!(err(&reference).contains("but is a reference"), "{}", err(&reference));

    }

    #[test]
    fn a_group_is_a_place_whose_name_nothing_else_has() {
        let doc = two_bodies(2);
        fn grouped(doc: &Doc, first: &[&str], second: &[&str]) -> Doc {
            let mut doc = doc.clone();
            let Op::Bodies { bodies } = &mut doc.nodes[2].op else { unreachable!() };
            for (body, group) in bodies.iter_mut().zip([first, second]) {
                body.group = group.iter().map(|g| g.to_string()).collect();
            }
            doc
        }
        let name = doc.bodies().unwrap()[1].name.clone();
        let err = |doc: &Doc| doc.topo_order().unwrap_err().to_string();

        let nested = grouped(&doc, &["face"], &["face", "dial"]);
        nested.topo_order().unwrap();
        let names = nested.names();
        assert_eq!(names.under("face").unwrap().len(), 2);
        assert_eq!(names.under("dial").unwrap(), [name.as_str()]);

        let bodies_name = grouped(&doc, &[&name], &[]);
        assert!(err(&bodies_name).contains("names a body and a group"), "{}", err(&bodies_name));
        let twice = grouped(&doc, &["near", "screws"], &["far", "screws"]);
        assert!(err(&twice).contains("two groups are both named \"screws\""), "{}", err(&twice));
        let mut one_object = grouped(&doc, &["near"], &["far"]);
        let Op::Bodies { bodies } = &mut one_object.nodes[2].op else { unreachable!() };
        bodies.iter_mut().for_each(|body| body.printed_together = Some("tag".into()));
        assert!(err(&one_object).contains("from two different groups"), "{}", err(&one_object));
        let nameless = grouped(&doc, &[" "], &[]);
        assert!(err(&nameless).contains("a group with an empty name"), "{}", err(&nameless));
    }

    #[test]
    fn vertex_target_preserves_the_authored_corner_intent() {
        let op: Op = serde_json::from_str(
            r#"{"op":"fillet","child":0,"radius":2,"vertices":">X and >Y and >Z","expect":{"count":1}}"#,
        )
        .unwrap();

        let Op::Fillet { target, .. } = op else {
            panic!("expected a fillet operation");
        };
        assert!(matches!(target, EdgeTarget::Vertices { .. }));
    }
}

/// A point or vector in document space. Units are millimetres, always.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl V3 {
    pub const ZERO: V3 = V3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn splat(v: f64) -> Self {
        Self { x: v, y: v, z: v }
    }

    pub fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }

}

impl From<V3> for nalgebra::Vector3<f64> {
    fn from(v: V3) -> Self {
        nalgebra::Vector3::new(v.x, v.y, v.z)
    }
}

/// An operation. Primitives are centred on the origin; place them with
/// [`Op::Translate`]. Centred primitives make symmetry the default rather than
/// something you have to ask for.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Rectangular prism with the given full extents.
    Cuboid {
        size: V3,
    },
    Sphere {
        r: f64,
    },
    /// Cylinder along +Z with the given full height.
    Cylinder {
        r: f64,
        h: f64,
    },

    /// A closed section in the (radius, z) half-plane, revolved a full turn
    /// about +Z.
    ///
    /// This is the primitive that a cone, a countersink cutter, a tapered hub,
    /// a V-groove ring or a domed cap is made of — shapes that the three fixed
    /// primitives cannot produce at all. The profile is authored in *section*,
    /// which is how a turned part is drawn and dimensioned, with straight
    /// edges, arcs and splines ([`crate::section`]).
    ///
    /// Checked in [`Op::validate_profile`]: **radius >= 0** everywhere along
    /// the boundary, because a profile crossing the axis sweeps through
    /// itself and what comes back is neither the shape asked for nor an
    /// error; and a boundary that does not cross itself. A re-entrant
    /// (stepped) section is allowed: a revolution pairs nothing, so the
    /// reason convexity was once required went with the implicit kernel.
    Revolve {
        /// `[radius, z]` corners and curve entries, anticlockwise, first
        /// corner not repeated.
        profile: Vec<SectionEntry>,
    },

    /// A circle of radius `minor` swept round the +Z axis at radius `major`.
    ///
    /// The one revolved shape whose section is an arc rather than a polygon, and
    /// therefore the one an O-ring groove, a bearing seat or a rounded ring is
    /// made of. It is a primitive instead of a `Revolve` case because its field
    /// is a closed form — `Revolve` carries a polygon and would have to grow an
    /// arc segment type to express this, which is the larger change this one
    /// buys time for.
    Torus {
        /// Distance from the Z axis to the centre of the swept circle.
        major: f64,
        /// Radius of the swept circle itself.
        minor: f64,
        /// How far round the axis to sweep, in degrees, starting at +X and
        /// turning anticlockwise. A full turn is the ring; anything less is the
        /// bend in a pipe, which is what makes a routed tube exact rather than
        /// a chain of ball joints.
        #[serde(default = "full_turn", skip_serializing_if = "is_full_turn")]
        sweep: f64,
    },

    /// A closed outline in the XY plane, given a thickness along Z.
    ///
    /// The counterpart of [`Op::Revolve`] for a part that is *drawn* rather than
    /// turned: a plate outline, a cam blank, a hexagon, an L-bracket. It is
    /// centred on the origin in Z like every other primitive, so the section
    /// runs from `-height / 2` to `+height / 2`; the profile carries its own
    /// placement in X and Y, exactly as a revolve section does in radius and z.
    ///
    /// Any outline that does not cross itself; a draft still needs a convex
    /// polygon, because the inset is a half-plane intersection.
    Extrude {
        /// `[x, y]` corners and curve entries, anticlockwise, first corner not
        /// repeated.
        profile: Vec<SectionEntry>,
        /// Optional closed cutout profiles lying strictly inside `profile` and
        /// disjoint from each other; empty for a single-boundary extrusion.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        holes: Vec<Vec<SectionEntry>>,
        /// Full thickness along Z.
        height: f64,
        /// Draft angle in degrees: the walls lean in by this much going up, so
        /// the outline is full size at the bottom and inset at the top.
        ///
        /// This is what makes a moulded or cast part releasable, and it is an
        /// option on the extrusion rather than a separate "apply draft"
        /// operation because the result is one solid with one set of faces —
        /// modelling it as a modifier would import a history model for no gain.
        /// Negative drafts are allowed and lean the other way, which is a
        /// dovetail.
        #[serde(default, skip_serializing_if = "crate::graph::is_zero")]
        draft: f64,
    },

    /// Skin a solid through two or more outlines stacked along +Z.
    ///
    /// This is the op that was held while a second, implicit kernel had no
    /// honest answer for it — a loft between two arbitrary outlines has no
    /// closed-form distance, and that kernel refused it by name rather than
    /// approximate. The exact kernel builds it, and is the only one now.
    ///
    /// The wall pairs section edges by index, taken literally, so every
    /// section resolves to the same number of edges; the first or last
    /// section may instead be a single point, which the wall closes onto.
    Loft {
        /// Sections bottom to top, each at its own strictly increasing height.
        sections: Vec<LoftSection>,
        /// `false` (the default) makes each wall segment ruled — straight
        /// lines between consecutive sections, so the surface is exactly the
        /// skin of its sections. `true` fits one smooth B-spline
        /// surface through all of them, which is Fusion's default look; the
        /// backend then *measures* that the fitted surface stayed inside the
        /// sections' own bounding box and refuses if it bulged past it, so
        /// the graph's cheap bounds stay conservative rather than assumed.
        #[serde(default, skip_serializing_if = "is_false")]
        smooth: bool,
        /// A thin-walled loft instead of a solid one: the sections are the
        /// outside, and the backend steps each inward itself, widened by the
        /// wall's slope there so the wall measured square to the surface is
        /// `thickness`. See [`LoftWall`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wall: Option<LoftWall>,
    },

    /// Sweep an outline along a path of straight runs joined by circular
    /// bends — the same path a `pipe` takes, with an authored section in place
    /// of the circle — or along a helix, or a spline.
    ///
    /// The spine is that path, a [`Helix`] — a spring, a coil, a spiral horn —
    /// or a smooth cubic through `spline` points; the section is either an
    /// authored outline or a circle of radius `circle`, which is what a
    /// tapered, helical or spline `pipe()` lowers to. `taper` scales the
    /// section along the spine.
    Sweep {
        /// `[x, y]` corners and curve entries, anticlockwise, first corner not
        /// repeated. Drawn in the plane perpendicular to the spine's start,
        /// with the outline's +Y kept as close to global +Z as that tangent
        /// allows; on a helix, +X points away from the axis. Empty when
        /// `circle` is given.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        profile: Vec<SectionEntry>,
        /// Radius of a round section centred on the spine, in place of
        /// `profile`.
        #[serde(default, skip_serializing_if = "is_zero")]
        circle: f64,
        /// Waypoints of the swept spine. Corners between runs are replaced by
        /// arcs of radius `bend`. Empty when `helix` is given.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        path: Vec<V3>,
        /// Bend radius at every interior corner. Required as soon as the path
        /// has one; it must clear the profile's own extent, or the inner side
        /// of the bend sweeps through itself.
        #[serde(default, skip_serializing_if = "is_zero")]
        bend: f64,
        /// A helical spine in place of `path`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        helix: Option<Helix>,
        /// Points a smooth spine passes through, in place of `path`: the
        /// chord-length cubic of [`section::interpolate`], natural at both ends.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        spline: Vec<V3>,
        /// Scale of the section at the spine's end, from 1 at its start,
        /// linear along the spine's length and about the spine itself.
        #[serde(default = "unit_scale", skip_serializing_if = "is_unit_scale")]
        taper: f64,
    },

    /// A 60° screw thread about +Z with the ISO 68-1 basic profile: a core at
    /// the basic minor diameter and a helical tooth out to the major, flat
    /// across P/8 at the crest and P/4 at the root, squared off at `from` and
    /// `to`.
    ///
    /// The tooth's centre crosses +X at z = 0 whatever the range, so two
    /// threads of one pitch and hand mate where the translation between them
    /// along Z is a whole number of pitches. An internal thread is this solid
    /// cut from the part, with `shift` > 0; see [`ThreadForm`].
    Thread {
        /// Basic major diameter: 8 for M8.
        diameter: f64,
        /// Axial advance per turn.
        pitch: f64,
        /// Bottom of the threaded length along Z.
        from: f64,
        /// Top of the threaded length along Z.
        to: f64,
        #[serde(default, skip_serializing_if = "Hand::is_right")]
        hand: Hand,
        /// Radial move of the whole profile, every diameter by twice this:
        /// negative for an external thread's clearance, positive for the
        /// cutter of an internal one.
        #[serde(default, skip_serializing_if = "is_zero")]
        shift: f64,
        /// How the thread ends at `from`.
        #[serde(default, skip_serializing_if = "ThreadEnd::is_square")]
        bottom: ThreadEnd,
        /// How the thread ends at `to`.
        #[serde(default, skip_serializing_if = "ThreadEnd::is_square")]
        top: ThreadEnd,
    },

    /// Union. `blend` > 0 rounds the join by that radius.
    Union {
        children: Vec<NodeId>,
        blend: f64,
    },
    /// `base` minus every entry in `tools`. `blend` > 0 fillets the cut.
    Difference {
        base: NodeId,
        tools: Vec<NodeId>,
        blend: f64,
    },
    Intersection {
        children: Vec<NodeId>,
        blend: f64,
    },

    Translate {
        child: NodeId,
        by: V3,
    },
    /// Rotation about `axis` through the origin, right-handed, in degrees.
    Rotate {
        child: NodeId,
        axis: V3,
        degrees: f64,
    },
    Scale {
        child: NodeId,
        by: V3,
    },

    /// Reflect in the plane through the origin whose normal is `normal`.
    ///
    /// A reflection is an isometry, so unlike [`Op::Scale`] it costs nothing:
    /// the B-rep keeps every surface type. It is a separate op because it cannot be sugar
    /// over a scale of -1 — non-uniform scale is refused, correctly, and a
    /// uniform -1 is a point inversion rather than a reflection.
    ///
    /// Mirroring does not union the halves. `mirror(half)` is the other half;
    /// a symmetric part is `union(half, mirror(half))`, which keeps "reflect"
    /// and "join" separable — a left-hand variant of a part is the reflection
    /// alone.
    Mirror {
        child: NodeId,
        /// Normal of the mirror plane. Need not be unit length.
        normal: V3,
    },

    /// Place `child` into `target` using `anchor` (origin, exact B-rep
    /// bounding-box alignment, or mating a frame on `child` onto `target`).
    Place {
        child: NodeId,
        target: FrameRef,
        #[serde(default, skip_serializing_if = "PlacementAnchor::is_origin")]
        anchor: PlacementAnchor,
    },

    /// Attach a named coordinate frame onto `child` in the kernel, carried
    /// through rigid transforms, booleans, treatments, and shells.
    DefineAnchor {
        child: NodeId,
        name: String,
        frame: FrameRef,
    },

    /// Grow (`distance` > 0) or shrink the shape by moving its surface.
    ///
    /// Growing is exact, and rounds off every convex edge by `distance` as a side
    /// effect — that is the cheapest way to break sharp corners. Shrinking is
    /// conservative rather than exact near concave features, so a shrink followed
    /// by an equal grow returns the original shape; it is not a way to round
    /// edges in place. For that, use `blend` on the boolean that created the edge.
    Offset {
        child: NodeId,
        distance: f64,
    },
    /// Hollow the shape, leaving a wall of `thickness` lying inside the original
    /// surface. When `open` is absent, the shell stays closed; when `open` is
    /// given, the selected face(s) are opened via `BRepOffsetAPI_MakeThickSolid`.
    Shell {
        child: NodeId,
        thickness: f64,
        #[serde(default, skip_serializing_if = "ShellCorners::is_round")]
        corners: ShellCorners,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open: Option<FaceTarget>,
    },
    // --- Manufacturing-process / DFM passes ---
    // Architectural boundary (Core v2 Phase 4B): `BridgeHoles` and `TeardropHoles`
    // are kept in the IR for backward compatibility and lowered in `parcad-occt`'s
    // dedicated `backend/dfm.rs` module. New manufacturing-process passes belong in
    // `backend/dfm` or compose over face/hole selectors + standard booleans rather
    // than adding new core B-rep `Op` variants.

    /// Step the material over every hole that opens up out of a flat ceiling
    /// facing down as printed, so each layer over it bridges: one layer up, a
    /// slot the hole's width run the way the ceiling's strands lie; a second,
    /// the hole squared off across that slot; above, the hole as drawn.
    BridgeHoles {
        child: NodeId,
        /// The printer's layer height, mm: how deep each step is.
        layer: f64,
        /// Which way is up on the printer; +z when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<V3>,
        /// Only the holes whose wall, or the ceiling they open out of, carries
        /// one of these tags; every hole when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        on: Vec<String>,
    },
    /// Point the roof of every round hole whose axis lies square to the way
    /// up as printed: two sides at 45° tangent to the circle, meeting over it
    /// or ending on a flat at the hole's top.
    TeardropHoles {
        child: NodeId,
        /// End the sides on a flat at the top of the hole, not in a point.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flat: bool,
        /// Which way is up on the printer; +z when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<V3>,
        /// Only the holes a face of which carries one of these tags; every
        /// hole when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        on: Vec<String>,
    },
    /// The part of the child on one side of a plane square to the way up as
    /// printed. Two of them, one each side, are a part split for the printer.
    SplitAt {
        child: NodeId,
        /// Where the plane is along `up`, mm from the origin.
        level: f64,
        /// Keep what lies over the plane; under it when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        over: bool,
        /// Which way is up on the printer; +z when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<V3>,
        /// The line to cut along in place of the plane, so the sides lock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seam: Option<crate::seam::Seam>,
        /// Holes in the cut face for loose pins, each an [`Op::Pin`] of the
        /// same cut.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pins: Option<crate::pins::Pins>,
    },
    /// One loose pin of a cut: `child`, `level`, `up` and `pins` are the
    /// cut's own, and `index` counts along the cut face.
    Pin {
        child: NodeId,
        level: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<V3>,
        pins: crate::pins::Pins,
        index: usize,
    },
    /// `mark`, drawn flat about the origin and reading along x, cut `deep`
    /// into the flat of the child furthest out along `out`, where there is room.
    Mark {
        child: NodeId,
        mark: NodeId,
        out: V3,
        /// As far this way as there is room; the roomiest place when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toward: Option<V3>,
        deep: f64,
    },
    /// The child with every wall that runs along `up` moved in by `gap`, and
    /// its top and bottom left as they are: a piece that drops into the
    /// [`Op::PocketFor`] the child itself.
    StepIn {
        child: NodeId,
        gap: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<V3>,
    },
    /// The room the child drops into along `up`: its outline, straight from
    /// its bottom to its top, so an edge rounded on the piece never closes it in.
    PocketFor {
        child: NodeId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<V3>,
    },
    /// One solid of a child in `of` pieces, counted along x, then y, then z.
    Piece {
        child: NodeId,
        index: usize,
        of: usize,
    },
    /// One solid of a multi-piece child selected by geometric intent (`at`,
    /// `in`, `size`, `nearest`) rather than raw index order.
    SelectBody {
        child: NodeId,
        selector: crate::select_body::BodySelector,
    },

    /// Round the B-rep edges matched by `selector`.
    ///
    /// Selects logical edges of the B-rep, never mesh vertices.
    Fillet {
        child: NodeId,
        radius: f64,
        /// The exact geometry to blend. The current edge-set target is flattened
        /// to preserve existing source JSON (`selector` and optional `expect`).
        #[serde(flatten)]
        target: EdgeTarget,
        /// The surface and multi-edge-corner recipe. Omitted JSON keeps the
        /// original G1 rolling-ball behaviour for existing scripts.
        #[serde(default, skip_serializing_if = "FilletRecipe::is_default")]
        recipe: FilletRecipe,
    },
    /// Bevel the B-rep edges matched by `selector`.
    ///
    /// Its selection target is deliberately shared with fillets: selectors
    /// identify entities, while the feature selects the geometric treatment.
    Chamfer {
        child: NodeId,
        /// The distance on both faces of each edge, or with `unequal` on the
        /// face it names.
        distance: f64,
        #[serde(flatten)]
        target: EdgeTarget,
        #[serde(default, skip_serializing_if = "ChamferRecipe::is_default")]
        recipe: ChamferRecipe,
        /// On the node and not in `recipe`, so a host that predates it refuses the field instead of building equal legs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unequal: Option<ChamferLegs>,
    },


    /// An open or closed plane curve in XY, swept along +Z into a surface:
    /// the surface counterpart of [`Op::Extrude`]. Centred in Z like every
    /// primitive; no caps, so a closed curve makes a tube open at both ends.
    ///
    /// A surface face's outward normal lies to the right of the curve's
    /// direction of travel seen from +Z — the outside of an anticlockwise
    /// outline — and `thicken`'s `out` and `in` are read against it.
    SurfaceExtrude {
        /// `[x, y]` corners and curve entries from one end to the other, or
        /// round a closed curve; see [`crate::section::resolve_curve`].
        curve: Vec<SectionEntry>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        /// Full length along Z.
        height: f64,
    },

    /// A curve in the (radius, z) half-plane revolved about +Z into a
    /// surface. Normal to the right of the curve's travel in that plane.
    SurfaceRevolve {
        curve: Vec<SectionEntry>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        /// How far round, in degrees, from +X anticlockwise.
        #[serde(default = "full_turn", skip_serializing_if = "is_full_turn")]
        degrees: f64,
    },

    /// A surface through two or more curves stacked along +Z, pairing their
    /// pieces by index as [`Op::Loft`] does. Curves that are each one
    /// `{ fit }` over the same number of points are skinned on one shared
    /// knot vector. No caps.
    SurfaceLoft {
        sections: Vec<CurveSection>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        smooth: bool,
    },

    /// A curve swept along a path, a helix or a spline into a surface, drawn
    /// and carried as [`Op::Sweep`] draws its profile.
    SurfaceSweep {
        curve: Vec<SectionEntry>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        path: Vec<V3>,
        #[serde(default, skip_serializing_if = "is_zero")]
        bend: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        helix: Option<Helix>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        spline: Vec<V3>,
    },

    /// Faces filling every closed loop the selected free edges of `child`
    /// make: a plane where the loop is flat, otherwise a filling surface
    /// through the edges, measured against them. The result is the patch
    /// alone; stitch it to `child` to close it.
    Patch {
        child: NodeId,
        selector: EdgeSelector,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect: Option<EdgeExpectation>,
        /// Tangent to the faces the loop borders, rather than only passing
        /// through the edges. A flat loop is filled flat either way.
        #[serde(default, skip_serializing_if = "is_false")]
        tangent: bool,
    },

    /// Surfaces sewn along the edges they share within `tolerance`, into
    /// one surface — and into a solid when the result closes, measured by
    /// its free edges.
    Stitch {
        children: Vec<NodeId>,
        /// The widest gap sewn shut, in mm.
        tolerance: f64,
        /// Refuse unless the result closes into a solid.
        #[serde(default, skip_serializing_if = "is_false")]
        solid: bool,
    },

    /// A surface cut by a tool — another shape, or a plane — keeping the
    /// pieces on one side of it, or all of them split along it.
    Trim {
        child: NodeId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<NodeId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plane: Option<TrimPlane>,
        keep: TrimKeep,
    },

    /// A surface made a solid of `thickness`, measured square to the
    /// surface: on its normal side (`out`), the other (`in`), or centred
    /// on it (`both`).
    Thicken {
        child: NodeId,
        thickness: f64,
        #[serde(default, skip_serializing_if = "ThickenSide::is_both")]
        side: ThickenSide,
    },

    /// A surface moved `distance` along its normals: a new surface, the
    /// same shape offset, measured.
    OffsetSurface {
        child: NodeId,
        distance: f64,
    },

    /// Several solids that stay several: a part finished as named bodies.
    ///
    /// Written only by a script that returns an object of shapes —
    /// `return { base, lid }` — and only ever the root. The bodies are built,
    /// measured and exported together and never fused: a lid drawn 0.3 mm
    /// clear of its base stays 0.3 mm clear, and the report says so per body
    /// and between each pair. Nothing here joins, mates or constrains one
    /// body to another; each sits where its own script placed it.
    ///
    /// A `Bodies` node anywhere but the root is refused by
    /// [`Doc::topo_order`]. The one thing the op means is "these are separate
    /// parts", and a boolean or a treatment over the group would have to
    /// fuse them to mean anything, which is the opposite.
    Bodies {
        bodies: Vec<NamedBody>,
    },

    /// Composable multi-body sub-assembly that may be rigidly transformed,
    /// placed, anchored, and mated as one unit while keeping its members unfused.
    Group {
        bodies: Vec<NamedBody>,
    },

    /// Extract one named solid out of a composable group (or rigid transform of one).
    GroupMember {
        group: NodeId,
        name: String,
    },
}

/// One [`Op::SurfaceLoft`] curve, lying flat at `z`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurveSection {
    pub curve: Vec<SectionEntry>,
    pub z: f64,
}

/// A cutting plane: through `point`, facing `normal`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrimPlane {
    pub point: V3,
    pub normal: V3,
}

/// Which pieces of a trimmed surface stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrimKeep {
    /// Inside a solid tool.
    Inside,
    /// Outside a solid tool.
    Outside,
    /// On a plane's normal side.
    Above,
    Below,
    /// On a surface tool's normal side.
    Front,
    Back,
    /// Every piece, split along the tool.
    Both,
}

impl TrimKeep {
    pub fn name(self) -> &'static str {
        match self {
            Self::Inside => "inside",
            Self::Outside => "outside",
            Self::Above => "above",
            Self::Below => "below",
            Self::Front => "front",
            Self::Back => "back",
            Self::Both => "both",
        }
    }
}

/// What a shell's cavity does at an inside corner of the part, where the walls
/// stepped in from its two faces part.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellCorners {
    /// A round of the wall's radius: the wall is `thickness` everywhere.
    #[default]
    Round,
    /// The walls extended until they meet: the wall thickens into the corner.
    Sharp,
}

impl ShellCorners {
    pub fn is_round(&self) -> bool {
        *self == ShellCorners::Round
    }
}

/// Which side of a surface [`Op::Thicken`] adds material on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThickenSide {
    #[default]
    Both,
    Out,
    In,
}

impl ThickenSide {
    pub fn is_both(&self) -> bool {
        *self == ThickenSide::Both
    }

    /// How far the material reaches along the surface's normal, and how far
    /// against it.
    pub fn reach(self, thickness: f64) -> (f64, f64) {
        match self {
            Self::Both => (thickness / 2.0, thickness / 2.0),
            Self::Out => (thickness, 0.0),
            Self::In => (0.0, thickness),
        }
    }
}

/// The widest gap a stitch may sew shut, in mm: past this it would join
/// edges that were drawn apart.
pub const STITCH_MAX_TOLERANCE_MM: f64 = 0.5;

/// One body of an [`Op::Bodies`] root: the name a script gave it, and the
/// node that is that body's finished solid.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NamedBody {
    pub name: String,
    pub child: NodeId,
    /// A body the part is measured against and drawn with, but that is not
    /// the part: a stack of coins in a holder, a tipped coin at a mouth.
    /// Built, measured alone and against every other body (`between_bodies`),
    /// and drawn in the reference colour; never exported, never probed, never
    /// counted in `bodies`, `volume_mm3`, `size` or what the part stands on.
    /// Written by `.reference()` in `app/src/dsl.ts`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
    /// The direction that points up on the printer, a unit vector, for a
    /// body drawn in its assembled position: `print_check` measures overhang
    /// and bed contact in this orientation and the print file lays the body
    /// flat in it. Absent means as drawn, +z. Written by `.printedUp()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printed_up: Option<V3>,
    /// How the body is made when it is not printed: cut from a sheet.
    /// `print_check` holds it to that process instead of to a printer's.
    /// Written by `.made()`. What is not built yet: docs/SHEET_GOODS.md.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Process>,
    /// What the body is when it is bought rather than made, in the author's
    /// words: "608 bearing". Measured and checked for fit like any body,
    /// never judged as a print. Written by `.bought()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bought: Option<String>,
    /// The object this body prints in with the other bodies naming it: a
    /// keychain's colour layers, one 3MF object whose parts keep their
    /// places. Absent is an object of its own. Written by `printedTogether()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printed_together: Option<String>,
    /// The groups the script returned it in, outermost first: `display` for
    /// `return { display: { ring } }`. A reader's: a row to fold, a name a
    /// check may use for every body in it. Nothing built or printed reads it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<String>,
}

impl NamedBody {
    /// The unit direction the body prints up, +z when none is declared.
    pub fn up(&self) -> V3 {
        self.printed_up.unwrap_or(V3::new(0.0, 0.0, 1.0))
    }

    /// True for a body the print check judges as a print: neither a
    /// reference, nor made another way, nor bought.
    pub fn printed(&self) -> bool {
        !self.reference && self.made.is_none() && self.bought.is_none()
    }
}

/// A way of making a body other than printing it. The only one so far is a
/// sheet, which is what plywood shelves and laser-cut panels are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Process {
    /// Cut from a sheet `thickness_mm` thick: plywood, MDF, acrylic.
    Sheet {
        thickness_mm: f64,
        /// The stock, in the author's words: "poplar plywood".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
    },
}

impl Process {
    /// The process as a reply states it: "sheet, 18 mm poplar plywood".
    pub fn describe(&self) -> String {
        match self {
            Process::Sheet { thickness_mm, material } => match material {
                Some(m) => format!("sheet, {thickness_mm} mm {m}"),
                None => format!("sheet, {thickness_mm} mm"),
            },
        }
    }
}

/// One [`Op::Loft`] section: an outline lying in the plane at `z`, or, for
/// the first or last section only, a single point the wall closes onto.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoftSection {
    /// `[x, y]` corners and curve entries, anticlockwise, first corner not
    /// repeated. Empty when `point` is given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<SectionEntry>,
    /// Height of the plane this section lies in.
    pub z: f64,
    /// An apex in place of an outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<[f64; 2]>,
}

/// The wall of an [`Op::Loft`] that is a shell rather than a solid.
///
/// Only sections that are each one closed `{ fit }` take a wall: the backend
/// fits both skins on one shared knot vector and one shared parameter per
/// authored point, so the inner skin corresponds to the outer parameter for
/// parameter, and it measures the wall between them at matched parameters
/// before returning the part.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LoftWall {
    /// The wall, in mm, measured along the surface normal.
    pub thickness: f64,
    /// Whether the bottom section is left open — the wall ends in a flat
    /// ring, the way a lampshade or a sleeve does — or closed by a floor
    /// `thickness` deep.
    #[serde(default, skip_serializing_if = "WallEnd::is_open")]
    pub bottom: WallEnd,
    #[serde(default, skip_serializing_if = "WallEnd::is_open")]
    pub top: WallEnd,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallEnd {
    #[default]
    Open,
    Closed,
}

impl WallEnd {
    pub fn is_open(&self) -> bool {
        *self == WallEnd::Open
    }
}

/// The XY box over a loft's sections, as `(min, max)`: every outline's own
/// bounds and every apex point. `resolved` is [`Op::validate_loft`]'s answer.
pub fn loft_extent(sections: &[LoftSection], resolved: &[Option<Section>]) -> ([f64; 2], [f64; 2]) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (section, outline) in sections.iter().zip(resolved) {
        let (a, b) = match (outline, section.point) {
            (Some(outline), _) => outline.bounds(),
            (None, Some(p)) => (p, p),
            (None, None) => continue,
        };
        lo = [lo[0].min(a[0]), lo[1].min(a[1])];
        hi = [hi[0].max(b[0]), hi[1].max(b[1])];
    }
    (lo, hi)
}

/// The box an [`Op::SurfaceLoft`] promises to stay in, as `(min, max)`:
/// its curves' own box, and for a smooth surface that box widened by the
/// furthest one curve's box moves from the next's. A smooth surface through
/// curves that turn or swell between them reaches past both — its extreme
/// lies between the curves, not on one — by less than the step it takes;
/// the backend measures the built surface against this and refuses past it.
pub fn surface_loft_extent(sections: &[CurveSection], resolved: &[Section], smooth: bool) -> (V3, V3) {
    let boxes: Vec<([f64; 2], [f64; 2])> = resolved.iter().map(Section::bounds).collect();
    surface_loft_extent_of(sections, &boxes, smooth)
}

/// [`surface_loft_extent`] from each curve's box as the backend built it: a
/// fitted curve can reach past its points between two of them.
pub fn surface_loft_extent_of(sections: &[CurveSection], boxes: &[([f64; 2], [f64; 2])], smooth: bool) -> (V3, V3) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (a, b) in boxes {
        lo = [lo[0].min(a[0]), lo[1].min(a[1])];
        hi = [hi[0].max(b[0]), hi[1].max(b[1])];
    }
    let step = if smooth {
        boxes
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                [a.0[0] - b.0[0], a.0[1] - b.0[1], a.1[0] - b.1[0], a.1[1] - b.1[1]]
                    .iter()
                    .fold(0.0f64, |m, d| m.max(d.abs()))
            })
            .fold(0.0, f64::max)
    } else {
        0.0
    };
    (
        V3::new(lo[0] - step, lo[1] - step, sections[0].z),
        V3::new(hi[0] + step, hi[1] + step, sections[sections.len() - 1].z),
    )
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One resolved piece of an [`Op::Sweep`] spine: a straight run between two
/// trimmed path points, or a bend arc given by three points on it.
#[derive(Debug, Clone, Copy)]
pub enum SpinePiece {
    Run { from: V3, to: V3 },
    Bend { from: V3, mid: V3, to: V3 },
}

/// A helical [`Op::Sweep`] spine about +Z, centred on the origin like every
/// primitive: it starts at `(radius, 0, -height / 2)` and ends at `height / 2`,
/// `height = pitch * turns`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Helix {
    /// Distance from the axis to the spine at the start.
    pub radius: f64,
    /// Distance from the axis at the end; the radius changes linearly with
    /// the turn angle, which is a conical helix — a spiral horn. Omitted means
    /// `radius`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_radius: Option<f64>,
    /// Rise along +Z per full turn.
    pub pitch: f64,
    /// Number of turns; need not be whole.
    pub turns: f64,
    #[serde(default, skip_serializing_if = "Hand::is_right")]
    pub hand: Hand,
}

/// Which way a [`Helix`] winds: right-handed turns anticlockwise seen from +Z
/// as it rises, which is a standard thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hand {
    #[default]
    Right,
    Left,
}

impl Hand {
    fn is_right(&self) -> bool {
        *self == Hand::Right
    }
}

/// How an [`Op::Thread`] ends. Squared off, the tooth's 30° flank meets the
/// flat at a knife edge. Both cones are 45°, which leaves 75° there.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ThreadEnd {
    #[default]
    Square,
    /// An external thread's end turned down to [`ThreadForm::land_radius`],
    /// just inside the root, as ISO 4753 draws a chamfered end.
    Chamfer,
    /// An internal thread's mouth opened to [`ThreadForm::mouth_radius`] at
    /// the height `face`, the cone running on past it to the cutter's end.
    Countersink { face: f64 },
}

impl ThreadEnd {
    pub fn is_square(&self) -> bool {
        *self == ThreadEnd::Square
    }
}

/// The ISO 68-1 basic profile of an [`Op::Thread`], as the kernel sweeps it.
///
/// `H = √3/2 · P` is the fundamental triangle's height. The basic minor
/// radius is `d/2 − 5H/8`; the tooth is `3P/4` wide there and `P/8` wide at
/// `d/2`. `shift` moves all of it radially. The swept tooth runs its flanks a
/// further `P/8` into the core so the union with it never meets the core's
/// surface along a tooth edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreadForm {
    pub diameter: f64,
    pub pitch: f64,
    pub shift: f64,
    pub hand: Hand,
}

/// The most turns one [`Op::Thread`] builds: 200 turns of M3 take 8 s of the
/// worker's 20 s deadline, 400 turns 13 s.
pub const THREAD_MAX_TURNS: f64 = 200.0;

impl ThreadForm {
    pub fn fundamental_height(&self) -> f64 {
        3f64.sqrt() / 2.0 * self.pitch
    }

    /// Radial depth of the basic profile, `5H/8`.
    pub fn depth(&self) -> f64 {
        5.0 * self.fundamental_height() / 8.0
    }

    pub fn minor_radius(&self) -> f64 {
        self.diameter / 2.0 - self.depth() + self.shift
    }

    pub fn major_radius(&self) -> f64 {
        self.diameter / 2.0 + self.shift
    }

    /// Radius of the flat a chamfered end leaves: `P/16` inside the root, so
    /// the cone never meets the core along the end's own edge.
    pub fn land_radius(&self) -> f64 {
        self.minor_radius() - self.pitch / 16.0
    }

    /// Radius a countersunk mouth opens to at its face, `P/16` past the major.
    pub fn mouth_radius(&self) -> f64 {
        self.major_radius() + self.pitch / 16.0
    }

    /// Radius of the swept tooth's inner face, inside the core.
    pub fn tooth_root_radius(&self) -> f64 {
        self.minor_radius() - self.pitch / 8.0
    }

    /// Half the swept tooth's axial width at [`Self::tooth_root_radius`].
    pub fn tooth_root_half_width(&self) -> f64 {
        3.0 * self.pitch / 8.0 + self.pitch / 8.0 / 3f64.sqrt()
    }

    /// Half the crest flat, `P/16`.
    pub fn crest_half_width(&self) -> f64 {
        self.pitch / 16.0
    }

    /// The first whole-pitch height at or below `from` less one pitch, and
    /// the whole number of turns from there to one pitch past `to`: the
    /// tooth the kernel sweeps before squaring it off.
    pub fn sweep_span(&self, from: f64, to: f64) -> (f64, i32) {
        let first = (from / self.pitch).floor() - 1.0;
        let last = (to / self.pitch).ceil() + 1.0;
        (first * self.pitch, (last - first) as i32)
    }

    /// The solid's volume over `length`, in closed form. A horizontal slice of
    /// a screw-symmetric solid is the same area at every height, so the volume
    /// is that area times the length; one pitch of it is the tooth section
    /// revolved once, `2π ∫ r w(r) dr` with `w` the tooth's width at `r`.
    pub fn volume(&self, length: f64) -> f64 {
        let (a, h) = (self.minor_radius(), self.depth());
        let (b1, b2) = (0.75 * self.pitch, self.pitch / 8.0);
        let k = (b2 - b1) / h;
        let moment = a * b1 * h + a * k * h * h / 2.0 + b1 * h * h / 2.0 + k * h * h * h / 3.0;
        std::f64::consts::PI * a * a * length + 2.0 * std::f64::consts::PI * moment * length / self.pitch
    }

    /// The tooth's width at radius `r` as a share of the pitch: how much of a
    /// circle of that radius is material, at any height. 1 inside the root.
    fn filled(&self, r: f64) -> f64 {
        let (root, crest) = (self.minor_radius(), self.major_radius());
        if r <= root {
            1.0
        } else if r >= crest {
            0.0
        } else {
            0.75 + (r - root) / (crest - root) * (0.125 - 0.75)
        }
    }

    /// What its two ends add to or take from [`Self::volume`], in closed form.
    ///
    /// A 45° cone crosses a vertical line at radius `r` over a length linear in
    /// `r`, and round that circle the thread fills the same share at every
    /// height, so each end is `2π ∫ r ℓ(r) f(r) dr`, `f` being [`Self::filled`]
    /// for a chamfer and what it leaves empty for a countersink. Cones that
    /// meet in a short thread share the line, so `ℓ` stops at the whole length.
    pub fn ends_volume(&self, from: f64, to: f64, bottom: ThreadEnd, top: ThreadEnd) -> f64 {
        let length = to - from;
        let (land, mouth) = (self.land_radius(), self.mouth_radius());
        let past_face = |end: ThreadEnd, at: f64| match end {
            ThreadEnd::Countersink { face } => (at - face).abs(),
            _ => 0.0,
        };
        let ends = [(bottom, past_face(bottom, from)), (top, past_face(top, to))];
        let opens = ends.iter().any(|(end, _)| matches!(end, ThreadEnd::Countersink { .. }));
        let cones_at = |r: f64| -> f64 {
            let one = |(end, past): &(ThreadEnd, f64)| match end {
                ThreadEnd::Square => 0.0,
                ThreadEnd::Chamfer => (r - land).max(0.0),
                ThreadEnd::Countersink { .. } => (mouth + past - r).max(0.0),
            };
            ends.iter().map(one).sum()
        };
        let moment = |r: f64| {
            let share = if opens { self.filled(r) - 1.0 } else { self.filled(r) };
            r * cones_at(r).min(length) * share
        };

        let mut kinks = vec![if opens { self.minor_radius() } else { land }, self.minor_radius(), self.major_radius()];
        if opens {
            kinks.extend(ends.iter().map(|(_, past)| mouth + past));
        }
        kinks.sort_by(f64::total_cmp);
        let meeting: Vec<f64> = kinks
            .windows(2)
            .filter_map(|w| {
                let (a, b) = (cones_at(w[0]) - length, cones_at(w[1]) - length);
                (a * b < 0.0).then(|| w[0] + (w[1] - w[0]) * a / (a - b))
            })
            .collect();
        kinks.extend(meeting);
        kinks.sort_by(f64::total_cmp);
        // Between two kinks the moment is a cubic, which two-point Gauss
        // integrates exactly, and from inside: the tooth's width jumps at the kinks.
        let total: f64 = kinks
            .windows(2)
            .map(|w| {
                let (middle, half) = ((w[0] + w[1]) / 2.0, (w[1] - w[0]) / 2.0);
                let aside = half / 3f64.sqrt();
                half * (moment(middle - aside) + moment(middle + aside))
            })
            .sum();
        -2.0 * std::f64::consts::PI * total
    }

    /// Check how an [`Op::Thread`] ends against the thread it ends.
    pub fn validate_ends(&self, from: f64, to: f64, bottom: ThreadEnd, top: ThreadEnd) -> anyhow::Result<()> {
        let ends = [bottom, top];
        if ends.contains(&ThreadEnd::Chamfer) && ends.iter().any(|e| matches!(e, ThreadEnd::Countersink { .. })) {
            anyhow::bail!("a thread is a rod, whose ends are a chamfer, or a hole's cutter, whose ends are a countersink; this one has one of each");
        }
        for (end, name) in [(bottom, "bottom"), (top, "top")] {
            if let ThreadEnd::Countersink { face } = end {
                if !face.is_finite() || face < from || face > to {
                    anyhow::bail!("a thread's {name} countersink opens at z = {face}, outside the thread's own z = {from} to {to}");
                }
            }
        }
        Ok(())
    }

    /// Check an [`Op::Thread`]'s fields together.
    pub fn validate(&self, from: f64, to: f64) -> anyhow::Result<()> {
        let ThreadForm { diameter, pitch, shift, .. } = *self;
        if ![diameter, pitch, shift, from, to].iter().all(|v| v.is_finite()) {
            anyhow::bail!("a thread needs finite numbers; got diameter {diameter}, pitch {pitch}, shift {shift}, from {from}, to {to}");
        }
        if diameter <= 0.0 || pitch <= 0.0 {
            anyhow::bail!("a thread needs a positive diameter and pitch; got diameter {diameter}, pitch {pitch}");
        }
        if to <= from {
            anyhow::bail!("a thread runs from z = {from} to z = {to}, which is no length. Give `to` above `from`");
        }
        if shift.abs() >= self.depth() / 2.0 {
            anyhow::bail!(
                "a clearance of {:.3} mm on a thread of pitch {pitch} is half its {:.3} mm tooth depth or more, and a bolt and nut that far apart would not hold. Keep the clearance under {:.3} mm; 0.1 to 0.2 mm is the usual range for a printed thread",
                shift.abs(),
                self.depth(),
                self.depth() / 2.0
            );
        }
        if self.tooth_root_radius() <= 0.0 {
            anyhow::bail!(
                "a thread of diameter {diameter} and pitch {pitch} has its root at radius {:.3} mm, through its own axis. Use a finer pitch or a larger diameter",
                self.tooth_root_radius()
            );
        }
        let turns = (to - from) / pitch;
        if turns > THREAD_MAX_TURNS {
            anyhow::bail!(
                "a thread of {turns:.0} turns is past the {THREAD_MAX_TURNS:.0} this kernel builds in one piece. Thread only the length that engages, and draw the rest as a plain cylinder"
            );
        }
        Ok(())
    }
}

impl Helix {
    pub fn end_radius(&self) -> f64 {
        self.end_radius.unwrap_or(self.radius)
    }

    pub fn height(&self) -> f64 {
        self.pitch * self.turns
    }
}

/// An [`Op::Sweep`]'s section, whichever way it was given.
#[derive(Debug, Clone)]
pub enum SweepSection {
    Outline(Section),
    Circle(f64),
}

impl SweepSection {
    /// The farthest the section reaches from the spine, at scale 1.
    pub fn reach(&self) -> f64 {
        match self {
            Self::Outline(section) => section.reach(),
            Self::Circle(r) => *r,
        }
    }

    /// The farthest the section reaches along the in-plane direction `(dx, dy)`.
    fn reach_along(&self, dx: f64, dy: f64) -> f64 {
        match self {
            Self::Outline(section) => section.extent_along([dx, dy]).max(0.0),
            Self::Circle(r) => r * dx.hypot(dy),
        }
    }

    /// The section's extent along its own +Y: `(lowest, highest)`.
    fn y_extent(&self) -> (f64, f64) {
        match self {
            Self::Outline(section) => {
                let (lo, hi) = section.bounds();
                (lo[1], hi[1])
            }
            Self::Circle(r) => (-r, *r),
        }
    }
}

/// The spine an [`Op::Sweep`] resolved to.
#[derive(Debug, Clone)]
pub enum SweepSpine {
    Path(Vec<SpinePiece>),
    Helix(Helix),
    Spline(BSpline<3>),
}

/// How far a sweep's spine turns tighter than `reach` anywhere along it, as
/// the smallest radius of curvature and the parameter it occurs at: sampled
/// per knot span and refined by golden section around the tightest sample.
pub fn tightest_bend(curve: &BSpline<3>) -> (f64, f64) {
    let radius_at = |t: f64| {
        let d = curve.derivatives(t, 2);
        let (v, a) = (nalgebra::Vector3::from(d[1]), nalgebra::Vector3::from(d[2]));
        let speed = v.norm();
        let bend = v.cross(&a).norm();
        if bend <= 1e-300 { f64::INFINITY } else { speed * speed * speed / bend }
    };
    let mut best = (f64::INFINITY, 0.0);
    for (lo, hi) in curve.spans() {
        const SAMPLES: usize = 64;
        let step = (hi - lo) / SAMPLES as f64;
        let (mut worst_t, mut worst) = (lo, f64::INFINITY);
        for i in 0..=SAMPLES {
            let t = lo + step * i as f64;
            let r = radius_at(t);
            if r < worst {
                (worst, worst_t) = (r, t);
            }
        }
        let (mut a, mut b) = ((worst_t - step).max(lo), (worst_t + step).min(hi));
        let g = (5f64.sqrt() - 1.0) / 2.0;
        for _ in 0..60 {
            let (c, d) = (b - g * (b - a), a + g * (b - a));
            if radius_at(c) < radius_at(d) { b = d } else { a = c }
        }
        let t = (a + b) / 2.0;
        let r = radius_at(t).min(worst);
        if r < best.0 {
            best = (r, t);
        }
    }
    best
}

fn unit_scale() -> f64 {
    1.0
}

/// Serde helper: an untapered sweep, and a graph written before tapers
/// existed, keep round-tripping unchanged.
fn is_unit_scale(value: &f64) -> bool {
    *value == 1.0
}

/// Move every edge of an anticlockwise convex polygon inward by `distance`, by
/// clipping a generous starting rectangle against each moved edge line.
///
/// `None` when nothing is left — which is the honest answer for a draft steeper
/// than the outline can carry, not an error to be clamped away.
fn clip_inward(points: &[[f64; 2]], distance: f64) -> Option<Vec<[f64; 2]>> {
    let (mut lo, mut hi) = ([f64::MAX, f64::MAX], [f64::MIN, f64::MIN]);
    for [x, y] in points {
        lo = [lo[0].min(*x), lo[1].min(*y)];
        hi = [hi[0].max(*x), hi[1].max(*y)];
    }
    let pad = distance.abs() + 1.0;
    let mut poly = vec![
        [lo[0] - pad, lo[1] - pad],
        [hi[0] + pad, lo[1] - pad],
        [hi[0] + pad, hi[1] + pad],
        [lo[0] - pad, hi[1] + pad],
    ];

    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let len = (ex * ex + ey * ey).sqrt();
        if len < 1e-12 {
            continue;
        }
        // Outward unit normal of an anticlockwise polygon, and the line moved
        // inward by `distance`: inside is `p . n <= offset`.
        let n = [ey / len, -ex / len];
        let offset = a[0] * n[0] + a[1] * n[1] - distance;

        // Sutherland–Hodgman against this one half-plane.
        let mut next: Vec<[f64; 2]> = Vec::with_capacity(poly.len() + 1);
        for j in 0..poly.len() {
            let p = poly[j];
            let q = poly[(j + 1) % poly.len()];
            let dp = p[0] * n[0] + p[1] * n[1] - offset;
            let dq = q[0] * n[0] + q[1] * n[1] - offset;
            if dp <= 0.0 {
                next.push(p);
            }
            if (dp < 0.0 && dq > 0.0) || (dp > 0.0 && dq < 0.0) {
                let t = dp / (dp - dq);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        poly = next;
        if poly.len() < 3 {
            return None;
        }
    }

    // Drop points the clipping left duplicated, then insist on real area: a
    // polygon reduced to a line has three points and no cross-section.
    poly.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if poly.len() >= 3 {
        let first = poly[0];
        let last = poly[poly.len() - 1];
        if (first[0] - last[0]).abs() < 1e-9 && (first[1] - last[1]).abs() < 1e-9 {
            poly.pop();
        }
    }
    if poly.len() < 3 {
        return None;
    }
    let mut area = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        area += a[0] * b[1] - b[0] * a[1];
    }
    (area / 2.0 > 1e-9).then_some(poly)
}

fn full_turn() -> f64 {
    360.0
}

/// Serde helper: an unswept torus is a whole ring, and a graph written before
/// bends existed must keep round-tripping unchanged.
fn is_full_turn(value: &f64) -> bool {
    *value == 360.0
}

/// Serde helper: an absent draft and a zero draft are the same thing, and a
/// graph written before drafts existed must keep round-tripping unchanged.
pub(crate) fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

/// Which section a validation message is talking about.
///
/// The rules are identical for a revolved and an extruded section — closed,
/// convex, enclosing area — and only the words a reader needs differ. Keeping
/// one checker means the two ops can never drift into accepting different
/// polygons, which is the failure the shared selector corpus exists to prevent
/// one layer up.
#[derive(Clone, Copy)]
enum SectionKind {
    Revolve,
    Extrude,
}

impl SectionKind {
    fn op(self) -> &'static str {
        match self {
            Self::Revolve => "revolve",
            Self::Extrude => "extrude",
        }
    }

    fn pair(self) -> &'static str {
        match self {
            Self::Revolve => "[radius, z]",
            Self::Extrude => "[x, y]",
        }
    }

    fn example(self) -> &'static str {
        match self {
            Self::Revolve => "[[0, -5], [4, -5], [0, 5]] for a cone",
            Self::Extrude => "[[-5, -5], [5, -5], [5, 5], [-5, 5]] for a square",
        }
    }

}

/// `text` as a script writes it in quotes, a tag in a call or a message:
/// JSON's escapes, which JavaScript reads the same.
pub fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// The layer `.bridgeHoles()` steps by when the script names none, mm.
pub const BRIDGE_LAYER_MM: f64 = 0.2;

impl Op {
    /// A print trick as a script calls it, `.teardropHoles({ on: "bore" })`;
    /// `None` for any other op. `up` is left out: the graph cannot tell an
    /// `up` written in the call from one `.printedUp()` gave it.
    pub fn print_trick_call(&self) -> Option<String> {
        let (method, on, flat, layer) = match self {
            Op::TeardropHoles { on, flat, .. } => ("teardropHoles", on, *flat, None),
            Op::BridgeHoles { on, layer, .. } => ("bridgeHoles", on, false, Some(*layer).filter(|layer| *layer != BRIDGE_LAYER_MM)),
            _ => return None,
        };
        let quoted: Vec<String> = on.iter().map(|tag| js_string(tag)).collect();
        let mut options = Vec::new();
        match quoted.as_slice() {
            [] => {}
            [one] => options.push(format!("on: {one}")),
            many => options.push(format!("on: [{}]", many.join(", "))),
        }
        if flat {
            options.push("flat: true".to_string());
        }
        if let Some(layer) = layer {
            options.push(format!("layer: {layer}"));
        }
        Some(if options.is_empty() { format!(".{method}()") } else { format!(".{method}({{ {} }})", options.join(", ")) })
    }

    /// Check a [`Op::Revolve`] profile and resolve it; `area` is signed,
    /// positive anticlockwise in the (radius, z) plane.
    ///
    /// Called before anything is built, because every rejected case here is
    /// one that produces a *plausible* solid rather than an error — a profile
    /// crossing the axis sweeps through itself. For a curve the check reads
    /// its control points, which contain it, so a curve that only a control
    /// point takes past the axis is refused too.
    pub fn validate_profile(profile: &[SectionEntry]) -> anyhow::Result<Section> {
        for (i, entry) in profile.iter().enumerate() {
            if let SectionEntry::Point([r, _]) = entry {
                if *r < 0.0 {
                    anyhow::bail!(
                        "revolve profile point {i} has radius {r}, which is left of the axis. A profile that crosses the axis sweeps through itself; mirror it so every radius is >= 0"
                    );
                }
            }
        }
        let section = Self::validate_section(profile, SectionKind::Revolve)?;
        let leftmost = section.leftmost();
        section.outset_clears_the_axis("revolve", "profile", "at least that much further from the axis, or, for a wall round a turned part, revolve the larger section")?;
        match section.inset {
            // The inset lies `by` inside its outline, so the outline may reach
            // `by` past the axis; where the inset itself lands is the
            // kernel's to measure, on the wire it built.
            Some(by) if by > 0.0 && leftmost + by < -1e-9 => anyhow::bail!(
                "revolve profile's inset outline reaches radius {leftmost:.4}, which an inset of {by} leaves at {:.4}, left of the axis. A profile that crosses the axis sweeps through itself; an outline for a turned wall may reach at most `by` past the axis, so that its inset lands on it",
                leftmost + by
            ),
            Some(_) => {}
            None if leftmost < -1e-9 => anyhow::bail!(
                "revolve profile reaches radius {leftmost:.4}, left of the axis: an arc bulges past it or a curve's control point lies there. A profile that crosses the axis sweeps through itself; keep every arc and control point at radius >= 0"
            ),
            None => {}
        }
        Ok(section)
    }

    /// Check an [`Op::Extrude`] profile and resolve it.
    ///
    /// Same rules as a revolve section minus the axis: an extruded outline may
    /// sit anywhere in XY, including across the origin.
    pub fn validate_outline(profile: &[SectionEntry]) -> anyhow::Result<Section> {
        Self::validate_section(profile, SectionKind::Extrude)
    }

    /// Check a [`Op::Torus`]'s radii.
    ///
    /// `minor >= major` is the spindle torus, which passes through its own axis
    /// and encloses a lens-shaped double region, which is not what anybody
    /// drawing an O-ring groove meant — so it is refused.
    pub fn validate_torus(major: f64, minor: f64, sweep: f64) -> anyhow::Result<()> {
        if !major.is_finite() || !minor.is_finite() || major <= 0.0 || minor <= 0.0 {
            anyhow::bail!("a torus needs positive major and minor radii; got {major} and {minor}");
        }
        if !sweep.is_finite() || sweep <= 0.0 || sweep > 360.0 {
            anyhow::bail!(
                "a torus sweep of {sweep}° is not an arc; it must be more than 0 and at most 360"
            );
        }
        if minor >= major {
            anyhow::bail!(
                "a torus with minor radius {minor} and major radius {major} passes through its own axis. Keep minor < major, or build the shape as a revolve"
            );
        }
        Ok(())
    }

    /// Check an [`Op::Loft`]'s sections and resolve each: `None` for an apex.
    ///
    /// Validated before the kernel sees it, so an authoring mistake reads as
    /// the mistake it is rather than as a kernel refusal.
    pub fn validate_loft(sections: &[LoftSection], smooth: bool) -> anyhow::Result<Vec<Option<Section>>> {
        if sections.len() < 2 {
            anyhow::bail!(
                "a loft needs at least 2 sections; got {}. Each section is an outline at its own height",
                sections.len()
            );
        }
        let mut resolved = Vec::with_capacity(sections.len());
        for (i, section) in sections.iter().enumerate() {
            if !section.z.is_finite() {
                anyhow::bail!("loft section {i} is at height {}, which is not a height", section.z);
            }
            if i > 0 && section.z <= sections[i - 1].z {
                anyhow::bail!(
                    "loft sections must rise strictly: section {i} is at z = {}, below or level with section {} at z = {}. Reorder them bottom to top, and give coincident sections one outline",
                    section.z,
                    i - 1,
                    sections[i - 1].z
                );
            }
            match (&section.point, section.outline.is_empty()) {
                (Some(point), true) => {
                    if i != 0 && i != sections.len() - 1 {
                        anyhow::bail!(
                            "loft section {i} is a point, but only the first or last section may be one: a wall cannot pass through a point and open out again. Split it into two lofts that meet there"
                        );
                    }
                    if !point[0].is_finite() || !point[1].is_finite() {
                        anyhow::bail!("loft section {i}'s point is not a finite [x, y] pair");
                    }
                    resolved.push(None);
                }
                (None, false) => {
                    let outline = Self::validate_outline(&section.outline)
                        .map_err(|e| anyhow::anyhow!("loft section {i}: {e}"))?;
                    resolved.push(Some(outline));
                }
                (Some(_), false) => anyhow::bail!(
                    "loft section {i} has both an outline and a point; give one: {{ z, outline }} or {{ z, point: [x, y] }}"
                ),
                (None, true) => anyhow::bail!(
                    "loft section {i} has neither an outline nor a point; give {{ z, outline: [[x, y], ...] }}"
                ),
            }
        }
        if resolved.iter().all(Option::is_none) {
            anyhow::bail!("a loft between points alone has no volume; give at least one section an outline");
        }
        // The pairing is by index, taken literally — that is what lets a
        // rotated outline author a twisted wall — so every section must
        // offer the same number of edges to pair. The kernel is not allowed
        // to invent a correspondence.
        let outlines: Vec<(usize, &Section)> =
            resolved.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s))).collect();
        let (first, reference) = outlines[0];
        if outlines.iter().all(|(_, s)| s.is_polygon()) {
            for &(i, _) in &outlines {
                if sections[i].outline.len() != sections[first].outline.len() {
                    anyhow::bail!(
                        "loft sections must all have the same number of outline points, because walls pair vertices by index: section {i} has {}, section {first} has {}. Repeat a vertex (a collinear point is allowed) to make the counts match",
                        sections[i].outline.len(),
                        sections[first].outline.len()
                    );
                }
            }
        } else {
            for &(i, s) in &outlines {
                if s.segments.len() != reference.segments.len() {
                    anyhow::bail!(
                        "loft sections must all have the same number of edges, because walls pair them by index, a straight edge, an arc or a curve each counting one (a rounded corner adds an arc): section {i} has {}, section {first} has {}. Split an edge with an extra corner — a circle is two or more arcs between corners — to make the counts match",
                        s.segments.len(),
                        reference.segments.len()
                    );
                }
            }
        }
        if !smooth {
            Self::refuse_folded_walls(sections, &resolved)?;
        }
        Ok(resolved)
    }

    /// Check a loft's `wall` against its resolved sections: a wall needs
    /// every section to be one closed `{ fit }` over the same number of
    /// points, and room for its floors.
    pub fn validate_loft_wall(
        sections: &[LoftSection],
        resolved: &[Option<Section>],
        wall: &LoftWall,
    ) -> anyhow::Result<()> {
        if !(wall.thickness.is_finite() && wall.thickness > 0.0) {
            anyhow::bail!("a loft's wall is {} mm; give a positive thickness in mm", wall.thickness);
        }
        let mut count = None;
        for (i, section) in resolved.iter().enumerate() {
            let Some(section) = section else {
                anyhow::bail!(
                    "loft section {i} is a point, and a walled loft has an inside that a point would close: end the loft on an outline and close that end with `top: \"closed\"` or `bottom: \"closed\"`"
                );
            };
            let points = match (section.inset, section.segments.as_slice()) {
                (None, [crate::section::Segment::Fit { points, closed: true, .. }]) => points.len(),
                _ => anyhow::bail!(
                    "loft section {i} is not one closed {{ fit: points, tolerance }}, and a walled loft takes only those: the kernel steps the sampled points inward to make the inside, and fits both skins on one set of knots so they stay a wall apart. Sample the outline into points and give it as [{{ fit: points, tolerance }}]; for corners and arcs, cut a loft of each section's inset from the solid loft instead"
                ),
            };
            if points < 8 {
                anyhow::bail!(
                    "loft section {i} is fitted through {points} points, and a walled loft fits each section on at least four spans, which takes 8 points or more; sample the outline more densely"
                );
            }
            match count {
                None => count = Some(points),
                Some(first) if first != points => anyhow::bail!(
                    "loft section {i} is fitted through {points} points and section 0 through {first}; a walled loft pairs the points by index across sections, so resample every section to the same count"
                ),
                Some(_) => {}
            }
        }
        let height = sections[sections.len() - 1].z - sections[0].z;
        let floors = [wall.bottom, wall.top].iter().filter(|end| !end.is_open()).count() as f64;
        if floors * wall.thickness >= height {
            anyhow::bail!(
                "a loft {height} mm tall has no room inside for {floors} closed end{} {} mm thick; thin the wall or open an end",
                if floors > 1.0 { "s" } else { "" },
                wall.thickness
            );
        }
        Ok(())
    }

    /// Refuse a ruled loft whose walls between two polygon sections pass
    /// through each other, at the height and corner where they first meet;
    /// see `loft_walls`.
    fn refuse_folded_walls(sections: &[LoftSection], resolved: &[Option<Section>]) -> anyhow::Result<()> {
        for i in 1..sections.len() {
            let (Some(lower), Some(upper)) = (&resolved[i - 1], &resolved[i]) else {
                continue;
            };
            let (Some(a), Some(b)) = (&lower.polygon, &upper.polygon) else {
                continue;
            };
            let Ok(Some(fold)) = crate::loft_walls::ruled_fold(a, b) else {
                continue;
            };
            let z = sections[i - 1].z + fold.t * (sections[i].z - sections[i - 1].z);
            let meets = match fold.on {
                crate::loft_walls::Landing::Edge(e) => format!("corner {} lands on the edge between corners {e} and {}", fold.corner, (e + 1) % a.len()),
                crate::loft_walls::Landing::Corner(c) => format!("corners {} and {c} land on each other", fold.corner),
            };
            anyhow::bail!(
                "the ruled walls between loft sections {} and {i} pass through each other: at z = {z:.3}, where the outline is part way from one to the other, {meets} near [{:.4}, {:.4}], so the loft bounds no single solid. Walls join corner k of one section to corner k of the next, and these pairs cross over. Start section {i}'s outline at the corner that sits above corner 0 of section {}, or add sections between them that turn less at a time",
                i - 1,
                fold.near[0],
                fold.near[1],
                i - 1
            );
        }
        Ok(())
    }

    /// Resolve the curve a surface is made from.
    pub fn validate_curve(curve: &[SectionEntry], closed: bool, what: &str) -> anyhow::Result<Section> {
        section::resolve_curve(curve, closed, what).map_err(|e| anyhow::anyhow!(e))
    }

    pub fn validate_surface_extrude(curve: &[SectionEntry], closed: bool, height: f64) -> anyhow::Result<Section> {
        if !(height.is_finite() && height > 0.0) {
            anyhow::bail!("a surface extrusion is {height} mm long; give a positive length in mm");
        }
        Self::validate_curve(curve, closed, "surfaceExtrude curve")
    }

    /// A revolved curve is checked against the axis as a revolve profile is:
    /// a curve crossing it sweeps through itself.
    pub fn validate_surface_revolve(curve: &[SectionEntry], closed: bool, degrees: f64) -> anyhow::Result<Section> {
        if !(degrees.is_finite() && degrees > 0.0 && degrees <= 360.0) {
            anyhow::bail!("a surface revolution of {degrees}° is not a turn; give more than 0 and at most 360");
        }
        for (i, entry) in curve.iter().enumerate() {
            if let SectionEntry::Point([r, _]) = entry {
                if *r < 0.0 {
                    anyhow::bail!(
                        "surfaceRevolve curve point {i} has radius {r}, left of the axis. A curve that crosses the axis sweeps through itself; keep every radius >= 0"
                    );
                }
            }
        }
        let section = Self::validate_curve(curve, closed, "surfaceRevolve curve")?;
        let leftmost = section.leftmost();
        section.outset_clears_the_axis("surfaceRevolve", "curve", "further from the axis")?;
        if leftmost < -1e-9 {
            anyhow::bail!(
                "surfaceRevolve curve reaches radius {leftmost:.4}, left of the axis: an arc bulges past it or a curve's control point lies there. Keep every arc and control point at radius >= 0"
            );
        }
        Ok(section)
    }

    /// Curves pair by index, as a loft's outlines do, so every curve must
    /// resolve to the same number of pieces.
    pub fn validate_surface_loft(sections: &[CurveSection], closed: bool) -> anyhow::Result<Vec<Section>> {
        if sections.len() < 2 {
            anyhow::bail!("a surface loft needs at least 2 curves; got {}. Each is {{ z, curve }}", sections.len());
        }
        let mut resolved: Vec<Section> = Vec::with_capacity(sections.len());
        for (i, section) in sections.iter().enumerate() {
            if !section.z.is_finite() {
                anyhow::bail!("surfaceLoft curve {i} is at height {}, which is not a height", section.z);
            }
            if i > 0 && section.z <= sections[i - 1].z {
                anyhow::bail!(
                    "surfaceLoft curves must rise strictly: curve {i} is at z = {}, below or level with curve {} at z = {}",
                    section.z,
                    i - 1,
                    sections[i - 1].z
                );
            }
            let curve = Self::validate_curve(&section.curve, closed, &format!("surfaceLoft curve {i}"))?;
            if let Some(first) = resolved.first() {
                if curve.segments.len() != first.segments.len() {
                    anyhow::bail!(
                        "surfaceLoft curves must all have the same number of pieces, because the surface pairs them by index — a straight edge, an arc or a curve each count one: curve {i} has {}, curve 0 has {}. Split a piece with an extra corner to make the counts match",
                        curve.segments.len(),
                        first.segments.len()
                    );
                }
            }
            resolved.push(curve);
        }
        Ok(resolved)
    }

    pub fn validate_surface_sweep(
        curve: &[SectionEntry],
        closed: bool,
        path: &[V3],
        bend: f64,
        helix: Option<&Helix>,
        spline: &[V3],
    ) -> anyhow::Result<(SweepSection, SweepSpine)> {
        let section = SweepSection::Outline(Self::validate_curve(curve, closed, "surfaceSweep curve")?);
        let spines = [!path.is_empty(), helix.is_some(), !spline.is_empty()];
        match spines.iter().filter(|given| **given).count() {
            0 => anyhow::bail!("a surface sweep needs a spine: a `path` of points, a `helix` or a `spline`"),
            1 => {}
            _ => anyhow::bail!("a surface sweep follows one spine — a `path`, a `helix` or a `spline` — not several"),
        }
        let spine = match helix {
            Some(helix) => {
                if bend != 0.0 {
                    anyhow::bail!("a helical sweep has no corners to bend; drop the bend");
                }
                Self::validate_helix(helix, &section, 1.0)?;
                SweepSpine::Helix(*helix)
            }
            None if !spline.is_empty() => {
                if bend != 0.0 {
                    anyhow::bail!("a spline sweep has no corners to bend; drop the bend option");
                }
                SweepSpine::Spline(Self::spline_spine(spline, section.reach())?)
            }
            None => SweepSpine::Path(Self::path_spine(&section, path, bend, 1.0)?),
        };
        Ok((section, spine))
    }

    pub fn validate_stitch(children: &[NodeId], tolerance: f64) -> anyhow::Result<()> {
        if children.is_empty() {
            anyhow::bail!("stitchSurfaces needs at least one surface");
        }
        if !(tolerance.is_finite() && tolerance > 0.0 && tolerance <= STITCH_MAX_TOLERANCE_MM) {
            anyhow::bail!(
                "a stitch tolerance of {tolerance} mm is outside what sewing can honestly close: give more than 0 and at most {STITCH_MAX_TOLERANCE_MM} mm. A wider gap is a gap to model shut, with a patch or a longer surface"
            );
        }
        Ok(())
    }

    /// Whether a loft that passed [`Op::validate_loft`] can still have walls
    /// that cross: the core proves ruled walls between polygons simple and
    /// walls running to a point simple, and nothing else.
    pub fn loft_walls_unproven(sections: &[LoftSection], resolved: &[Option<Section>], smooth: bool) -> bool {
        if smooth {
            return true;
        }
        (1..sections.len()).any(|i| match (&resolved[i - 1], &resolved[i]) {
            (Some(lower), Some(upper)) => match (&lower.polygon, &upper.polygon) {
                (Some(a), Some(b)) => crate::loft_walls::ruled_fold(a, b).is_err(),
                _ => true,
            },
            _ => false,
        })
    }

    pub fn validate_trim(tool: Option<NodeId>, plane: Option<&TrimPlane>, keep: TrimKeep) -> anyhow::Result<()> {
        match (tool, plane) {
            (Some(_), Some(_)) => anyhow::bail!("a trim cuts with one tool: a shape or a plane, not both"),
            (None, None) => anyhow::bail!("a trim needs a tool: a shape, or {{ plane: {{ point, normal }} }}"),
            (None, Some(plane)) => {
                let n = plane.normal;
                if !(n.length().is_finite() && n.length() > 1e-12) || ![plane.point.x, plane.point.y, plane.point.z].iter().all(|v| v.is_finite()) {
                    anyhow::bail!("a trim plane needs a finite point and a non-zero normal");
                }
                if !matches!(keep, TrimKeep::Above | TrimKeep::Below | TrimKeep::Both) {
                    anyhow::bail!(
                        "a plane has two sides, above (where its normal points) and below: keep \"above\", \"below\" or \"both\", not \"{}\"",
                        keep.name()
                    );
                }
            }
            (Some(_), None) => {
                if matches!(keep, TrimKeep::Above | TrimKeep::Below) {
                    anyhow::bail!(
                        "\"{}\" is a side of a plane; a solid tool keeps \"inside\" or \"outside\", a surface tool \"front\" (its normal side) or \"back\", and either keeps \"both\"",
                        keep.name()
                    );
                }
            }
        }
        Ok(())
    }

    pub fn validate_thicken(thickness: f64) -> anyhow::Result<()> {
        if !(thickness.is_finite() && thickness > 0.0) {
            anyhow::bail!("thicken takes a positive thickness in mm; got {thickness}");
        }
        Ok(())
    }

    pub fn validate_offset_surface(distance: f64) -> anyhow::Result<()> {
        if !(distance.is_finite() && distance != 0.0) {
            anyhow::bail!("offsetSurface moves a surface by a distance in mm, positive along its normal, negative against it; got {distance}");
        }
        Ok(())
    }

    /// Resolve an [`Op::Sweep`] path into runs and bend arcs, refusing what
    /// cannot be built.
    ///
    /// The corner math is the same as `pipe()`'s in the DSL — trim each leg
    /// back by `bend * tan(turn / 2)` and join the tangent points with an arc —
    /// and it lives here so the graph refuses exactly what the backend cannot
    /// build, with the same numbers in the message.
    pub fn sweep_spine(
        profile: &[SectionEntry],
        path: &[V3],
        bend: f64,
    ) -> anyhow::Result<Vec<SpinePiece>> {
        let section = Self::validate_outline(profile)?;
        Self::path_spine(&SweepSection::Outline(section), path, bend, 1.0)
    }

    /// Check every field of an [`Op::Sweep`] together and resolve its section
    /// and spine — the one entry point the kernel and the bounds call, so
    /// they refuse the same sweeps with the same words.
    #[allow(clippy::too_many_arguments)]
    pub fn validate_sweep(
        profile: &[SectionEntry],
        circle: f64,
        path: &[V3],
        bend: f64,
        helix: Option<&Helix>,
        spline: &[V3],
        taper: f64,
    ) -> anyhow::Result<(SweepSection, SweepSpine)> {
        let section = match (profile.is_empty(), circle) {
            (false, c) if c == 0.0 => SweepSection::Outline(Self::validate_outline(profile)?),
            (true, c) if c.is_finite() && c > 0.0 => SweepSection::Circle(c),
            (true, c) if c == 0.0 => anyhow::bail!(
                "a sweep needs a section: a `profile` outline, or a `circle` radius for a round one"
            ),
            (true, c) => anyhow::bail!("a sweep's round section has radius {c}, which is not a radius"),
            (false, _) => anyhow::bail!(
                "a sweep takes one section — a `profile` outline or a `circle` radius, not both"
            ),
        };
        if !taper.is_finite() || taper <= 0.0 {
            anyhow::bail!(
                "a sweep taper of {taper} is not a scale. It is the section's size at the end of the spine relative to its start, and must be more than 0 — a section scaled to nothing cannot close a solid; end on a small scale such as 0.05 for a point"
            );
        }
        // A tapered section is never larger than its bigger end.
        let grow = taper.max(1.0);
        let spines = [!path.is_empty(), helix.is_some(), !spline.is_empty()];
        if spines.iter().filter(|given| **given).count() > 1 {
            anyhow::bail!(
                "a sweep follows one spine — a `path` of points, a `helix` or a `spline` — not several; drop all but one"
            );
        }
        let spine = match helix {
            Some(helix) => {
                if bend != 0.0 {
                    anyhow::bail!(
                        "a helical sweep has no corners to bend; drop the bend to sweep along the helix"
                    );
                }
                Self::validate_helix(helix, &section, taper)?;
                SweepSpine::Helix(*helix)
            }
            None if !spline.is_empty() => {
                if bend != 0.0 {
                    anyhow::bail!("a spline sweep has no corners to bend; drop the bend option");
                }
                SweepSpine::Spline(Self::spline_spine(spline, section.reach() * grow)?)
            }
            None => SweepSpine::Path(Self::path_spine(&section, path, bend, grow)?),
        };
        Ok((section, spine))
    }

    /// The smooth spine through `points`, refused where it bends tighter
    /// than the section reaches, which would sweep the inside of the bend
    /// through itself.
    fn spline_spine(points: &[V3], reach: f64) -> anyhow::Result<BSpline<3>> {
        if points.len() < 3 {
            anyhow::bail!(
                "a spline sweep path needs at least 3 points to curve through; got {}. A straight run is a path of 2 points",
                points.len()
            );
        }
        if let Some(i) = points.iter().position(|p| !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite()) {
            anyhow::bail!("spline sweep path point {i} is not a finite [x, y, z] triple");
        }
        let raw: Vec<[f64; 3]> = points.iter().map(|p| [p.x, p.y, p.z]).collect();
        let curve = section::interpolate(&raw, None, None).map_err(|e| anyhow::anyhow!("sweep path: {e}"))?;
        let (tightest, t) = tightest_bend(&curve);
        if tightest <= reach + 1e-9 {
            let at = curve.point(t);
            anyhow::bail!(
                "the spline path bends to a radius of {tightest:.2} mm near ({:.2}, {:.2}, {:.2}), inside the section's own {reach:.2} mm reach, so the inside of that bend would sweep through itself. Spread the path's points further apart there, or use a smaller section",
                at[0], at[1], at[2]
            );
        }
        Ok(curve)
    }

    /// Refuse a helix that is not one, or that sweeps its section through the
    /// axis or through its own neighbouring turn.
    ///
    /// On a helix the radius and the taper's scale are both linear in the turn
    /// angle — the scale follows the spine's curve parameter, which the helix
    /// is built to keep proportional to that angle — so the axis needs
    /// checking only at the two ends, and a horn that narrows no faster than
    /// its section shrinks is accepted.
    fn validate_helix(helix: &Helix, section: &SweepSection, taper: f64) -> anyhow::Result<()> {
        let Helix { radius, pitch, turns, .. } = *helix;
        let end = helix.end_radius();
        for (name, value) in [("radius", radius), ("end radius", end), ("pitch", pitch), ("turns", turns)] {
            if !value.is_finite() || value <= 0.0 {
                anyhow::bail!(
                    "a helix {name} of {value} must be more than 0{}",
                    if name == "pitch" {
                        ". A flat spiral (pitch 0) is not a helix this sweep can build; a single flat ring is a torus()"
                    } else {
                        ""
                    }
                );
            }
        }
        let reach = section.reach();
        let radius_at = |s: f64| radius + (end - radius) * s;
        let scale_at = |s: f64| 1.0 + (taper - 1.0) * s;
        // The section crossing the axis sweeps through itself, and so does the
        // inner side of a coil tighter than the section: a helix's radius of
        // curvature is never less than its radius.
        for (at, s) in [("start", 0.0), ("end", 1.0)] {
            let (r, rho) = (radius_at(s), reach * scale_at(s));
            if rho >= r - 1e-9 {
                anyhow::bail!(
                    "at its {at} the swept section reaches {rho:.2} mm from the helix, but the helix is only {r} mm from its axis there, so the section would sweep through the axis and itself. Use a helix radius above {rho:.2} mm at the {at}, a smaller section, or a smaller taper"
                );
            }
        }
        // Consecutive turns stand `pitch` apart along the axis. The section is
        // perpendicular to the spine, so its height in the axial plane is its
        // Y extent stretched by the helix's slope, and a little more on the
        // coil's inside: `1 + c² / (r (r - reach))` bounds both.
        if turns > 1.0 {
            let c = pitch / (2.0 * std::f64::consts::PI);
            let (lo, hi) = section.y_extent();
            let half = |s: f64, extent: f64| {
                let (r, g) = (radius_at(s), scale_at(s));
                extent.max(0.0) * g * (1.0 + c * c / (r * (r - reach * g)))
            };
            const STEPS: usize = 256;
            let span = 1.0 - 1.0 / turns;
            let needed = (0..=STEPS)
                .map(|i| {
                    let s = span * i as f64 / STEPS as f64;
                    half(s, hi) + half(s + 1.0 / turns, -lo)
                })
                .fold(0.0f64, f64::max);
            if pitch <= needed + 1e-9 {
                anyhow::bail!(
                    "a helix pitch of {pitch} mm is inside the swept section's own {needed:.2} mm height along the axis, so each turn would sweep through the next. Use a pitch above {needed:.2} mm, a smaller section, or one turn or less"
                );
            }
        }
        Ok(())
    }

    fn path_spine(
        section: &SweepSection,
        path: &[V3],
        bend: f64,
        grow: f64,
    ) -> anyhow::Result<Vec<SpinePiece>> {
        if path.len() < 2 {
            anyhow::bail!("a sweep path needs at least 2 points; got {}", path.len());
        }
        for (i, p) in path.iter().enumerate() {
            if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                anyhow::bail!("sweep path point {i} is not a finite [x, y, z] triple");
            }
        }
        let pts: Vec<nalgebra::Vector3<f64>> = path.iter().map(|p| (*p).into()).collect();
        for i in 0..pts.len() - 1 {
            if (pts[i + 1] - pts[i]).norm() < 1e-9 {
                anyhow::bail!("sweep path points {i} and {} are the same point", i + 1);
            }
        }
        // How far the profile reaches toward a bend's centre. A bend tighter
        // than that sweeps the inner side of the section through itself, which
        // OCCT resolves into a self-intersecting surface rather than an error.
        //
        // On a planar path the profile keeps one axis in the path's plane
        // and one normal to it, so only its extent *in the plane*, on the
        // side the bend turns toward, is in the way: a 200 mm wide strip bends
        // about its width at any radius its 3 mm thickness allows. The frame
        // is the backend's own — +Y as near global +Z as the first run allows
        // — carried along the path, which is what a corrected-Frenet pipe
        // does on a planar spine. A path that leaves its plane falls back to
        // the profile's full reach.
        let full_reach = section.reach() * grow;
        let t0 = (pts[1] - pts[0]).normalize();
        let v_axis = if t0.z.abs() < 1.0 - 1e-9 {
            (nalgebra::Vector3::z() - t0 * t0.z).normalize()
        } else {
            nalgebra::Vector3::y()
        };
        let u_axis = v_axis.cross(&t0);
        let plane_normal = Self::path_plane_normal(&pts);
        let in_plane = plane_normal.map(|normal| {
            let m0 = normal.cross(&t0);
            (m0.dot(&u_axis), m0.dot(&v_axis))
        });
        let reach_toward = |centre: &nalgebra::Vector3<f64>, tangent: &nalgebra::Vector3<f64>| {
            match (plane_normal, in_plane) {
                (Some(normal), Some((dx, dy))) => {
                    let sign = if centre.dot(&normal.cross(tangent)) >= 0.0 { 1.0 } else { -1.0 };
                    section.reach_along(sign * dx, sign * dy) * grow
                }
                _ => full_reach,
            }
        };

        let mut from = pts.clone();
        let mut to: Vec<_> = (0..pts.len()).map(|i| pts[(i + 1).min(pts.len() - 1)]).collect();
        let mut bends: Vec<Option<(nalgebra::Vector3<f64>, nalgebra::Vector3<f64>)>> =
            vec![None; pts.len()];

        for i in 1..pts.len() - 1 {
            let u = (pts[i] - pts[i - 1]).normalize();
            let v = (pts[i + 1] - pts[i]).normalize();
            let turn = u.dot(&v).clamp(-1.0, 1.0).acos();
            if turn < 1e-9 {
                continue; // collinear: no corner
            }
            if std::f64::consts::PI - turn < 1e-9 {
                anyhow::bail!("the sweep path doubles back on itself at point {i}");
            }
            if bend <= 0.0 {
                match section {
                    SweepSection::Outline(_) => anyhow::bail!(
                        "the sweep path turns at point {i}, so it needs a bend radius. Unlike a pipe there is no ball to fill a square corner with — an authored section has no rotationally symmetric stand-in"
                    ),
                    SweepSection::Circle(_) => anyhow::bail!(
                        "the tapered pipe's path turns at point {i}, so it needs a bend radius: the ball that fills a square pipe corner cannot taper. Give {{ bend }} larger than the tube's radius"
                    ),
                }
            }
            let reach = reach_toward(&(v - u), &u);
            if bend <= reach + 1e-9 {
                anyhow::bail!(
                    "a bend radius of {bend} mm is inside the profile's own {reach:.2} mm reach toward the inside of the bend at path point {i}, so the inner side of the bend would sweep through itself. Use a bend radius larger than the profile's extent on that side, or a smaller profile"
                );
            }
            let tangent = bend * (turn / 2.0).tan();
            let before = (pts[i] - pts[i - 1]).norm();
            let after = (pts[i + 1] - pts[i]).norm();
            if tangent > before - 1e-9 || tangent > after - 1e-9 {
                let most = before.min(after) / (turn / 2.0).tan();
                anyhow::bail!(
                    "a bend radius of {bend} does not fit at path point {i}: it needs {tangent:.2} mm of straight either side. The most this corner takes is about {most:.2} mm"
                );
            }
            to[i - 1] = pts[i] - u * tangent;
            from[i] = pts[i] + v * tangent;
            let centre = pts[i] + (v - u).normalize() * (bend / (turn / 2.0).cos());
            // The arc's midpoint, for a three-point construction: on the
            // bisector from the centre towards the corner.
            let mid = centre + (pts[i] - centre).normalize() * bend;
            bends[i] = Some((mid, centre));
        }

        let mut pieces = Vec::new();
        for i in 0..pts.len() - 1 {
            let (a, b) = (from[i], to[i]);
            if (b - a).norm() > 1e-9 {
                pieces.push(SpinePiece::Run {
                    from: V3::new(a.x, a.y, a.z),
                    to: V3::new(b.x, b.y, b.z),
                });
            }
            if let Some((mid, _)) = bends[i + 1] {
                let start = to[i];
                let end = from[i + 1];
                pieces.push(SpinePiece::Bend {
                    from: V3::new(start.x, start.y, start.z),
                    mid: V3::new(mid.x, mid.y, mid.z),
                    to: V3::new(end.x, end.y, end.z),
                });
            }
        }
        if pieces.is_empty() {
            anyhow::bail!("the sweep path has no length");
        }
        Ok(pieces)
    }

    /// The unit normal of the plane every path point lies in, or `None` when
    /// the path is collinear or leaves its plane by more than a micron.
    fn path_plane_normal(pts: &[nalgebra::Vector3<f64>]) -> Option<nalgebra::Vector3<f64>> {
        let t0 = (pts[1] - pts[0]).normalize();
        let normal = pts[2..]
            .iter()
            .map(|p| t0.cross(&(p - pts[0])))
            .find(|n| n.norm() > 1e-9)?
            .normalize();
        pts.iter()
            .all(|p| (p - pts[0]).dot(&normal).abs() < 1e-6)
            .then_some(normal)
    }

    /// The resolved outline of an extrusion, how far a draft moves its top,
    /// and the top outline when there is a draft.
    ///
    /// Computed here rather than in the kernel, so the refusal for a draft that
    /// collapses the outline is decided once, from the graph.
    ///
    /// The inset is a half-plane intersection rather than a per-vertex offset,
    /// because on a convex outline that is the definition — and it degrades the
    /// right way, by losing an edge, where corner arithmetic produces a bow tie.
    /// That is also why a draft still needs a convex polygon.
    pub fn draft_inset(
        profile: &[SectionEntry],
        height: f64,
        draft_degrees: f64,
    ) -> anyhow::Result<(Section, f64, Option<Vec<[f64; 2]>>)> {
        let section = Self::validate_outline(profile)?;
        if draft_degrees.abs() >= 90.0 {
            anyhow::bail!(
                "draft of {draft_degrees}° is not a wall angle; it must be between -90 and 90"
            );
        }
        let inset = height * draft_degrees.to_radians().tan();
        if inset == 0.0 {
            return Ok((section, 0.0, None));
        }
        let polygon = match &section.polygon {
            Some(points) if section::polygon_is_convex(points) => points.clone(),
            _ => anyhow::bail!(
                "a draft of {draft_degrees}° needs a convex outline of straight edges, because the drafted top is the outline's edges moved inward, and a re-entrant corner, an arc or a curve has no such inset here. Extrude this outline without draft, or draft a convex polygon and round its vertical edges with .fillet() afterwards"
            ),
        };

        let points: Vec<[f64; 2]> = if section.area < 0.0 {
            polygon.iter().rev().copied().collect()
        } else {
            polygon
        };
        let Some(top) = clip_inward(&points, inset) else {
            // Report the angle that would just work, measured rather than
            // guessed: the caller's next question is always "how much can I
            // have?".
            let mut lo = 0.0;
            let mut hi = inset.abs();
            for _ in 0..40 {
                let mid = (lo + hi) / 2.0;
                if clip_inward(&points, mid.copysign(inset)).is_some() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let most = (lo / height).atan().to_degrees();
            anyhow::bail!(
                "a draft of {draft_degrees}° closes this outline before the top of a {height} mm extrusion. The most it takes is about {most:.2}°; deepen the outline, shorten the extrusion, or build it as two"
            );
        };
        Ok((section, inset, Some(top)))
    }

    fn validate_section(profile: &[SectionEntry], kind: SectionKind) -> anyhow::Result<Section> {
        let corners = profile.iter().filter(|e| matches!(e, SectionEntry::Point(_))).count();
        if corners == profile.len() && profile.len() < 3 {
            anyhow::bail!(
                "{} {} profile needs at least 3 points; got {}. Author it as {} pairs, e.g. {}, with {{ through: [x, y] }} between two points for an arc",
                if kind.op().starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" },
                kind.op(),
                profile.len(),
                kind.pair(),
                kind.example()
            );
        }
        let what = format!("{} profile", kind.op());
        let section = section::resolve(profile, &what).map_err(|e| anyhow::anyhow!(e))?;

        if let Some(points) = &section.polygon {
            // Convex polygons skip the pairwise test: they cannot cross
            // themselves, and every section built before re-entrant ones
            // were allowed takes exactly the path it always did.
            if !section::polygon_is_convex(points) {
                if let Some((i, j)) = section::polygon_self_intersection(points) {
                    anyhow::bail!(
                        "{} profile crosses itself: the edge from point {i} and the edge from point {j} meet. List the points in order around the outline, anticlockwise, so no two edges touch except at the corner they share",
                        kind.op()
                    );
                }
            }
            if section.area.abs() < 1e-12 {
                anyhow::bail!(
                    "{} profile encloses no area; its points are collinear or repeated",
                    kind.op()
                );
            }
        }
        Ok(section)
    }
}

/// A node in the graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    #[serde(flatten)]
    pub op: Op,

    /// Stable, user-chosen name for this node.
    ///
    /// This is the anchor for selectors. In this backend a tag resolves to the
    /// region of the final surface that this node is responsible for; in a future
    /// B-rep backend the same tag resolves to a set of faces. Scripts refer to
    /// tags, never to indices, so the reference survives any parameter change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,

    /// How the body this node ends up in looks. Presentational only: no
    /// measurement, selector or tag reads it, and an agent's render ignores it
    /// unless asked. See [`Doc::body_materials`] for which one a body wears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Material>,

    /// Set where this node is the cutter a hole helper drew. It changes no geometry: the cut
    /// reads it to refuse a hole that came out as a scrape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole_cutter: Option<crate::hole_cutter::HoleCutter>,
}

/// The reference colour, sRGB; an agent's render draws every reference in
/// it whether or not a view asked for materials (`render::shade_view`).
pub const REFERENCE_COLOR: &str = "#5b8fd6";
pub const REFERENCE_RGB: [u8; 3] = [0x5b, 0x8f, 0xd6];

/// A surface appearance: glTF's metallic-roughness core, plus alpha, emissive
/// and its clearcoat extension. Nothing heavier — see docs/PERCEPTION.md.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// `#rrggbb`, sRGB.
    pub color: String,
    /// 0 is mirror-smooth, 1 fully diffuse.
    #[serde(default = "Material::default_roughness")]
    pub roughness: f64,
    /// 0 is a dielectric (plastic, paint), 1 bare metal.
    #[serde(default)]
    pub metalness: f64,
    /// 1 is solid, towards 0 see-through. Never 0: an invisible body is a
    /// body nobody can check.
    #[serde(default = "Material::default_opacity")]
    pub opacity: f64,
    /// `#rrggbb` light the surface gives off whatever lights it, for an LED or
    /// an indicator. Absent is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive: Option<String>,
    /// A clear lacquer layer over the surface, 0 to 1: paint, anodising.
    #[serde(default)]
    pub clearcoat: f64,
}

impl Material {
    /// What a reference body is drawn in, everywhere: a translucent blue no
    /// `.material()` writes, so a coin stack is never read as the part.
    pub fn reference() -> Self {
        Self {
            color: REFERENCE_COLOR.to_string(),
            roughness: 0.6,
            metalness: 0.0,
            opacity: 0.45,
            emissive: None,
            clearcoat: 0.0,
        }
    }

    fn default_roughness() -> f64 {
        0.5
    }

    fn default_opacity() -> f64 {
        1.0
    }

    /// The colour as three bytes. `None` for anything but `#rrggbb`.
    pub fn rgb(&self) -> Option<[u8; 3]> {
        hex_rgb(&self.color)
    }

    fn validate(&self, id: NodeId) -> anyhow::Result<()> {
        for (name, color) in [("colour", Some(&self.color)), ("emissive", self.emissive.as_ref())] {
            if let Some(color) = color.filter(|c| hex_rgb(c).is_none()) {
                anyhow::bail!(
                    "node {id} has material {name} {color:?}; write it as six hex digits, \
                     e.g. \"#c83c32\""
                );
            }
        }
        for (name, value) in [
            ("roughness", self.roughness),
            ("metalness", self.metalness),
            ("clearcoat", self.clearcoat),
        ] {
            if !(0.0..=1.0).contains(&value) {
                anyhow::bail!("node {id} has material {name} {value}; it runs from 0 to 1");
            }
        }
        if !(self.opacity > 0.0 && self.opacity <= 1.0) {
            anyhow::bail!(
                "node {id} has material opacity {}; it runs above 0 up to 1, and a body \
                 nobody should see belongs out of the returned object instead",
                self.opacity
            );
        }
        Ok(())
    }
}

fn hex_rgb(color: &str) -> Option<[u8; 3]> {
    let hex = color.strip_prefix('#').filter(|h| h.len() == 6)?;
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// A document: an arena of nodes plus the one that is the finished part.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Doc {
    pub nodes: Vec<Node>,
    pub root: NodeId,
    /// Units the document is authored in. Only `"mm"` for now; recorded so a file
    /// can never be silently misread.
    #[serde(default = "default_units")]
    pub units: String,
    /// Features this graph uses that an older host cannot read; checked by
    /// [`crate::envelope::parse_doc`] and carried to the worker.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<crate::envelope::Requirement>,
    /// Rules the build must hold, written by the author beside the bodies
    /// they are about (`checks: [...]` on the returned object) and judged on
    /// every build; see [`crate::checks`]. Data, not a body: nothing here
    /// changes the geometry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<crate::checks::Check>,
    /// How the bodies move together on one drive (`mechanism: { ... }` on
    /// the returned object), every law sampled into knots by the script;
    /// see [`crate::mechanism`]. Data, not a body: the part is drawn as it
    /// prints, and `moves` and `pushes` checks are judged over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mechanism: Option<crate::mechanism::Mechanism>,
    /// The same for a part that moves in several ways, each by its name and
    /// on a drive of its own; never beside `mechanism`. Read both through
    /// [`Doc::linkages`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub movements: Vec<crate::mechanism::Mechanism>,
    /// What the part is for, written by the author at the top of the script
    /// (`brief: { envelope, budgetCm3, ... }`) and reported against on every
    /// build; see [`crate::brief`]. Data, not a body, and never a door: a
    /// part is over its envelope for most of the time it is designed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<crate::brief::Brief>,
    /// Frames the script named on its bodies (`shape.anchor(name, frame)`),
    /// each where its body stands. Data, not a body: the kernel only measures
    /// how far each origin lies from the body it names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<Anchor>,
}

/// How many anchors of one body the worker measures, in the order they are
/// written: each costs a classification and a distance on the built body,
/// and a pattern of anchored parts multiplies them. The reply lists 12.
pub const ANCHORS_MEASURED_PER_BODY: usize = 12;

impl Doc {
    /// The anchors the worker measures, at most [`ANCHORS_MEASURED_PER_BODY`]
    /// of each body in the order written, and how many it leaves unmeasured.
    pub fn anchors_measured(&self) -> (Vec<&Anchor>, usize) {
        let mut per_body: std::collections::HashMap<Option<&str>, usize> = std::collections::HashMap::new();
        let mut left = 0;
        let measured = self
            .anchors
            .iter()
            .filter(|anchor| {
                let seen = per_body.entry(anchor.body.as_deref()).or_default();
                *seen += 1;
                let keep = *seen <= ANCHORS_MEASURED_PER_BODY;
                left += usize::from(!keep);
                keep
            })
            .collect();
        (measured, left)
    }
}

/// A frame the script named on a body, written by `shape.anchor(name, frame)`
/// in `app/src/dsl.ts`, at the place the body is returned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub name: String,
    /// The named body it is on; absent for a part in one shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub origin: V3,
    /// Its z, a unit vector: out of the part, the way a neighbour comes from.
    pub z: V3,
}

fn default_units() -> String {
    "mm".to_string()
}

impl Doc {
    pub fn node(&self, id: NodeId) -> anyhow::Result<&Node> {
        self.nodes.get(id).ok_or_else(|| {
            anyhow::anyhow!(
                "node {id} does not exist (document has {} nodes)",
                self.nodes.len()
            )
        })
    }

    /// A node's op as the graph spells it: `cuboid`, `difference`.
    pub fn op_name(&self, id: NodeId) -> anyhow::Result<String> {
        let op = serde_json::to_value(&self.node(id)?.op)?;
        Ok(op["op"].as_str().unwrap_or_default().to_owned())
    }

    /// Every node that the root actually depends on, in dependency order.
    ///
    /// Also the cycle check: a graph that cannot be ordered is rejected here
    /// rather than blowing the stack during evaluation.
    pub fn topo_order(&self) -> anyhow::Result<Vec<NodeId>> {
        #[derive(Clone, Copy, PartialEq)]
        enum Mark {
            Unvisited,
            InProgress,
            Done,
        }

        let mut marks = vec![Mark::Unvisited; self.nodes.len()];
        let mut order = Vec::new();
        // Explicit stack: a deep graph should not be able to overflow.
        let mut stack = vec![(self.root, false)];

        while let Some((id, children_done)) = stack.pop() {
            if children_done {
                marks[id] = Mark::Done;
                order.push(id);
                continue;
            }
            match marks.get(id) {
                None => anyhow::bail!("node {id} does not exist"),
                Some(Mark::Done) => continue,
                Some(Mark::InProgress) => {
                    anyhow::bail!("cycle in the graph, reached through node {id}")
                }
                Some(Mark::Unvisited) => {}
            }
            marks[id] = Mark::InProgress;
            stack.push((id, true));
            for child in self.children_of(id)? {
                stack.push((child, false));
            }
        }

        crate::doc_validate::validate_doc(self, &order)?;
        if let Some(brief) = &self.brief {
            brief.validate().map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        for &id in &order {
            if let Some(material) = &self.nodes[id].material {
                material.validate(id)?;
            }
        }
        Ok(order)
    }

    /// What each body wears, in body order, one entry for a one-solid part.
    ///
    /// A material colours a whole solid, never a feature of one: a face merged
    /// from two operands belongs to both, so per-feature colour has no right
    /// answer there. The body takes the first `.material()` met walking down
    /// from its root through each first operand before the next, so the shape
    /// returned wins, then the base of what it was built from; the tools of a
    /// cut are never read, so `a.cut(b)` wears `a`'s.
    pub fn body_materials(&self) -> Vec<Option<&Material>> {
        let roots: Vec<NodeId> = match self.bodies() {
            Some(bodies) => bodies.iter().map(|b| b.child).collect(),
            None => vec![self.root],
        };
        roots
            .into_iter()
            .map(|root| {
                let mut stack = vec![root];
                let mut seen = std::collections::HashSet::new();
                while let Some(id) = stack.pop() {
                    if !seen.insert(id) {
                        continue;
                    }
                    let Some(node) = self.nodes.get(id) else { continue };
                    if let Some(material) = &node.material {
                        return Some(material);
                    }
                    // A cutter or frame reference leaves no solid of its own, so it cannot colour one.
                    let operands = match &node.op {
                        Op::GroupMember { group, name } => crate::group::find_group_member_child(self, *group, name).into_iter().collect(),
                        Op::Difference { base, .. }
                        | Op::Place { child: base, .. }
                        | Op::DefineAnchor { child: base, .. }
                        | Op::Fillet { child: base, .. }
                        | Op::Chamfer { child: base, .. }
                        | Op::Shell { child: base, .. }
                        | Op::Patch { child: base, .. }
                        | Op::SelectBody { child: base, .. } => vec![*base],
                        _ => self.children_of(id).unwrap_or_default(),
                    };
                    stack.extend(operands.into_iter().rev());
                }
                None
            })
            .collect()
    }

    /// The names a check may use: every body, and every group of them.
    pub fn names(&self) -> crate::checks::Names<'_> {
        crate::checks::Names::of(self.bodies().unwrap_or_default())
    }

    /// Every movement the part declares, resolved: the one its unnamed
    /// mechanism is, or each named one, in the script's order.
    pub fn linkages(&self) -> Result<Vec<crate::mechanism::Linkage>, String> {
        self.mechanism.iter().chain(&self.movements).map(crate::mechanism::Mechanism::resolve).collect()
    }

    /// The names of the reference bodies, in the script's order; empty for a
    /// part with none.
    pub fn reference_bodies(&self) -> Vec<&str> {
        self.bodies()
            .map(|bodies| bodies.iter().filter(|b| b.reference).map(|b| b.name.as_str()).collect())
            .unwrap_or_default()
    }

    /// The named bodies of a part that returns several, or `None` for the
    /// ordinary one-solid document.
    pub fn bodies(&self) -> Option<&[NamedBody]> {
        match &self.nodes.get(self.root)?.op {
            Op::Bodies { bodies } => Some(bodies),
            _ => None,
        }
    }

    /// What a subtree is, as text: its op with the child indices blanked, its
    /// tag, and its children's keys in order, so two subtrees with one key
    /// build one geometry in one place, whatever their nodes are numbered.
    /// `memo` holds a slot per node of this document.
    pub fn subtree_key(&self, id: NodeId, memo: &mut Vec<Option<String>>) -> anyhow::Result<String> {
        if let Some(Some(key)) = memo.get(id) {
            return Ok(key.clone());
        }
        let node = self.node(id)?;
        let mut op = serde_json::to_value(&node.op)?;
        if let Value::Object(fields) = &mut op {
            for field in ["child", "base", "group"] {
                if let Some(v) = fields.get_mut(field) {
                    *v = Value::String("#".into());
                }
            }
            for field in ["tools", "children"] {
                if let Some(Value::Array(items)) = fields.get_mut(field) {
                    for item in items.iter_mut() {
                        *item = Value::String("#".into());
                    }
                }
            }
            if let Some(Value::Array(bodies)) = fields.get_mut("bodies") {
                for body in bodies.iter_mut() {
                    if let Some(v) = body.get_mut("child") {
                        *v = Value::String("#".into());
                    }
                }
            }
        }
        blank_frame_refs_in_json(&mut op);
        let children = self
            .children_of(id)?
            .into_iter()
            .map(|child| self.subtree_key(child, memo))
            .collect::<anyhow::Result<Vec<_>>>()?;
        // A cut that reads the mark may refuse where the same solid unmarked builds.
        let mark = node.hole_cutter.as_ref().map(|hole| format!("|{hole:?}")).unwrap_or_default();
        let key = format!("{}|{:?}{mark}|[{}]", op, node.tag, children.join(","));
        if let Some(slot) = memo.get_mut(id) {
            *slot = Some(key.clone());
        }
        Ok(key)
    }

    /// Each body's name and its [`Doc::subtree_key`]; one with no name for a
    /// part in one shape.
    pub fn body_keys(&self) -> anyhow::Result<Vec<(String, String)>> {
        let mut memo = vec![None; self.nodes.len()];
        match self.bodies() {
            Some(bodies) => bodies.iter().map(|body| Ok((body.name.clone(), self.subtree_key(body.child, &mut memo)?))).collect(),
            None => Ok(vec![(String::new(), self.subtree_key(self.root, &mut memo)?)]),
        }
    }

    /// Direct dependencies of a node.
    pub fn children_of(&self, id: NodeId) -> anyhow::Result<Vec<NodeId>> {
        Ok(match &self.node(id)?.op {
            Op::Cuboid { .. }
            | Op::Sphere { .. }
            | Op::Cylinder { .. }
            | Op::Revolve { .. }
            | Op::Torus { .. }
            | Op::Extrude { .. }
            | Op::Loft { .. }
            | Op::Sweep { .. }
            | Op::Thread { .. }
            | Op::SurfaceExtrude { .. }
            | Op::SurfaceRevolve { .. }
            | Op::SurfaceLoft { .. }
            | Op::SurfaceSweep { .. } => vec![],
            Op::Bodies { bodies } | Op::Group { bodies } => bodies.iter().map(|b| b.child).collect(),
            Op::GroupMember { group, .. } => vec![*group],
            Op::Stitch { children, .. } => children.clone(),
            Op::Trim { child, tool, .. } => std::iter::once(*child).chain(*tool).collect(),
            Op::Patch { child, selector, .. } => {
                let mut v = vec![*child];
                edge_selector_referenced_nodes(selector, &mut v);
                v
            }
            Op::Thicken { child, .. } | Op::OffsetSurface { child, .. } => vec![*child],
            Op::Union { children, .. } | Op::Intersection { children, .. } => children.clone(),
            Op::Difference { base, tools, .. } => {
                let mut v = vec![*base];
                v.extend(tools.iter().copied());
                v
            }
            Op::Place {
                child,
                target,
                anchor,
            } => {
                let mut v = vec![*child];
                target.referenced_nodes(&mut v);
                anchor.referenced_nodes(&mut v);
                v
            }
            Op::DefineAnchor { child, frame, .. } => {
                let mut v = vec![*child];
                frame.referenced_nodes(&mut v);
                v
            }
            Op::Shell { child, open, .. } => {
                let mut v = vec![*child];
                if let Some(target) = open {
                    face_selector_referenced_nodes(&target.selector, &mut v);
                }
                v
            }
            Op::Fillet { child, target, .. } | Op::Chamfer { child, target, .. } => {
                let mut v = vec![*child];
                match target {
                    EdgeTarget::Edges { selector, .. } => {
                        edge_selector_referenced_nodes(selector, &mut v);
                    }
                    EdgeTarget::Vertices { vertices, .. } => {
                        vertex_selector_referenced_nodes(vertices, &mut v);
                    }
                }
                v
            }
            Op::Translate { child, .. }
            | Op::Rotate { child, .. }
            | Op::Scale { child, .. }
            | Op::Mirror { child, .. }
            | Op::Offset { child, .. }
            | Op::BridgeHoles { child, .. }
            | Op::TeardropHoles { child, .. }
            | Op::SplitAt { child, .. }
            | Op::Pin { child, .. }
            | Op::StepIn { child, .. }
            | Op::PocketFor { child, .. }
            | Op::Piece { child, .. } => vec![*child],
            Op::SelectBody { child, selector } => {
                let mut v = vec![*child];
                selector.referenced_nodes(&mut v);
                v
            }
            Op::Mark { child, mark, .. } => vec![*child, *mark],
        })
    }

    /// Nodes whose faces/geometry directly feed into `id` (excluding reference
    /// shapes only queried for `FrameRef`s or selector `in` frames).
    pub fn geometry_children_of(&self, id: NodeId) -> anyhow::Result<Vec<NodeId>> {
        Ok(match &self.node(id)?.op {
            Op::Place { child, .. }
            | Op::DefineAnchor { child, .. }
            | Op::Fillet { child, .. }
            | Op::Chamfer { child, .. }
            | Op::Shell { child, .. }
            | Op::Patch { child, .. }
            | Op::SelectBody { child, .. } => vec![*child],
            _ => self.children_of(id)?,
        })
    }

    /// What the curves drawn from a function in this part state about
    /// themselves, over every section the root depends on; `None` when there
    /// are none.
    pub fn stated_curve_bound(&self) -> Option<section::StatedBound> {
        let order = self.topo_order().ok()?;
        let entries = order.iter().flat_map(|&id| -> Vec<&SectionEntry> {
            match &self.nodes[id].op {
                Op::Extrude { profile, holes, .. } => profile.iter().chain(holes.iter().flatten()).collect(),
                Op::Revolve { profile } | Op::Sweep { profile, .. } => profile.iter().collect(),
                Op::Loft { sections, .. } => sections.iter().flat_map(|s| s.outline.iter()).collect(),
                Op::SurfaceExtrude { curve, .. } | Op::SurfaceRevolve { curve, .. } | Op::SurfaceSweep { curve, .. } => {
                    curve.iter().collect()
                }
                Op::SurfaceLoft { sections, .. } => sections.iter().flat_map(|s| s.curve.iter()).collect(),
                Op::SplitAt { seam: Some(seam), .. } => seam.line.iter().collect(),
                Op::SplitAt { pins: Some(pins), .. } | Op::Pin { pins, .. } => pins.outline.iter().flatten().collect(),
                _ => Vec::new(),
            }
        });
        section::StatedBound::of(entries)
    }

    /// Tagged nodes, in graph order. These are the selectable regions.
    pub fn tags(&self) -> Vec<(NodeId, &str)> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(id, n)| n.tag.as_deref().map(|t| (id, t)))
            .collect()
    }
}

#[cfg(test)]
#[path = "graph_tests.rs"]
mod anchors_measured_tests;
