//! Kernel-resolved coordinate frame references (`FrameRef`) and placement
//! anchors (`PlacementAnchor`) for Core v2 Phase 3.
//!
//! A [`FrameRef`] describes a right-handed orthonormal frame in world mm,
//! either literally (`World`) or symbolically from B-rep geometry (`OfFace`,
//! `Anchor`, `ShapeFrame`, and chained `Transform`s). Every `NodeId` referenced
//! anywhere inside a `FrameRef` is a real DAG edge tracked by
//! [`crate::graph::Doc::children_of`], [`crate::graph::Doc::topo_order`], and
//! [`crate::graph::Doc::subtree_key`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::graph::{NodeId, V3};
use crate::measure::Aabb;
use crate::selectors::{
    DirectionRef, EdgeExpectation, EdgeQuery, EdgeSelector, FaceQuery, FaceSelector, Predicate,
    ReduceOp, SelectorExpr, SelectorFrame, SelectorFrameRef, VertexQuery, VertexSelector,
};

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &f64) -> bool {
    *n == 0.0
}

/// One of a frame's four signed in-plane directions (`+x`, `-x`, `+y`, `-y`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FrameAxis {
    #[serde(rename = "+x")]
    PosX,
    #[serde(rename = "-x")]
    NegX,
    #[serde(rename = "+y")]
    PosY,
    #[serde(rename = "-y")]
    NegY,
}

/// One of a frame's three unsigned axis lines (`x`, `y`, `z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FrameLine {
    X,
    Y,
    Z,
}

impl FrameLine {
    pub fn index(self) -> usize {
        match self {
            FrameLine::X => 0,
            FrameLine::Y => 1,
            FrameLine::Z => 2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            FrameLine::X => "x",
            FrameLine::Y => "y",
            FrameLine::Z => "z",
        }
    }
}

/// Tilt a frame's `+z` axis by `degrees` toward one of its in-plane axes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameTilt {
    pub degrees: f64,
    pub toward: FrameAxis,
}

/// Slide a frame along its own `axis` until its origin hits world `coordinate = value`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameReach {
    pub axis: FrameLine,
    pub coordinate: FrameLine,
    pub value: f64,
}

/// Target for `frame.over(...)` / `frame.toward(...)` / `frame.awayFrom(...)`:
/// a literal world point `[x, y, z]` or another `FrameRef` whose resolved origin
/// is used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OverTarget {
    Point([f64; 3]),
    Frame(Box<FrameRef>),
}

/// Aim a frame's `+z` axis toward or away from a target point or frame,
/// keeping its origin and optionally locking roll with `up`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameAim {
    pub target: OverTarget,
    #[serde(default, skip_serializing_if = "is_false")]
    pub away: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<DirectionRef>,
}

/// A world-space right-handed coordinate frame, resolved by the B-rep kernel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FrameRef {
    /// Literal orthonormal right-handed frame in world mm.
    World {
        origin: [f64; 3],
        x: [f64; 3],
        y: [f64; 3],
        z: [f64; 3],
    },
    /// Frame computed on the exact B-rep face of `shape` matched by `selector`.
    /// Requires exactly 1 matched face (and honors `expect` when given).
    OfFace {
        shape: NodeId,
        selector: FaceSelector,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect: Option<EdgeExpectation>,
    },
    /// Named anchor carried on `shape` in the kernel (`Op::DefineAnchor` and
    /// propagated through `CARRYING_OPS`).
    Anchor {
        shape: NodeId,
        name: String,
    },
    /// The local coordinate frame of `shape` itself (its origin and X/Y/Z axes
    /// carried through rigid transforms and `Op::Place`).
    ShapeFrame {
        shape: NodeId,
    },
    /// Chainable symbolic transform over a `base` frame.
    ///
    /// When multiple fields are set on one node, they apply in deterministic
    /// order: `over`, `at`, `edge`, `reach`, `facing`, `tilt`, `turn`, `flip`.
    /// Chained DSL methods emit one single-step `Transform` per call so any
    /// authoring order is preserved verbatim.
    Transform {
        base: Box<FrameRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge: Option<FrameAxis>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tilt: Option<FrameTilt>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<f64>,
        #[serde(default, skip_serializing_if = "is_false")]
        flip: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<OverTarget>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        facing: Option<DirectionRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aim: Option<FrameAim>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reach: Option<FrameReach>,
    },
}

/// Alignment of a child solid along one coordinate axis in [`PlacementAnchor::BoxSides`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SideAlign {
    /// Keep the child's own coordinate origin (`0.0`) along this axis.
    #[default]
    Origin,
    /// Align the minimum coordinate of the child's exact B-rep bounding box.
    Min,
    /// Align the maximum coordinate of the child's exact B-rep bounding box.
    Max,
    /// Align the midpoint `(min + max) / 2` of the child's exact B-rep bounding box.
    Center,
}

/// Which point/frame on `child` lands on `target` in [`crate::graph::Op::Place`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlacementAnchor {
    /// Place `child`'s origin `[0, 0, 0]` at `target.origin`, aligning X/Y/Z with target x/y/z.
    #[default]
    Origin,
    /// Align an exact B-rep bounding-box anchor point on `child` to `target.origin`.
    BoxSides {
        #[serde(default)]
        x: SideAlign,
        #[serde(default)]
        y: SideAlign,
        #[serde(default)]
        z: SideAlign,
    },
    /// Mate `frame` on `child` onto `target` (`x -> x`, `y -> -y`, `z -> -z`
    /// by default, or `x -> x`, `y -> y`, `z -> z` when `flush` is true), with
    /// optional separation `gap` (mm along `target.z`) and `turn` (degrees
    /// around `target.z`).
    MateFrame {
        frame: Box<FrameRef>,
        #[serde(default, skip_serializing_if = "is_zero")]
        gap: f64,
        #[serde(default, skip_serializing_if = "is_zero")]
        turn: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        flush: bool,
    },
}

impl PlacementAnchor {
    pub fn is_origin(&self) -> bool {
        matches!(self, PlacementAnchor::Origin)
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            PlacementAnchor::Origin | PlacementAnchor::BoxSides { .. } => Ok(()),
            PlacementAnchor::MateFrame { frame, gap, turn, .. } => {
                frame.validate()?;
                if !gap.is_finite() {
                    return Err("mate `gap` must be a finite distance in mm".into());
                }
                if !turn.is_finite() {
                    return Err("mate `turn` must be a finite angle in degrees".into());
                }
                Ok(())
            }
        }
    }

    pub fn referenced_nodes(&self, out: &mut Vec<NodeId>) {
        if let PlacementAnchor::MateFrame { frame, .. } = self {
            frame.referenced_nodes(out);
        }
    }
}

/// Whether `name` is a legal ParCAD anchor identifier (`[A-Za-z][A-Za-z0-9_-]*`).
pub fn is_valid_anchor_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl FrameRef {
    pub fn world(sf: SelectorFrame) -> Self {
        FrameRef::World {
            origin: sf.origin,
            x: sf.x,
            y: sf.y,
            z: sf.z,
        }
    }

    pub fn as_selector_frame(&self) -> Option<SelectorFrame> {
        match *self {
            FrameRef::World { origin, x, y, z } => Some(SelectorFrame { origin, x, y, z }),
            _ => None,
        }
    }

    /// Validate all numeric and structural invariants of this `FrameRef`.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            FrameRef::World { origin, x, y, z } => {
                let sf = SelectorFrame {
                    origin: *origin,
                    x: *x,
                    y: *y,
                    z: *z,
                };
                sf.validate()?;
                let cross = [
                    z[1] * x[2] - z[2] * x[1],
                    z[2] * x[0] - z[0] * x[2],
                    z[0] * x[1] - z[1] * x[0],
                ];
                let handed = cross[0] * y[0] + cross[1] * y[1] + cross[2] * y[2];
                if handed <= 0.0 {
                    return Err(
                        "frame must be right-handed (y = z × x), not left-handed".into(),
                    );
                }
                Ok(())
            }
            FrameRef::OfFace {
                selector, expect, ..
            } => {
                crate::compat::lower_face_selector(selector).map_err(|e| e.to_string())?;
                if let Some(exp) = expect {
                    exp.check_for("face")?;
                    if exp.count.is_some_and(|c| c != 1) || exp.at_least.is_some_and(|n| n > 1) {
                        return Err(
                            "of_face produces a single frame, so its expectation must allow 1 face"
                                .into(),
                        );
                    }
                }
                Ok(())
            }
            FrameRef::Anchor { name, .. } => {
                if !is_valid_anchor_name(name) {
                    return Err(format!(
                        "anchor name {name:?} must start with a letter and use only letters, digits, '-' or '_'"
                    ));
                }
                Ok(())
            }
            FrameRef::ShapeFrame { .. } => Ok(()),
            FrameRef::Transform {
                base,
                at,
                edge: _,
                tilt,
                turn,
                flip: _,
                over,
                facing,
                aim,
                reach,
            } => {
                base.validate()?;
                if let Some(v) = at {
                    if !v.iter().all(|n| n.is_finite()) {
                        return Err("frame transform `at` must be three finite distances in mm".into());
                    }
                }
                if let Some(t) = tilt {
                    if !t.degrees.is_finite() {
                        return Err("frame transform `tilt.degrees` must be finite".into());
                    }
                }
                if let Some(deg) = turn {
                    if !deg.is_finite() {
                        return Err("frame transform `turn` must be a finite angle in degrees".into());
                    }
                }
                if let Some(target) = over {
                    match target {
                        OverTarget::Point(p) => {
                            if !p.iter().all(|n| n.is_finite()) {
                                return Err(
                                    "frame transform `over` point must be three finite numbers [x, y, z]"
                                        .into(),
                                );
                            }
                        }
                        OverTarget::Frame(f) => f.validate()?,
                    }
                }
                if let Some(dir) = facing {
                    dir.validate()?;
                }
                if let Some(a) = aim {
                    match &a.target {
                        OverTarget::Point(p) => {
                            if !p.iter().all(|n| n.is_finite()) {
                                return Err(
                                    "frame transform `aim.target` point must be three finite numbers [x, y, z]"
                                        .into(),
                                );
                            }
                        }
                        OverTarget::Frame(f) => f.validate()?,
                    }
                    if let Some(up) = &a.up {
                        up.validate()?;
                    }
                }
                if let Some(r) = reach {
                    if !r.value.is_finite() {
                        return Err("frame transform `reach.value` must be a finite number in mm".into());
                    }
                }
                Ok(())
            }
        }
    }

    /// Append every `NodeId` referenced by this `FrameRef` in deterministic pre-order.
    pub fn referenced_nodes(&self, out: &mut Vec<NodeId>) {
        match self {
            FrameRef::World { .. } => {}
            FrameRef::OfFace { shape, selector, .. } => {
                out.push(*shape);
                face_selector_referenced_nodes(selector, out);
            }
            FrameRef::Anchor { shape, .. } | FrameRef::ShapeFrame { shape } => {
                out.push(*shape);
            }
            FrameRef::Transform {
                base,
                over,
                facing,
                aim,
                ..
            } => {
                base.referenced_nodes(out);
                if let Some(OverTarget::Frame(other)) = over {
                    other.referenced_nodes(out);
                }
                if let Some(dir) = facing {
                    direction_referenced_nodes(dir, out);
                }
                if let Some(a) = aim {
                    if let OverTarget::Frame(other) = &a.target {
                        other.referenced_nodes(out);
                    }
                    if let Some(up) = &a.up {
                        direction_referenced_nodes(up, out);
                    }
                }
            }
        }
    }

    /// Estimate a conservative bounding box of this frame's origin from graph framing bounds.
    pub fn framing_origin_bounds(
        &self,
        get: &dyn Fn(NodeId) -> anyhow::Result<Aabb>,
    ) -> anyhow::Result<Aabb> {
        let point_box = |p: [f64; 3]| {
            let v = V3::new(p[0], p[1], p[2]);
            Aabb { min: v, max: v }
        };
        match self {
            FrameRef::World { origin, .. } => Ok(point_box(*origin)),
            FrameRef::OfFace { shape, .. }
            | FrameRef::Anchor { shape, .. }
            | FrameRef::ShapeFrame { shape } => get(*shape),
            FrameRef::Transform {
                base,
                at,
                over,
                reach,
                ..
            } => {
                let mut b = base.framing_origin_bounds(get)?;
                if let Some(target) = over {
                    let ob = match target {
                        OverTarget::Point(p) => point_box(*p),
                        OverTarget::Frame(f) => f.framing_origin_bounds(get)?,
                    };
                    b = b.union(ob);
                }
                if let Some([dx, dy, dz]) = at {
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    b = b.expand(dist);
                }
                if let Some(r) = reach {
                    let mut p = [0.0; 3];
                    p[r.coordinate.index()] = r.value;
                    b = b.union(point_box(p));
                }
                Ok(b)
            }
        }
    }
}

/// Append every `NodeId` referenced by symbolic `FrameRef`s inside a [`SelectorFrameRef`].
pub fn selector_frame_referenced_nodes(frame: &SelectorFrameRef, out: &mut Vec<NodeId>) {
    if let SelectorFrameRef::Ref(fref) = frame {
        fref.referenced_nodes(out);
    }
}

pub fn direction_referenced_nodes(dir: &DirectionRef, out: &mut Vec<NodeId>) {
    if let DirectionRef::FrameAxis { frame, .. } = dir {
        selector_frame_referenced_nodes(frame, out);
    }
}

pub fn selector_expr_referenced_nodes(expr: &SelectorExpr, out: &mut Vec<NodeId>) {
    match expr {
        SelectorExpr::All => {}
        SelectorExpr::Where { predicate } => match predicate {
            Predicate::Facing { direction } | Predicate::Parallel { direction } => {
                direction_referenced_nodes(direction, out);
            }
            _ => {}
        },
        SelectorExpr::And { items } | SelectorExpr::Any { items } => {
            for item in items {
                selector_expr_referenced_nodes(item, out);
            }
        }
        SelectorExpr::Not { expr } => selector_expr_referenced_nodes(expr, out),
        SelectorExpr::Reduce { input, reduce } => {
            selector_expr_referenced_nodes(input, out);
            match reduce {
                ReduceOp::At { axes } => {
                    for axis in axes {
                        direction_referenced_nodes(&axis.direction, out);
                    }
                }
                ReduceOp::Nearest { frame, .. } => {
                    if let Some(f) = frame {
                        f.referenced_nodes(out);
                    }
                }
                ReduceOp::Band {
                    direction,
                    origin_frame,
                    ..
                } => {
                    direction_referenced_nodes(direction, out);
                    if let Some(f) = origin_frame {
                        f.referenced_nodes(out);
                    }
                }
            }
        }
        SelectorExpr::Traverse { from, .. } => selector_expr_referenced_nodes(from, out),
    }
}

pub fn face_query_referenced_nodes(query: &FaceQuery, out: &mut Vec<NodeId>) {
    if let Some(dir) = &query.facing {
        direction_referenced_nodes(dir, out);
    }
    if let Some(crate::selectors::AxisRef::Direction(dir)) = &query.parallel {
        direction_referenced_nodes(dir, out);
    }
    if let Some(frame) = &query.in_frame {
        selector_frame_referenced_nodes(frame, out);
    }
    if let Some(any) = &query.any {
        for q in any {
            face_query_referenced_nodes(q, out);
        }
    }
    if let Some(not) = &query.not {
        face_query_referenced_nodes(not, out);
    }
}

pub fn face_selector_referenced_nodes(selector: &FaceSelector, out: &mut Vec<NodeId>) {
    match selector {
        FaceSelector::Expr(expr) => selector_expr_referenced_nodes(expr, out),
        FaceSelector::Query(query) => face_query_referenced_nodes(query, out),
    }
}

pub fn edge_query_referenced_nodes(query: &EdgeQuery, out: &mut Vec<NodeId>) {
    if let Some(dir) = &query.facing {
        direction_referenced_nodes(dir, out);
    }
    if let Some(crate::selectors::AxisRef::Direction(dir)) = &query.parallel {
        direction_referenced_nodes(dir, out);
    }
    if let Some(frame) = &query.in_frame {
        selector_frame_referenced_nodes(frame, out);
    }
    if let Some(any) = &query.any {
        for q in any {
            edge_query_referenced_nodes(q, out);
        }
    }
    if let Some(not) = &query.not {
        edge_query_referenced_nodes(not, out);
    }
}

pub fn edge_selector_referenced_nodes(selector: &EdgeSelector, out: &mut Vec<NodeId>) {
    match selector {
        EdgeSelector::Directional(_) => {}
        EdgeSelector::Expr(expr) => selector_expr_referenced_nodes(expr, out),
        EdgeSelector::FromFaces { faces, edges, .. } => {
            face_selector_referenced_nodes(faces, out);
            if let Some(inner) = edges {
                edge_selector_referenced_nodes(inner, out);
            }
        }
        EdgeSelector::Query(query) => edge_query_referenced_nodes(query, out),
    }
}

pub fn vertex_query_referenced_nodes(query: &VertexQuery, out: &mut Vec<NodeId>) {
    if let Some(frame) = &query.in_frame {
        selector_frame_referenced_nodes(frame, out);
    }
    if let Some(any) = &query.any {
        for q in any {
            vertex_query_referenced_nodes(q, out);
        }
    }
    if let Some(not) = &query.not {
        vertex_query_referenced_nodes(not, out);
    }
}

pub fn vertex_selector_referenced_nodes(selector: &VertexSelector, out: &mut Vec<NodeId>) {
    match selector {
        VertexSelector::Directional(_) => {}
        VertexSelector::Expr(expr) => selector_expr_referenced_nodes(expr, out),
        VertexSelector::Query(query) => vertex_query_referenced_nodes(query, out),
    }
}

/// Recursively blank every `NodeId` inside any serialized `FrameRef` object so
/// `Doc::subtree_key` is invariant to node renumbering.
pub fn blank_frame_refs_in_json(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(kind)) = map.get("kind") {
                if matches!(kind.as_str(), "of_face" | "anchor" | "shape_frame") {
                    if let Some(shape) = map.get_mut("shape") {
                        *shape = Value::String("#".into());
                    }
                }
            }
            for val in map.values_mut() {
                blank_frame_refs_in_json(val);
            }
        }
        Value::Array(items) => {
            for item in items {
                blank_frame_refs_in_json(item);
            }
        }
        _ => {}
    }
}

/// Conservative framing bounds for `Op::Place` without running OCCT.
pub fn place_framing_bounds(
    child_box: Aabb,
    target: &FrameRef,
    anchor: &PlacementAnchor,
    get: &dyn Fn(NodeId) -> anyhow::Result<Aabb>,
) -> anyhow::Result<Aabb> {
    if let (
        FrameRef::World { origin, x, y, z },
        PlacementAnchor::Origin | PlacementAnchor::BoxSides { .. },
    ) = (target, anchor)
    {
        let a = match anchor {
            PlacementAnchor::Origin => [0.0, 0.0, 0.0],
            PlacementAnchor::BoxSides {
                x: sx,
                y: sy,
                z: sz,
            } => {
                let pick = |side: SideAlign, lo: f64, hi: f64| match side {
                    SideAlign::Origin => 0.0,
                    SideAlign::Min => lo,
                    SideAlign::Max => hi,
                    SideAlign::Center => 0.5 * (lo + hi),
                };
                [
                    pick(*sx, child_box.min.x, child_box.max.x),
                    pick(*sy, child_box.min.y, child_box.max.y),
                    pick(*sz, child_box.min.z, child_box.max.z),
                ]
            }
            PlacementAnchor::MateFrame { .. } => unreachable!(),
        };
        let mut acc: Option<Aabb> = None;
        for i in 0..8 {
            let p = [
                (if i & 1 == 0 { child_box.min.x } else { child_box.max.x }) - a[0],
                (if i & 2 == 0 { child_box.min.y } else { child_box.max.y }) - a[1],
                (if i & 4 == 0 { child_box.min.z } else { child_box.max.z }) - a[2],
            ];
            let world = V3::new(
                origin[0] + p[0] * x[0] + p[1] * y[0] + p[2] * z[0],
                origin[1] + p[0] * x[1] + p[1] * y[1] + p[2] * z[1],
                origin[2] + p[0] * x[2] + p[1] * y[2] + p[2] * z[2],
            );
            let single = Aabb {
                min: world,
                max: world,
            };
            acc = Some(match acc {
                None => single,
                Some(prev) => prev.union(single),
            });
        }
        return Ok(acc.expect("eight corners"));
    }

    // Symbolic placement: the placed solid lies within its diameter of the
    // target frame's conservative origin envelope.
    let target_box = target.framing_origin_bounds(get)?;
    let dx = child_box.max.x - child_box.min.x;
    let dy = child_box.max.y - child_box.min.y;
    let dz = child_box.max.z - child_box.min.z;
    let max_reach = (dx * dx + dy * dy + dz * dz).sqrt();
    let origin_reach = [
        child_box.min.x.abs().max(child_box.max.x.abs()),
        child_box.min.y.abs().max(child_box.max.y.abs()),
        child_box.min.z.abs().max(child_box.max.z.abs()),
    ];
    let r = max_reach.max(
        (origin_reach[0] * origin_reach[0]
            + origin_reach[1] * origin_reach[1]
            + origin_reach[2] * origin_reach[2])
            .sqrt(),
    );
    Ok(target_box.expand(r))
}
