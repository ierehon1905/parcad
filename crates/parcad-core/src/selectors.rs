//! The unified selector language over B-rep Faces, Edges, and Vertices.
//!
//! A selector describes geometry rather than transient OCCT topology indices.
//! Authored selectors (compact directional strings, v1/v2 query objects,
//! face-to-edge traversals, or direct AST nodes) all normalize via
//! [`crate::compat`] into one composable [`SelectorExpr`] AST that the kernel
//! evaluates uniformly.
//!
//! The syntax validator is mirrored in `app/src/selectors.ts` and kept in
//! lockstep by the shared corpus in `eval/selectors.json`.

use std::fmt;
use std::ops::Range;

use anyhow::Result;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

pub use crate::selector_expr::{
    AxisBands, AxisExtreme, AxisRef, DirectionRef, EntityKind, Predicate, ReduceOp, SelectorExpr,
    SelectorFrame, SelectorFrameRef, SurfaceKind, Traversal,
};
use crate::selector_validate::{check_from_faces, render};
pub use crate::selector_validate::{
    check_query_shape, QueryKind, EDGE_QUERY_KEYS, FACE_QUERY_KEYS, VERTEX_QUERY_KEYS,
};

// ---------------------------------------------------------------------------
// Authored selector wire types (EdgeSelector, FaceSelector, VertexSelector)
// ---------------------------------------------------------------------------

/// An authored edge reference: compact directional string (v1), query object
/// (v1/v2), face-to-edge traversal (`shape.faces(...).edges(...)`), or direct
/// [`SelectorExpr`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum EdgeSelector {
    Directional(String),
    Expr(SelectorExpr),
    FromFaces {
        faces: FaceSelector,
        #[serde(default, skip_serializing_if = "Option::is_none", rename = "expectFaces")]
        expect_faces: Option<EdgeExpectation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edges: Option<Box<EdgeSelector>>,
    },
    Query(EdgeQuery),
}

impl<'de> Deserialize<'de> for EdgeSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(source) => Ok(Self::Directional(source)),
            Value::Object(obj) if obj.contains_key("op") => {
                let expr: SelectorExpr =
                    serde_json::from_value(Value::Object(obj)).map_err(D::Error::custom)?;
                expr.validate().map_err(D::Error::custom)?;
                Ok(Self::Expr(expr))
            }
            Value::Object(obj) if obj.contains_key("faces") => {
                check_from_faces(&obj).map_err(D::Error::custom)?;
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase", deny_unknown_fields)]
                struct RawFromFaces {
                    faces: FaceSelector,
                    #[serde(default)]
                    expect_faces: Option<EdgeExpectation>,
                    #[serde(default)]
                    edges: Option<Box<EdgeSelector>>,
                }
                let raw: RawFromFaces =
                    serde_json::from_value(Value::Object(obj)).map_err(D::Error::custom)?;
                if let Some(exp) = &raw.expect_faces {
                    exp.check_for("face").map_err(D::Error::custom)?;
                }
                Ok(Self::FromFaces {
                    faces: raw.faces,
                    expect_faces: raw.expect_faces,
                    edges: raw.edges,
                })
            }
            Value::Object(query) => {
                check_query_shape(&query, QueryKind::Edge).map_err(D::Error::custom)?;
                serde_json::from_value(Value::Object(query))
                    .map(Self::Query)
                    .map_err(D::Error::custom)
            }
            other => Err(D::Error::custom(format!(
                "an edge selector is a string such as \">Z\" or a query such as \
                 {{ dihedral: \"convex\" }}, not {}",
                render(&other)
            ))),
        }
    }
}

/// An authored face reference: query object (`FaceQuery`) or direct [`SelectorExpr`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FaceSelector {
    Expr(SelectorExpr),
    Query(FaceQuery),
}

impl<'de> Deserialize<'de> for FaceSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Object(obj) if obj.contains_key("op") => {
                let expr: SelectorExpr =
                    serde_json::from_value(Value::Object(obj)).map_err(D::Error::custom)?;
                expr.validate().map_err(D::Error::custom)?;
                Ok(Self::Expr(expr))
            }
            Value::Object(query) => {
                check_query_shape(&query, QueryKind::Face).map_err(D::Error::custom)?;
                serde_json::from_value(Value::Object(query))
                    .map(Self::Query)
                    .map_err(D::Error::custom)
            }
            other => Err(D::Error::custom(format!(
                "a face selector is a query such as {{ facing: \"+z\" }} or {{ surface: \"cylinder\" }}, not {}",
                render(&other)
            ))),
        }
    }
}

/// A selected set of B-rep faces, optionally guarded by its cardinality.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceTarget {
    pub selector: FaceSelector,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<EdgeExpectation>,
}

impl<'de> Deserialize<'de> for FaceTarget {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Raw {
            selector: FaceSelector,
            #[serde(default)]
            expect: Option<EdgeExpectation>,
        }
        let raw = Raw::deserialize(deserializer)?;
        if let Some(exp) = &raw.expect {
            exp.check_for("face").map_err(D::Error::custom)?;
        }
        Ok(Self {
            selector: raw.selector,
            expect: raw.expect,
        })
    }
}

/// An authored vertex reference for a corner treatment.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum VertexSelector {
    Directional(String),
    Expr(SelectorExpr),
    Query(VertexQuery),
}

impl<'de> Deserialize<'de> for VertexSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(source) => Ok(Self::Directional(source)),
            Value::Object(obj) if obj.contains_key("op") => {
                let expr: SelectorExpr =
                    serde_json::from_value(Value::Object(obj)).map_err(D::Error::custom)?;
                expr.validate().map_err(D::Error::custom)?;
                Ok(Self::Expr(expr))
            }
            Value::Object(query) => {
                check_query_shape(&query, QueryKind::Vertex).map_err(D::Error::custom)?;
                serde_json::from_value(Value::Object(query))
                    .map(Self::Query)
                    .map_err(D::Error::custom)
            }
            other => Err(D::Error::custom(format!(
                "a vertex selector is a string such as \">X and >Y and >Z\" or a query such as \
                 {{ at: {{ z: \"max\" }} }}, not {}",
                render(&other)
            ))),
        }
    }
}

impl fmt::Display for EdgeSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&serde_json::to_string(self).unwrap_or_default())
    }
}

impl fmt::Display for FaceSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&serde_json::to_string(self).unwrap_or_default())
    }
}

impl fmt::Display for VertexSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&serde_json::to_string(self).unwrap_or_default())
    }
}

// ---------------------------------------------------------------------------
// Authored query objects (EdgeQuery, FaceQuery, VertexQuery)
// ---------------------------------------------------------------------------

/// A composable query over B-rep vertex positions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VertexQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<EdgeExtrema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<AxisBands>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearest: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "in")]
    pub in_frame: Option<SelectorFrameRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub any: Option<Vec<VertexQuery>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not: Option<Box<VertexQuery>>,
}

impl VertexQuery {
    pub fn is_empty(&self) -> bool {
        self.at.as_ref().is_none_or(EdgeExtrema::is_empty)
            && self.band.as_ref().is_none_or(AxisBands::is_empty)
            && self.nearest.is_none()
            && self.any.as_ref().is_none_or(Vec::is_empty)
            && self.not.is_none()
    }
}

/// A post-condition for a selector-backed operation (edges, faces, or vertices).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EdgeExpectation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_least: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_most: Option<usize>,
}

impl EdgeExpectation {
    pub fn failure(&self, actual: usize, what: &str) -> Option<String> {
        if let Some(count) = self.count {
            if actual != count {
                return Some(format!("expected {count} {what}(s), but matched {actual}"));
            }
        }
        if let Some(least) = self.at_least {
            if actual < least {
                return Some(format!("expected at least {least} {what}(s), but matched {actual}"));
            }
        }
        if let Some(most) = self.at_most {
            if actual > most {
                return Some(format!("expected at most {most} {what}(s), but matched {actual}"));
            }
        }
        None
    }

    pub fn check(&self) -> Result<(), String> {
        self.check_for("edge")
    }

    pub fn check_for(&self, what: &str) -> Result<(), String> {
        if self.count.is_none() && self.at_least.is_none() && self.at_most.is_none() {
            return Err("an expectation names count, atLeast or atMost".into());
        }
        if self.count == Some(0) || self.at_most == Some(0) {
            return Err(format!(
                "a selection must match at least one {what}, so an expectation of zero can never hold"
            ));
        }
        if let (Some(least), Some(most)) = (self.at_least, self.at_most) {
            if least > most {
                return Err(format!("atLeast {least} is above atMost {most}, which nothing can satisfy"));
            }
        }
        if let (Some(count), Some(least)) = (self.count, self.at_least) {
            if count < least {
                return Err(format!("count {count} is below atLeast {least}, which nothing can satisfy"));
            }
        }
        if let (Some(count), Some(most)) = (self.count, self.at_most) {
            if count > most {
                return Err(format!("count {count} is above atMost {most}, which nothing can satisfy"));
            }
        }
        Ok(())
    }
}

/// A composable query over B-rep faces.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaceQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfaceKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<DirectionRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel: Option<AxisRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Names>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<EdgeExtrema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<AxisBands>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearest: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "in")]
    pub in_frame: Option<SelectorFrameRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub any: Option<Vec<FaceQuery>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not: Option<Box<FaceQuery>>,
}

impl FaceQuery {
    pub fn is_empty(&self) -> bool {
        self.surface.is_none()
            && self.facing.is_none()
            && self.parallel.is_none()
            && self.on.is_none()
            && self.at.as_ref().is_none_or(EdgeExtrema::is_empty)
            && self.band.as_ref().is_none_or(AxisBands::is_empty)
            && self.nearest.is_none()
            && self.any.as_ref().is_none_or(Vec::is_empty)
            && self.not.is_none()
    }
}

/// A composable, AI-readable edge query (v1 + v2).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EdgeQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<CurveKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<EdgeRole>,
    /// Match edges bordering at least one face facing this direction (v2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<DirectionRef>,
    /// Legacy v1 spelling of `facing` (`{ faceNormal: "+z" }`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjacent_to: Option<AdjacentFace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<EdgeExtrema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<AxisBands>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearest: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "in")]
    pub in_frame: Option<SelectorFrameRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dihedral: Option<Dihedral>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel: Option<AxisRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub longer_than: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Names>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub between: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub any: Option<Vec<EdgeQuery>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not: Option<Box<EdgeQuery>>,
}

/// One tag or several, as `"lip"` or `["arm", "hub"]` in source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Names {
    One(String),
    Many(Vec<String>),
}

impl Names {
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        match self {
            Names::One(name) => std::slice::from_ref(name).iter().map(String::as_str),
            Names::Many(names) => names.as_slice().iter().map(String::as_str),
        }
    }
}

impl EdgeQuery {
    pub fn is_empty(&self) -> bool {
        self.generated_by.is_none()
            && self.curve.is_none()
            && self.role.is_none()
            && self.facing.is_none()
            && self.adjacent_to.is_none()
            && self.at.as_ref().is_none_or(EdgeExtrema::is_empty)
            && self.band.as_ref().is_none_or(AxisBands::is_empty)
            && self.nearest.is_none()
            && self.dihedral.is_none()
            && self.parallel.is_none()
            && self.longer_than.is_none()
            && self.on.is_none()
            && self.between.is_none()
            && self.any.as_ref().is_none_or(Vec::is_empty)
            && self.not.is_none()
    }

    pub fn named_features(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.on.iter().flat_map(Names::iter).collect();
        if let Some([a, b]) = &self.between {
            names.push(a);
            names.push(b);
        }
        if let Some(any) = &self.any {
            for branch in any {
                names.extend(branch.named_features());
            }
        }
        if let Some(not) = &self.not {
            names.extend(not.named_features());
        }
        names
    }

    pub fn validate(&self) -> Result<(), String> {
        if let Some(frame) = &self.in_frame {
            frame.validate()?;
        }
        if let Some(any) = &self.any {
            if any.is_empty() {
                return Err("an edge query's any is empty; give at least one branch query".into());
            }
            for branch in any {
                if branch.is_empty() {
                    return Err("an edge query's any contains an empty branch".into());
                }
                branch.validate()?;
            }
        }
        let Some(not) = &self.not else { return Ok(()) };
        if not.not.is_some() {
            return Err(
                "an edge query's not holds another not; one level is all there is, and two \
                 negations are a positive term — say that instead"
                    .to_string(),
            );
        }
        if not.is_empty() {
            return Err(
                "an edge query's not is empty, so it would take nothing away; give it a term, \
                 e.g. not: { parallel: \"z\" }"
                    .to_string(),
            );
        }
        not.validate()
    }
}

/// The angle two faces make along an edge, seen from the material's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dihedral {
    Convex,
    Concave,
    Smooth,
}

/// Supported exact curve categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CurveKind {
    Line,
    Circle,
    Spline,
}

/// The material relationship of an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeRole {
    Hole,
    Boundary,
}

/// Legacy v1 face relationship for an edge query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdjacentFace {
    pub face_normal: AxisDirection,
}

/// A cardinal oriented normal, encoded in source as `"+z"`, `"-x"`, etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AxisDirection {
    #[serde(rename = "+x")]
    PosX,
    #[serde(rename = "-x")]
    NegX,
    #[serde(rename = "+y")]
    PosY,
    #[serde(rename = "-y")]
    NegY,
    #[serde(rename = "+z")]
    PosZ,
    #[serde(rename = "-z")]
    NegZ,
}

impl AxisDirection {
    pub fn parse_word(word: &str) -> Option<Self> {
        match word {
            "+x" | "right" => Some(Self::PosX),
            "-x" | "left" => Some(Self::NegX),
            "+y" | "back" => Some(Self::PosY),
            "-y" | "front" => Some(Self::NegY),
            "+z" | "top" => Some(Self::PosZ),
            "-z" | "bottom" => Some(Self::NegZ),
            _ => None,
        }
    }

    pub const fn unit_vec(self) -> [f64; 3] {
        match self {
            Self::PosX => [1.0, 0.0, 0.0],
            Self::NegX => [-1.0, 0.0, 0.0],
            Self::PosY => [0.0, 1.0, 0.0],
            Self::NegY => [0.0, -1.0, 0.0],
            Self::PosZ => [0.0, 0.0, 1.0],
            Self::NegZ => [0.0, 0.0, -1.0],
        }
    }
}

/// Optional extrema for each axis (world, or local when `in: frame` is set).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeExtrema {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Extreme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Extreme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<Extreme>,
}

impl EdgeExtrema {
    pub fn is_empty(&self) -> bool {
        self.x.is_none() && self.y.is_none() && self.z.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Extreme {
    Min,
    Max,
}

/// A document-space cardinal axis; `"x"`, `"y"` or `"z"` in an edge query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const fn component(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    pub const fn positive(self) -> AxisDirection {
        match self {
            Axis::X => AxisDirection::PosX,
            Axis::Y => AxisDirection::PosY,
            Axis::Z => AxisDirection::PosZ,
        }
    }
}

// ---------------------------------------------------------------------------
// Legacy compact directional string grammar (`">Z and >Y and |X"`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeSelectorTerm {
    Max(Axis),
    Min(Axis),
    Parallel(Axis),
}

impl EdgeSelectorTerm {
    pub fn to_source(self) -> String {
        let (prefix, axis) = match self {
            EdgeSelectorTerm::Max(axis) => ('>', axis),
            EdgeSelectorTerm::Min(axis) => ('<', axis),
            EdgeSelectorTerm::Parallel(axis) => ('|', axis),
        };
        format!("{prefix}{}", ["X", "Y", "Z"][axis.component()])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpannedTerm {
    pub term: EdgeSelectorTerm,
    pub span: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectorError {
    pub message: String,
    pub span: Range<usize>,
}

impl fmt::Display for SelectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SelectorError {}

pub fn parse_edge_selector(source: &str) -> Result<Vec<EdgeSelectorTerm>> {
    Ok(parse_edge_selector_spanned(source)?
        .into_iter()
        .map(|spanned| spanned.term)
        .collect())
}

pub fn parse_vertex_selector(source: &str) -> Result<Vec<EdgeSelectorTerm>> {
    Ok(parse_vertex_selector_spanned(source)?
        .into_iter()
        .map(|spanned| spanned.term)
        .collect())
}

pub fn parse_edge_selector_spanned(source: &str) -> Result<Vec<SpannedTerm>, SelectorError> {
    let leading = source.len() - source.trim_start().len();
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(SelectorError {
            message: "edge selector is empty; use a term such as >Z or |X".into(),
            span: 0..source.len(),
        });
    }
    let mut terms = Vec::new();
    let mut at = 0;
    for (found, separator) in trimmed.match_indices(" and ").chain([(trimmed.len(), "")]) {
        let span = leading + at..leading + found;
        terms.push(SpannedTerm {
            term: parse_term(&trimmed[at..found], span.clone())?,
            span,
        });
        at = found + separator.len();
    }
    Ok(terms)
}

pub fn parse_vertex_selector_spanned(source: &str) -> Result<Vec<SpannedTerm>, SelectorError> {
    let terms = parse_edge_selector_spanned(source)?;
    if let Some(parallel) = terms
        .iter()
        .find(|spanned| matches!(spanned.term, EdgeSelectorTerm::Parallel(_)))
    {
        return Err(SelectorError {
            message: "vertex selectors use only >X or <X extrema; |X applies to edges".into(),
            span: parallel.span.clone(),
        });
    }
    Ok(terms)
}

pub fn wider_language(term: &str) -> String {
    let lower = term.to_ascii_lowercase();
    let reached_for: Vec<&str> = ["not", "or", "and not", "(", ")"]
        .into_iter()
        .filter(|word| match *word {
            "(" | ")" => term.contains(word),
            word => lower.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w == word),
        })
        .collect();
    if reached_for.is_empty() {
        return String::new();
    }
    format!(
        ". The compact form joins terms with `and` only; the query form says the rest: \
         {{ any: [{{ at: {{ z: \"max\" }} }}, {{ at: {{ z: \"min\" }} }}] }} for either, \
         {{ dihedral: \"convex\", not: {{ parallel: \"z\" }} }} for all but. check_selector parses one \
         without building anything"
    )
}

fn parse_term(term: &str, span: Range<usize>) -> Result<EdgeSelectorTerm, SelectorError> {
    let bad = |message: String| SelectorError { message, span };
    let bytes = term.as_bytes();
    if bytes.len() != 2 {
        return Err(bad(format!(
            "invalid edge-selector term {term:?}; expected >X, <Y, or |Z (joined with `and`){}",
            wider_language(term)
        )));
    }
    let axis = match bytes[1].to_ascii_uppercase() {
        b'X' => Axis::X,
        b'Y' => Axis::Y,
        b'Z' => Axis::Z,
        _ => {
            return Err(bad(format!(
                "invalid edge-selector axis in {term:?}; expected X, Y, or Z"
            )))
        }
    };
    match bytes[0] {
        b'>' => Ok(EdgeSelectorTerm::Max(axis)),
        b'<' => Ok(EdgeSelectorTerm::Min(axis)),
        b'|' => Ok(EdgeSelectorTerm::Parallel(axis)),
        _ => Err(bad(format!(
            "invalid edge-selector term {term:?}; expected >X, <Y, or |Z{}",
            wider_language(term)
        ))),
    }
}

#[cfg(test)]
#[path = "selectors_tests.rs"]
mod tests;
