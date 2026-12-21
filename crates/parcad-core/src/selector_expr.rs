//! Unified composable selector AST (`SelectorExpr`) and direction/frame
//! algebra over B-rep Faces, Edges, and Vertices.
//!
//! Re-exported from [`crate::selectors`]; authored wire types and legacy
//! compact directional strings live there and normalize into [`SelectorExpr`]
//! via [`crate::compat`].

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::frame_ref::FrameRef;
use crate::selector_validate::{is_orthonormal, render};
use crate::selectors::{Axis, AxisDirection, CurveKind, Dihedral, EdgeExpectation, EdgeRole, Extreme};

/// The B-rep entity kind targeted by a selector expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntityKind {
    Face,
    Edge,
    Vertex,
}

/// Exact B-rep surface category from `BRepAdaptor_Surface::GetType()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceKind {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    Bspline,
}

/// An orthonormal coordinate frame in world mm used to orient relative
/// selector queries (`in: frame`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectorFrame {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub z: [f64; 3],
}

impl SelectorFrame {
    pub fn validate(&self) -> Result<(), String> {
        let all_finite = [self.origin, self.x, self.y, self.z]
            .into_iter()
            .flatten()
            .all(f64::is_finite);
        if !all_finite {
            return Err("selector frame coordinates must be finite numbers".into());
        }
        if !is_orthonormal(self.x, self.y, self.z) {
            return Err("selector frame must have unit, mutually orthogonal x, y and z axes".into());
        }
        Ok(())
    }

    /// World unit vector for one signed axis of this frame.
    pub fn world_axis(&self, axis: AxisDirection) -> [f64; 3] {
        let neg = |v: [f64; 3]| [-v[0], -v[1], -v[2]];
        match axis {
            AxisDirection::PosX => self.x,
            AxisDirection::NegX => neg(self.x),
            AxisDirection::PosY => self.y,
            AxisDirection::NegY => neg(self.y),
            AxisDirection::PosZ => self.z,
            AxisDirection::NegZ => neg(self.z),
        }
    }

    /// Convert a point given in this frame's local coordinates to world mm.
    pub fn world_point(&self, local: [f64; 3]) -> [f64; 3] {
        [
            self.origin[0] + local[0] * self.x[0] + local[1] * self.y[0] + local[2] * self.z[0],
            self.origin[1] + local[0] * self.x[1] + local[1] * self.y[1] + local[2] * self.z[1],
            self.origin[2] + local[0] * self.x[2] + local[1] * self.y[2] + local[2] * self.z[2],
        ]
    }
}

/// Either a literal orthonormal [`SelectorFrame`] or a symbolic kernel-resolved
/// [`FrameRef`] inside selector `in:` / `FrameAxis`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SelectorFrameRef {
    Literal(SelectorFrame),
    Ref(Box<FrameRef>),
}

impl SelectorFrameRef {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            SelectorFrameRef::Literal(f) => f.validate(),
            SelectorFrameRef::Ref(f) => f.validate(),
        }
    }

    pub fn as_literal(&self) -> Option<SelectorFrame> {
        match self {
            SelectorFrameRef::Literal(f) => Some(*f),
            SelectorFrameRef::Ref(f) => f.as_selector_frame(),
        }
    }
}

impl From<SelectorFrame> for SelectorFrameRef {
    fn from(frame: SelectorFrame) -> Self {
        SelectorFrameRef::Literal(frame)
    }
}

/// An oriented 3D direction in a selector: a signed cardinal axis (or face
/// word such as `"top"`), an arbitrary world vector (`[x, y, z]`), or an axis
/// of a local [`SelectorFrameRef`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum DirectionRef {
    Cardinal(AxisDirection),
    Vector([f64; 3]),
    FrameAxis {
        frame: Box<SelectorFrameRef>,
        axis: AxisDirection,
    },
}

impl DirectionRef {
    /// Validate this direction without requiring kernel evaluation of symbolic frames.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            DirectionRef::Cardinal(_) => Ok(()),
            DirectionRef::Vector(v) => {
                if !v.iter().all(|n| n.is_finite()) {
                    return Err("direction vector must contain finite numbers".into());
                }
                let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if len <= 1e-9 {
                    return Err("direction vector must have non-zero length".into());
                }
                Ok(())
            }
            DirectionRef::FrameAxis { frame, .. } => frame.validate(),
        }
    }

    /// Unit vector in world coordinates when literal, or an error if symbolic / invalid.
    pub fn resolve_unit(&self) -> Result<[f64; 3], String> {
        match self {
            DirectionRef::Cardinal(d) => Ok(d.unit_vec()),
            DirectionRef::Vector(v) => {
                if !v.iter().all(|n| n.is_finite()) {
                    return Err("direction vector must contain finite numbers".into());
                }
                let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if len <= 1e-9 {
                    return Err("direction vector must have non-zero length".into());
                }
                Ok([v[0] / len, v[1] / len, v[2] / len])
            }
            DirectionRef::FrameAxis { frame, axis } => {
                frame.validate()?;
                let Some(sf) = frame.as_literal() else {
                    return Err("symbolic frame axis requires kernel resolution".into());
                };
                let v = sf.world_axis(*axis);
                let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                Ok([v[0] / len, v[1] / len, v[2] / len])
            }
        }
    }

    /// Scope cardinal directions into `frame` while leaving explicit world
    /// vectors (e.g. `deck.z`) and explicit `FrameAxis` untouched.
    pub fn scoped_in(&self, frame: Option<&SelectorFrameRef>) -> Self {
        match (self, frame) {
            (DirectionRef::Cardinal(axis), Some(frame)) => DirectionRef::FrameAxis {
                frame: Box::new(frame.clone()),
                axis: *axis,
            },
            (other, _) => other.clone(),
        }
    }
}

impl<'de> Deserialize<'de> for DirectionRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(s) => AxisDirection::parse_word(&s)
                .map(DirectionRef::Cardinal)
                .ok_or_else(|| {
                    D::Error::custom(format!(
                        "invalid direction {s:?}; expected +x/-x/+y/-y/+z/-z, top/bottom/front/back/left/right, or [x, y, z]"
                    ))
                }),
            Value::Array(arr) if arr.len() == 3 => {
                let mut v = [0.0; 3];
                for (i, item) in arr.iter().enumerate() {
                    let Some(n) = item.as_f64().filter(|n| n.is_finite()) else {
                        return Err(D::Error::custom("direction vector must be three finite numbers [x, y, z]"));
                    };
                    v[i] = n;
                }
                if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] <= 1e-18 {
                    return Err(D::Error::custom("direction vector must have non-zero length"));
                }
                Ok(DirectionRef::Vector(v))
            }
            Value::Object(obj) => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct RawFrameAxis {
                    frame: SelectorFrameRef,
                    axis: AxisDirection,
                }
                let raw: RawFrameAxis =
                    serde_json::from_value(Value::Object(obj)).map_err(D::Error::custom)?;
                raw.frame.validate().map_err(D::Error::custom)?;
                Ok(DirectionRef::FrameAxis {
                    frame: Box::new(raw.frame),
                    axis: raw.axis,
                })
            }
            other => Err(D::Error::custom(format!(
                "invalid direction {}; expected a cardinal axis, face word, or [x, y, z] vector",
                render(&other)
            ))),
        }
    }
}

/// An undirected axis reference for `parallel`: `"x"|"y"|"z"` (v1), signed
/// cardinal (`"+z"`), arbitrary world vector (`[x, y, z]`), or frame axis.
#[derive(Debug, Clone, PartialEq)]
pub enum AxisRef {
    Axis(Axis),
    Direction(DirectionRef),
}

impl AxisRef {
    pub fn to_direction_ref(&self, frame: Option<&SelectorFrameRef>) -> DirectionRef {
        match self {
            AxisRef::Axis(a) => DirectionRef::Cardinal(a.positive()).scoped_in(frame),
            AxisRef::Direction(d) => d.scoped_in(frame),
        }
    }
}

impl From<Axis> for AxisRef {
    fn from(axis: Axis) -> Self {
        AxisRef::Axis(axis)
    }
}

impl Serialize for AxisRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            AxisRef::Axis(a) => a.serialize(serializer),
            AxisRef::Direction(d) => d.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for AxisRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if let Some(s) = value.as_str() {
            match s {
                "x" => return Ok(AxisRef::Axis(Axis::X)),
                "y" => return Ok(AxisRef::Axis(Axis::Y)),
                "z" => return Ok(AxisRef::Axis(Axis::Z)),
                _ => {}
            }
        }
        serde_json::from_value::<DirectionRef>(value)
            .map(AxisRef::Direction)
            .map_err(D::Error::custom)
    }
}

/// Coordinate bands along X, Y, and/or Z (world or scoped by `in: frame`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxisBands {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<[f64; 2]>,
}

impl AxisBands {
    pub fn is_empty(&self) -> bool {
        self.x.is_none() && self.y.is_none() && self.z.is_none()
    }
}

/// One extrema constraint along a direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisExtreme {
    pub direction: DirectionRef,
    pub extreme: Extreme,
}

/// Unified composable AST over Faces, Edges, and Vertices.
///
/// Explicitly separates:
/// 1. Filter predicates ([`SelectorExpr::Where`])
/// 2. Set algebra ([`SelectorExpr::And`], [`SelectorExpr::Any`], [`SelectorExpr::Not`])
/// 3. Scoped reduction ([`SelectorExpr::Reduce`], ALWAYS computed over the surviving `input` set)
/// 4. Exact topology traversal ([`SelectorExpr::Traverse`])
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum SelectorExpr {
    All,
    Where {
        predicate: Predicate,
    },
    And {
        items: Vec<SelectorExpr>,
    },
    Any {
        items: Vec<SelectorExpr>,
    },
    Not {
        expr: Box<SelectorExpr>,
    },
    Reduce {
        input: Box<SelectorExpr>,
        reduce: ReduceOp,
    },
    Traverse {
        from: Box<SelectorExpr>,
        #[serde(default, skip_serializing_if = "Option::is_none", rename = "expectFrom")]
        expect_from: Option<EdgeExpectation>,
        step: Traversal,
    },
}

/// Atomic predicate over one Face, Edge, or Vertex (never computes extrema).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Predicate {
    GeneratedBy { tag: String },
    Curve { curve: CurveKind },
    Surface { surface: SurfaceKind },
    Role { role: EdgeRole },
    Facing { direction: DirectionRef },
    Dihedral { dihedral: Dihedral },
    Parallel { direction: DirectionRef },
    LongerThan { min_mm: f64 },
    On { tags: Vec<String> },
    Between { tags: [String; 2] },
}

/// Scoped reduction over a surviving entity set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReduceOp {
    /// Simultaneous extrema along one or more directions over the surviving set.
    At { axes: Vec<AxisExtreme> },
    /// Entity (or tied entities) nearest to `point` (world mm, or local to `frame` when set).
    Nearest {
        point: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame: Option<Box<FrameRef>>,
    },
    /// Entities whose coordinate `(pos - origin) · direction` lies in `[min, max]`.
    Band {
        direction: DirectionRef,
        origin: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none", rename = "originFrame")]
        origin_frame: Option<Box<FrameRef>>,
        min: f64,
        max: f64,
    },
}

/// Exact topological incidence traversal between entity kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Traversal {
    FaceEdges,
    EdgeFaces,
    FaceVertices,
    VertexEdges,
}

impl SelectorExpr {
    /// Every feature tag referenced by `on` or `between` anywhere in this AST.
    pub fn named_features(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.collect_named_features(&mut out);
        out
    }

    fn collect_named_features<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            SelectorExpr::All => {}
            SelectorExpr::Where { predicate } => match predicate {
                Predicate::On { tags } => out.extend(tags.iter().map(String::as_str)),
                Predicate::Between { tags: [a, b] } => {
                    out.push(a.as_str());
                    out.push(b.as_str());
                }
                _ => {}
            },
            SelectorExpr::And { items } | SelectorExpr::Any { items } => {
                for item in items {
                    item.collect_named_features(out);
                }
            }
            SelectorExpr::Not { expr } => expr.collect_named_features(out),
            SelectorExpr::Reduce { input, .. } => input.collect_named_features(out),
            SelectorExpr::Traverse { from, .. } => from.collect_named_features(out),
        }
    }

    /// Every `generatedBy` operation tag referenced anywhere in this AST.
    pub fn generated_by_tags(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.collect_generated_by(&mut out);
        out
    }

    fn collect_generated_by<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            SelectorExpr::All => {}
            SelectorExpr::Where {
                predicate: Predicate::GeneratedBy { tag },
            } => out.push(tag.as_str()),
            SelectorExpr::Where { .. } => {}
            SelectorExpr::And { items } | SelectorExpr::Any { items } => {
                for item in items {
                    item.collect_generated_by(out);
                }
            }
            SelectorExpr::Not { expr } => expr.collect_generated_by(out),
            SelectorExpr::Reduce { input, .. } => input.collect_generated_by(out),
            SelectorExpr::Traverse { from, .. } => from.collect_generated_by(out),
        }
    }

    /// Whether any positive branch explicitly asks for `dihedral: "smooth"`.
    pub fn asks_smooth(&self) -> bool {
        match self {
            SelectorExpr::Where {
                predicate: Predicate::Dihedral { dihedral: Dihedral::Smooth },
            } => true,
            SelectorExpr::And { items } | SelectorExpr::Any { items } => {
                items.iter().any(SelectorExpr::asks_smooth)
            }
            SelectorExpr::Reduce { input, .. } => input.asks_smooth(),
            _ => false,
        }
    }

    /// Whether any positive branch explicitly asks for `role: "boundary"`.
    pub fn asks_boundary(&self) -> bool {
        match self {
            SelectorExpr::Where {
                predicate: Predicate::Role { role: EdgeRole::Boundary },
            } => true,
            SelectorExpr::And { items } | SelectorExpr::Any { items } => {
                items.iter().any(SelectorExpr::asks_boundary)
            }
            SelectorExpr::Reduce { input, .. } => input.asks_boundary(),
            _ => false,
        }
    }

    /// Validate structural and geometric invariants of a `SelectorExpr`.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            SelectorExpr::All => Ok(()),
            SelectorExpr::Where { predicate } => match predicate {
                Predicate::Facing { direction } | Predicate::Parallel { direction } => {
                    direction.validate()
                }
                Predicate::LongerThan { min_mm } => {
                    if min_mm.is_finite() && *min_mm > 0.0 {
                        Ok(())
                    } else {
                        Err("longerThan must be a finite length in mm greater than zero".into())
                    }
                }
                Predicate::GeneratedBy { tag } if tag.trim().is_empty() => {
                    Err("generatedBy must name a tagged operation".into())
                }
                Predicate::On { tags } if tags.is_empty() || tags.iter().any(|t| t.trim().is_empty()) => {
                    Err("on must name one or more tagged features".into())
                }
                Predicate::Between { tags: [a, b] } if a.trim().is_empty() || b.trim().is_empty() => {
                    Err("between must name two tagged features".into())
                }
                _ => Ok(()),
            },
            SelectorExpr::And { items } | SelectorExpr::Any { items } => {
                if items.is_empty() {
                    return Err("composite selector requires at least one branch".into());
                }
                for item in items {
                    item.validate()?;
                }
                Ok(())
            }
            SelectorExpr::Not { expr } => expr.validate(),
            SelectorExpr::Reduce { input, reduce } => {
                input.validate()?;
                match reduce {
                    ReduceOp::At { axes } => {
                        if axes.is_empty() {
                            return Err("at reduction requires at least one axis".into());
                        }
                        for axis in axes {
                            axis.direction.validate()?;
                        }
                        Ok(())
                    }
                    ReduceOp::Nearest { point, frame } => {
                        if !point.iter().copied().all(f64::is_finite) {
                            return Err("nearest point must contain finite coordinates".into());
                        }
                        if let Some(f) = frame {
                            f.validate()?;
                        }
                        Ok(())
                    }
                    ReduceOp::Band {
                        direction,
                        origin,
                        origin_frame,
                        min,
                        max,
                    } => {
                        direction.validate()?;
                        if let Some(f) = origin_frame {
                            f.validate()?;
                        }
                        if !origin.iter().copied().all(f64::is_finite) || !min.is_finite() || !max.is_finite() {
                            return Err("band bounds must be finite numbers".into());
                        }
                        if min > max {
                            return Err(format!("band min {min} is above max {max}"));
                        }
                        Ok(())
                    }
                }
            }
            SelectorExpr::Traverse { from, expect_from, .. } => {
                from.validate()?;
                if let Some(expect) = expect_from {
                    expect.check_for("source entity")?;
                }
                Ok(())
            }
        }
    }
}
