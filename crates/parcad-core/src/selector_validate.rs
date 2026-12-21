//! Strict query-object shape validation with typo hints.
//!
//! `queryShapeError` in `app/src/selectors.ts` is the same check in the same
//! words; the `queries` in `eval/selectors.json` hold the two together.

use serde_json::{Map, Value};

/// Every key an edge query reads, in the order a refusal lists them.
pub const EDGE_QUERY_KEYS: [&str; 16] = [
    "generatedBy",
    "curve",
    "role",
    "facing",
    "adjacentTo",
    "at",
    "band",
    "nearest",
    "in",
    "dihedral",
    "parallel",
    "longerThan",
    "on",
    "between",
    "any",
    "not",
];

/// Every key a face query reads, in the order a refusal lists them.
pub const FACE_QUERY_KEYS: [&str; 10] = [
    "surface",
    "facing",
    "parallel",
    "on",
    "at",
    "band",
    "nearest",
    "in",
    "any",
    "not",
];

/// Every key a vertex query reads, in the order a refusal lists them.
pub const VERTEX_QUERY_KEYS: [&str; 6] = ["at", "band", "nearest", "in", "any", "not"];

const FACE_NORMALS: [&str; 6] = ["+x", "-x", "+y", "-y", "+z", "-z"];
const FACE_WORDS: [&str; 6] = ["top", "bottom", "front", "back", "left", "right"];
const PARALLEL_WORDS: [&str; 9] = ["x", "y", "z", "+x", "-x", "+y", "-y", "+z", "-z"];
const SURFACE_KINDS: [&str; 6] = ["plane", "cylinder", "cone", "sphere", "torus", "bspline"];
const FRAME_KEYS: [&str; 4] = ["origin", "x", "y", "z"];

/// Which query object a key was found in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
    Edge,
    Face,
    Vertex,
}

impl QueryKind {
    fn noun(self) -> &'static str {
        match self {
            QueryKind::Edge => "an edge query",
            QueryKind::Face => "a face query",
            QueryKind::Vertex => "a vertex query",
        }
    }

    fn keys(self) -> &'static [&'static str] {
        match self {
            QueryKind::Edge => &EDGE_QUERY_KEYS,
            QueryKind::Face => &FACE_QUERY_KEYS,
            QueryKind::Vertex => &VERTEX_QUERY_KEYS,
        }
    }
}

/// Refuse a key a query object does not read, or a nested field value it
/// cannot use, naming what to write instead.
pub fn check_query_shape(query: &Map<String, Value>, kind: QueryKind) -> Result<(), String> {
    let known = kind.keys();
    let noun = kind.noun();
    let listing = format!("Its keys are {}.", list(known.iter().map(|k| (*k).to_string())));
    if let Some(named) = unknown_keys(query, known, |key, value| query_key_hint(key, value, known, kind)) {
        return Err(format!("{noun} {named}. {listing}"));
    }
    if let Some(at) = query.get("at") {
        check_at(at)?;
    }
    if let Some(band) = query.get("band") {
        check_band(band)?;
    }
    if let Some(nearest) = query.get("nearest") {
        check_nearest(nearest)?;
    }
    if let Some(frame) = query.get("in") {
        check_in_frame(frame)?;
    }
    if let Some(facing) = query.get("facing") {
        check_facing(facing)?;
    }
    if let Some(parallel) = query.get("parallel") {
        check_parallel(parallel)?;
    }
    if let Some(surface) = query.get("surface") {
        check_surface(surface)?;
    }
    if let Some(adjacent) = query.get("adjacentTo") {
        check_adjacent_to(adjacent)?;
    }
    if let Some(any) = query.get("any") {
        check_any(any, kind)?;
    }
    if let Some(not) = query.get("not") {
        check_not(not, kind)?;
    }
    Ok(())
}

/// Validate `{ faces, expectFaces?, edges? }` face-traversal edge selector.
pub fn check_from_faces(object: &Map<String, Value>) -> Result<(), String> {
    const KNOWN: [&str; 3] = ["faces", "expectFaces", "edges"];
    if let Some(named) = unknown_keys(object, &KNOWN, |key, value| {
        let normal = normalize(key);
        KNOWN.iter().find(|f| normalize(f) == normal).map(|f| spelled(f, value))
    }) {
        return Err(format!(
            "a face-edges selector {named}. Its keys are faces, expectFaces and edges."
        ));
    }
    match object.get("faces") {
        Some(Value::Object(face_obj)) => {
            if !face_obj.contains_key("op") {
                check_query_shape(face_obj, QueryKind::Face)?;
            }
        }
        other => {
            return Err(format!(
                "faces in a face-edges selector must be a face query such as {{ facing: \"+z\" }}, not {}",
                render(other.unwrap_or(&Value::Null))
            ));
        }
    }
    Ok(())
}

fn check_not(not: &Value, kind: QueryKind) -> Result<(), String> {
    if not.is_null() {
        return Ok(());
    }
    let noun = kind.noun();
    let example = match kind {
        QueryKind::Edge => r#"not: { parallel: "z" }"#,
        QueryKind::Face => r#"not: { facing: "-z" }"#,
        QueryKind::Vertex => r#"not: { at: { z: "min" } }"#,
    };
    let Some(inner) = not.as_object() else {
        return Err(format!(
            "{noun}'s not is {}, where it takes a query of its own, e.g. {example}",
            render(not)
        ));
    };
    if inner.contains_key("not") {
        return Err(format!(
            "{noun}'s not holds another not; one level is all there is, and \
             two negations are a positive term — say that instead"
        ));
    }
    if inner.is_empty() {
        return Err(format!(
            "{noun}'s not is empty, so it would take nothing away; give it a \
             term, e.g. {example}"
        ));
    }
    check_query_shape(inner, kind)
}

fn check_any(any: &Value, kind: QueryKind) -> Result<(), String> {
    if any.is_null() {
        return Ok(());
    }
    let noun = kind.noun();
    let example = match kind {
        QueryKind::Edge => r#"any: [{ parallel: "x" }, { parallel: "y" }]"#,
        QueryKind::Face => r#"any: [{ facing: "+z" }, { facing: "-z" }]"#,
        QueryKind::Vertex => r#"any: [{ at: { z: "max" } }, { at: { z: "min" } }]"#,
    };
    let Some(items) = any.as_array() else {
        return Err(format!(
            "{noun}'s any is {}, where it takes a list of queries, e.g. {example}",
            render(any)
        ));
    };
    if items.is_empty() {
        return Err(format!(
            "{noun}'s any is empty; give at least one branch query, e.g. {example}"
        ));
    }
    for (i, item) in items.iter().enumerate() {
        let Some(inner) = item.as_object() else {
            return Err(format!(
                "{noun}'s any[{i}] is {}, where each branch must be a query object",
                render(item)
            ));
        };
        if inner.is_empty() {
            return Err(format!(
                "{noun}'s any[{i}] is empty; give it at least one query term"
            ));
        }
        check_query_shape(inner, kind)?;
    }
    Ok(())
}

/// `has no key "a" (write b instead)`, or `None` when every key is known.
fn unknown_keys(
    object: &Map<String, Value>,
    known: &[&str],
    hint: impl Fn(&str, &Value) -> Option<String>,
) -> Option<String> {
    let mut unknown: Vec<&String> = object
        .keys()
        .filter(|k| !known.contains(&k.as_str()))
        .collect();
    if unknown.is_empty() {
        return None;
    }
    unknown.sort();
    let named = unknown
        .iter()
        .map(|key| match hint(key, &object[key.as_str()]) {
            Some(fix) => format!("\"{key}\" (write {fix} instead)"),
            None => format!("\"{key}\""),
        });
    let noun = if unknown.len() == 1 { "key" } else { "keys" };
    Some(format!("has no {noun} {}", list(named)))
}

fn query_key_hint(key: &str, value: &Value, known: &[&str], kind: QueryKind) -> Option<String> {
    let normal = normalize(key);
    if let Some(field) = known.iter().find(|field| normalize(field) == normal) {
        return Some(spelled(field, value));
    }
    let text = value.as_str();
    let synonym = match normal.as_str() {
        "facenormal" | "normal" if known.contains(&"facing") => {
            return Some(format!(
                "facing: {}",
                render(&Value::from(text.unwrap_or("+z")))
            ));
        }
        "x" | "y" | "z" => {
            return Some(format!(
                "at: {{ {normal}: {} }}",
                render(&Value::from(text.unwrap_or("max")))
            ));
        }
        "top" => return Some("at: { z: \"max\" }".into()),
        "bottom" => return Some("at: { z: \"min\" }".into()),
        "count" => {
            return Some(match value.as_u64().filter(|n| *n > 0) {
                Some(n) => format!(".expect({{ count: {n} }}) on the selection"),
                None => ".expect({ count }) on the selection".into(),
            });
        }
        "expect" => return Some(".expect({ count }) on the selection".into()),
        "tag" | "tags" | "feature" | "features" => "on",
        "length" | "minlength" => "longerThan",
        "type" | "kind" => match kind {
            QueryKind::Face => "surface",
            _ => "curve",
        },
        "surfacekind" | "surfacetype" => "surface",
        "along" | "axis" => "parallel",
        "angle" | "convexity" => "dihedral",
        "frame" => "in",
        "or" => "any",
        _ => return None,
    };
    known.contains(&synonym).then(|| spelled(synonym, value))
}

fn check_at(at: &Value) -> Result<(), String> {
    let axes = match at {
        Value::Null => return Ok(()),
        Value::Object(axes) => axes,
        other => {
            return Err(format!(
                "at is an object of axes, e.g. at: {{ z: \"max\" }}, not {}.",
                render(other)
            ))
        }
    };
    let hint = |key: &str, value: &Value| match normalize(key).as_str() {
        axis @ ("x" | "y" | "z") => Some(spelled(axis, value)),
        "top" => Some("z: \"max\"".into()),
        "bottom" => Some("z: \"min\"".into()),
        _ => None,
    };
    if let Some(named) = unknown_keys(axes, &["x", "y", "z"], hint) {
        return Err(format!(
            "at {named}. Its keys are x, y and z, e.g. at: {{ z: \"max\" }}."
        ));
    }
    for axis in ["x", "y", "z"] {
        match axes.get(axis) {
            None | Some(Value::Null) => {}
            Some(Value::String(extreme)) if extreme == "min" || extreme == "max" => {}
            Some(other) => {
                let fix = other
                    .as_str()
                    .map(str::to_lowercase)
                    .filter(|e| e == "min" || e == "max")
                    .map(|e| format!(" (write \"{e}\" instead)"))
                    .unwrap_or_default();
                return Err(format!(
                    "at.{axis} must be \"min\" or \"max\", not {}{fix}.",
                    render(other)
                ));
            }
        }
    }
    Ok(())
}

fn check_band(band: &Value) -> Result<(), String> {
    let axes = match band {
        Value::Null => return Ok(()),
        Value::Object(axes) => axes,
        other => {
            return Err(format!(
                "band is an object of [min, max] ranges, e.g. band: {{ z: [0, 10] }}, not {}.",
                render(other)
            ))
        }
    };
    let hint = |key: &str, value: &Value| match normalize(key).as_str() {
        axis @ ("x" | "y" | "z") => Some(spelled(axis, value)),
        _ => None,
    };
    if let Some(named) = unknown_keys(axes, &["x", "y", "z"], hint) {
        return Err(format!(
            "band {named}. Its keys are x, y and z, e.g. band: {{ z: [0, 10] }}."
        ));
    }
    for axis in ["x", "y", "z"] {
        match axes.get(axis) {
            None | Some(Value::Null) => {}
            Some(Value::Array(pair)) if pair.len() == 2 => {
                let (Some(lo), Some(hi)) = (
                    pair[0].as_f64().filter(|n| n.is_finite()),
                    pair[1].as_f64().filter(|n| n.is_finite()),
                ) else {
                    return Err(format!(
                        "band.{axis} must be [min, max] in mm, not {}.",
                        render(&Value::Array(pair.clone()))
                    ));
                };
                if lo > hi {
                    return Err(format!(
                        "band.{axis} has min {lo} above max {hi}; write [{hi}, {lo}] instead."
                    ));
                }
            }
            Some(other) => {
                return Err(format!(
                    "band.{axis} must be [min, max] in mm, not {}.",
                    render(other)
                ));
            }
        }
    }
    Ok(())
}

fn check_nearest(nearest: &Value) -> Result<(), String> {
    if nearest.is_null() {
        return Ok(());
    }
    if vec3_from_value(nearest).is_some() {
        return Ok(());
    }
    Err(format!(
        "nearest must be a point [x, y, z] in mm, not {}.",
        render(nearest)
    ))
}

fn check_in_frame(frame: &Value) -> Result<(), String> {
    if frame.is_null() {
        return Ok(());
    }
    let Some(obj) = frame.as_object() else {
        return Err(format!(
            "in must be a Frame (from frame(), shape.frame() or shape.face()), not {}.",
            render(frame)
        ));
    };
    if obj.contains_key("local") {
        return Err(
            "in takes a world Frame, not a LocalFrame from toLocal(); convert it with frame.toWorld(local)."
                .to_string(),
        );
    }
    if obj.contains_key("kind") {
        let fref: crate::frame_ref::FrameRef =
            serde_json::from_value(frame.clone()).map_err(|e| format!("in frame ref: {e}"))?;
        return fref.validate().map_err(|e| format!("in frame ref: {e}"));
    }
    if let Some(named) = unknown_keys(obj, &FRAME_KEYS, |key, value| {
        let normal = normalize(key);
        FRAME_KEYS.iter().find(|f| normalize(f) == normal).map(|f| spelled(f, value))
    }) {
        return Err(format!("in {named}. A frame has origin, x, y and z."));
    }
    let Some(_origin) = obj.get("origin").and_then(vec3_from_value) else {
        return Err("in must be an orthonormal Frame with finite origin, x, y and z vectors.".into());
    };
    let (Some(x), Some(y), Some(z)) = (
        obj.get("x").and_then(vec3_from_value),
        obj.get("y").and_then(vec3_from_value),
        obj.get("z").and_then(vec3_from_value),
    ) else {
        return Err("in must be an orthonormal Frame with finite origin, x, y and z vectors.".into());
    };
    if !is_orthonormal(x, y, z) {
        return Err("in must be an orthonormal Frame with unit x, y and z axes.".into());
    }
    Ok(())
}

fn check_facing(facing: &Value) -> Result<(), String> {
    match facing {
        Value::Null => Ok(()),
        Value::String(s) if FACE_NORMALS.contains(&s.as_str()) || FACE_WORDS.contains(&s.as_str()) => Ok(()),
        Value::Array(_) => {
            if non_zero_vec3(facing).is_some() {
                Ok(())
            } else {
                Err(format!(
                    "facing vector must be three finite numbers [x, y, z] with non-zero length, not {}.",
                    render(facing)
                ))
            }
        }
        Value::Object(obj) if obj.contains_key("frame") && obj.contains_key("axis") => {
            check_frame_axis_obj(obj, "facing")
        }
        other => {
            let fix = other
                .as_str()
                .and_then(loose_facing)
                .map(|word| format!(" (write \"{word}\" instead)"))
                .unwrap_or_default();
            Err(format!(
                "facing must be \"+x\", \"-x\", \"+y\", \"-y\", \"+z\", \"-z\", \"top\", \"bottom\", \"front\", \"back\", \"left\", \"right\" or a non-zero [x, y, z] vector, not {}{fix}.",
                render(other)
            ))
        }
    }
}

fn check_parallel(parallel: &Value) -> Result<(), String> {
    match parallel {
        Value::Null => Ok(()),
        Value::String(s) if PARALLEL_WORDS.contains(&s.as_str()) => Ok(()),
        Value::Array(_) => {
            if non_zero_vec3(parallel).is_some() {
                Ok(())
            } else {
                Err(format!(
                    "parallel vector must be three finite numbers [x, y, z] with non-zero length, not {}.",
                    render(parallel)
                ))
            }
        }
        Value::Object(obj) if obj.contains_key("frame") && obj.contains_key("axis") => {
            check_frame_axis_obj(obj, "parallel")
        }
        other => {
            let fix = other
                .as_str()
                .map(str::to_lowercase)
                .filter(|s| PARALLEL_WORDS.contains(&s.as_str()))
                .map(|word| format!(" (write \"{word}\" instead)"))
                .unwrap_or_default();
            Err(format!(
                "parallel must be \"x\", \"y\", \"z\", a signed axis (\"+z\"), or a non-zero [x, y, z] vector, not {}{fix}.",
                render(other)
            ))
        }
    }
}

fn check_frame_axis_obj(obj: &Map<String, Value>, field: &str) -> Result<(), String> {
    if obj.len() != 2 {
        return Err(format!("{field} frame axis takes only frame and axis."));
    }
    check_in_frame(&obj["frame"])?;
    match obj["axis"].as_str() {
        Some(a) if FACE_NORMALS.contains(&a) => Ok(()),
        _ => Err(format!(
            "{field}.axis must be \"+x\", \"-x\", \"+y\", \"-y\", \"+z\" or \"-z\", not {}.",
            render(&obj["axis"])
        )),
    }
}

fn check_surface(surface: &Value) -> Result<(), String> {
    match surface {
        Value::Null => Ok(()),
        Value::String(s) if SURFACE_KINDS.contains(&s.as_str()) => Ok(()),
        other => {
            let fix = other
                .as_str()
                .and_then(loose_surface)
                .map(|kind| format!(" (write \"{kind}\" instead)"))
                .unwrap_or_default();
            Err(format!(
                "surface must be \"plane\", \"cylinder\", \"cone\", \"sphere\", \"torus\" or \"bspline\", not {}{fix}.",
                render(other)
            ))
        }
    }
}

fn check_adjacent_to(adjacent: &Value) -> Result<(), String> {
    let fields = match adjacent {
        Value::Null => return Ok(()),
        Value::Object(fields) => fields,
        other => {
            let normal = other.as_str().and_then(face_normal).unwrap_or("+z");
            return Err(format!(
                "adjacentTo is an object, e.g. adjacentTo: {{ faceNormal: \"{normal}\" }}, not {}.",
                render(other)
            ));
        }
    };
    let hint = |key: &str, value: &Value| {
        matches!(normalize(key).as_str(), "facenormal" | "normal" | "facing")
            .then(|| spelled("faceNormal", value))
    };
    if let Some(named) = unknown_keys(fields, &["faceNormal"], hint) {
        return Err(format!(
            "adjacentTo {named}. Its only key is faceNormal, e.g. adjacentTo: {{ faceNormal: \"+z\" }}."
        ));
    }
    match fields.get("faceNormal") {
        None | Some(Value::Null) => {
            Err("adjacentTo needs faceNormal, e.g. adjacentTo: { faceNormal: \"+z\" }.".into())
        }
        Some(Value::String(normal)) if FACE_NORMALS.contains(&normal.as_str()) => Ok(()),
        Some(other) => {
            let fix = other
                .as_str()
                .and_then(face_normal)
                .map(|normal| format!(" (write \"{normal}\" instead)"))
                .unwrap_or_default();
            Err(format!(
                "adjacentTo.faceNormal must be \"+x\", \"-x\", \"+y\", \"-y\", \"+z\" or \"-z\", not {}{fix}.",
                render(other)
            ))
        }
    }
}

fn vec3_from_value(value: &Value) -> Option<[f64; 3]> {
    let arr = value.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    let x = arr[0].as_f64().filter(|n| n.is_finite())?;
    let y = arr[1].as_f64().filter(|n| n.is_finite())?;
    let z = arr[2].as_f64().filter(|n| n.is_finite())?;
    Some([x, y, z])
}

fn non_zero_vec3(value: &Value) -> Option<[f64; 3]> {
    let v = vec3_from_value(value)?;
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 1e-18).then_some(v)
}

pub(crate) fn is_orthonormal(x: [f64; 3], y: [f64; 3], z: [f64; 3]) -> bool {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |v: [f64; 3]| (dot(v, v) - 1.0).abs() <= 1e-3;
    let ortho = |a: [f64; 3], b: [f64; 3]| dot(a, b).abs() <= 1e-3;
    unit(x) && unit(y) && unit(z) && ortho(x, y) && ortho(y, z) && ortho(z, x)
}

/// The face normal a loosely written one means: `"+Z"` and `"z"` are `"+z"`.
fn face_normal(written: &str) -> Option<&'static str> {
    let lower = written.to_lowercase();
    let signed = if lower.len() == 1 {
        format!("+{lower}")
    } else {
        lower
    };
    FACE_NORMALS.into_iter().find(|n| *n == signed)
}

fn loose_facing(written: &str) -> Option<&'static str> {
    let lower = written.to_lowercase();
    if let Some(word) = FACE_WORDS.into_iter().find(|w| *w == lower) {
        return Some(word);
    }
    face_normal(written)
}

fn loose_surface(written: &str) -> Option<&'static str> {
    let lower = normalize(written);
    if let Some(kind) = SURFACE_KINDS.into_iter().find(|k| *k == lower) {
        return Some(kind);
    }
    match lower.as_str() {
        "flat" | "planar" => Some("plane"),
        "cylindrical" | "cyl" => Some("cylinder"),
        "conical" => Some("cone"),
        "spherical" => Some("sphere"),
        "toroidal" => Some("torus"),
        "spline" | "nurbs" | "bezier" | "freeform" => Some("bspline"),
        _ => None,
    }
}

fn spelled(key: &str, value: &Value) -> String {
    match value {
        Value::String(_) => format!("{key}: {}", render(value)),
        Value::Number(n) if n.is_i64() || n.is_u64() => format!("{key}: {n}"),
        _ => key.to_string(),
    }
}

fn normalize(key: &str) -> String {
    key.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

fn list(items: impl Iterator<Item = String>) -> String {
    let items: Vec<String> = items.collect();
    match items.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

pub(crate) fn render(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}
