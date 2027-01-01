//! Reading a graph that may have been written by another version of parcad.
//!
//! A graph and the host that builds it are often not the same build: the
//! editor bundle from a source tree posts to an installed app, a script is run
//! by `tools/run.ts` and handed to a released CLI, a worker comes from
//! `PARCAD_OCCT_WORKER`. So a graph states the features it uses that a host
//! might not have (`requires`, stamped by `app/src/dsl.ts`), a host refuses
//! the ones it does not know by name, and every other reading failure names
//! the node, the field and the fix instead of passing serde's words through.
//! See docs/ARCHITECTURE.md, "A graph says what it needs".

use crate::graph::{Doc, Node, LOCATED};
use serde::{Deserialize, Serialize};

/// A feature a graph uses that a host released before it cannot read.
///
/// Only the writer knows what a feature it invented is called and when it
/// arrived, so the entry carries both for a host that has never heard of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    /// Stable id; what a host matches against [`FEATURES`].
    pub feature: String,
    /// The last released version that cannot read it.
    #[serde(default)]
    pub after: String,
    /// The feature as a person would name it.
    #[serde(default)]
    pub what: String,
}

/// Every feature id this host reads. A feature is added here, and to
/// `GRAPH_FEATURES` in `app/src/dsl/features.ts`, in the change that adds it to the
/// graph; `parcad-host`'s `every_graph_feature_is_stamped_and_read` holds the
/// two lists together.
pub const FEATURES: &[&str] = &[
    "section-curves",
    "fitted-sections",
    "inset-sections",
    "sweep-spline",
    "loft-point",
    "bspline-knots",
    "held-curves",
    "loft-wall",
    "surfaces",
    "expect-range",
    "part-checks",
    "reference-bodies",
    "print-orientation",
    "part-brief",
    "printer-bed",
    "query-not",
    "request-checks",
    "motion-checks",
    "mechanism",
    "named-movements",
    "shell-corners",
    "inset-past-axis",
    "body-process",
    "bridge-holes",
    "overhang-angle",
    "accepted-supports",
    "teardrop-holes",
    "split-at",
    "chamfer-legs",
    "stated-asymmetry",
    "teardrop-holes-on",
    "bridge-holes-on",
    "anchors",
    "printed-together",
    "selector-v2",
    "face-selectors",
    "shell-open-faces",
    "frame-ref",
    "split-seam",
    "loose-pins",
    "cut-marks",
    "body-groups",
    "drop-in",
    "extrude-holes",
    "composable-groups",
    "frame-aim",
    "mate-options",
    "select-body",
    "hole-sections",
    "widest-gap",
    "outset-sections",
];

/// The version of parcad reading the graph.
pub const HOST_VERSION: &str = env!("PARCAD_VERSION");

/// For a graph known to need a newer host.
fn update_now() -> String {
    format!(
        "This host is parcad {HOST_VERSION}: update it (brew upgrade parcad, or the latest \
         release), or point the client at a newer host"
    )
}

/// For a failure a newer writer is one explanation of: an operation, a field
/// or a query key this host has never heard of. Never for a value of the
/// wrong type in a field it reads, which the bundled DSL cannot write and a
/// newer one would not either.
fn if_newer() -> String {
    format!(
        "If a newer parcad wrote the part, this host (parcad {HOST_VERSION}) is too old for \
         it: update it (brew upgrade parcad, or the latest release), or point the client at \
         a newer host"
    )
}

/// Whether a message from serde or a field's own reader describes something
/// this host does not know, as opposed to a value it knows to be wrong.
fn names_something_unknown(message: &str) -> bool {
    message.contains("unknown variant") || message.contains("has no key")
}

/// serde's `invalid type: integer \`0\`, expected struct V3` in the words a
/// caller can read: the struct name appears in no document, and the DSL
/// method that writes the field is the thing to fix.
fn in_the_callers_words(id: usize, op: &str, message: &str) -> String {
    let Some(rest) = message.strip_prefix("invalid type: ") else {
        return message.to_string();
    };
    let Some((got, expected)) = rest.split_once(", expected ") else {
        return message.to_string();
    };
    let got = match got.split_once(' ') {
        Some(("integer" | "floating point", value)) => format!("the number {}", value.trim_matches('`')),
        Some(("string", value)) => format!("the string {value}"),
        Some(("boolean", value)) => format!("the boolean {}", value.trim_matches('`')),
        Some(("null", _)) => "null".to_string(),
        Some(("sequence", _)) | Some(("a", "sequence")) => "a list".to_string(),
        Some(("map", _)) | Some(("a", "map")) => "an object".to_string(),
        _ => got.to_string(),
    };
    let expected = match expected {
        "struct V3" => "a point { x, y, z }".to_string(),
        other => other.to_string(),
    };
    let call = match op {
        "rotate" => Some(".rotate(axis, degrees)"),
        "translate" => Some(".at(x, y, z)"),
        "mirror" => Some(".mirror(axis)"),
        "scale" => Some(".scale(x, y, z)"),
        "place" => Some(".in(frame, anchor) or .mate(mine, target)"),
        "define_anchor" => Some(".anchor(name, frame)"),
        "select_body" => Some(".piece(query)"),
        "cuboid" => Some("box(x, y, z)"),
        "cylinder" => Some("cylinder(r, h)"),
        "sphere" => Some("sphere(r)"),
        "fillet" => Some(".fillet(radius, selector)"),
        "chamfer" => Some(".chamfer(distance, selector)"),
        "extrude" => Some("extrude(section, height)"),
        "revolve" => Some("revolve(section, degrees)"),
        _ => None,
    };
    match call {
        Some(call) => format!(
            "expected {expected}, got {got}. The DSL writes this field from {call}, so the call that \
             made node {id} was given the wrong argument"
        ),
        None => format!(
            "expected {expected}, got {got}. The DSL writes this field, so the call that made node \
             {id} was given the wrong argument"
        ),
    }
}

/// Refuse a graph that asks for a feature this host does not have. Lenient
/// about each entry's shape, since a newer writer owns it.
pub fn check_requires(graph: &serde_json::Value) -> Result<(), String> {
    let Some(requires) = graph.get("requires") else {
        return Ok(());
    };
    let Some(requires) = requires.as_array() else {
        return Err(format!(
            "the graph's requires is {}, where this host reads a list of {{ feature, after, \
             what }}. {}",
            kind_of(requires),
            if_newer()
        ));
    };
    let missing: Vec<String> = requires
        .iter()
        .filter_map(|entry| {
            let feature = entry.get("feature")?.as_str()?;
            if FEATURES.contains(&feature) {
                return None;
            }
            let text = |key: &str| entry.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let what = text("what").unwrap_or(feature);
            Some(match text("after") {
                Some(after) => format!("{what} (\"{feature}\"), which needs a parcad released after {after}"),
                None => format!("{what} (\"{feature}\"), which needs a newer parcad"),
            })
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!("this part uses {}. {}", missing.join(", and "), update_now()))
}

/// Refuse a check this host cannot read, naming the check, the key and the
/// key that was meant. Shape only — whether a check names bodies the part
/// has is `Doc::topo_order`'s, once the nodes have been read.
pub fn check_checks(graph: &serde_json::Value) -> Result<(), String> {
    use crate::checks::{meant, Check, KEYS};
    let Some(checks) = graph.get("checks") else {
        return Ok(());
    };
    let Some(checks) = checks.as_array() else {
        return Err(format!(
            "the graph's checks is {}, where this host reads a list of checks, e.g. [{{ clear: \
             [\"top\", \"stacks\"], atLeast: 0.2 }}]",
            kind_of(checks)
        ));
    };
    for (index, check) in checks.iter().enumerate() {
        let at = format!("check {}", index + 1);
        let Some(object) = check.as_object() else {
            return Err(format!(
                "{at} is {}, not an object such as {{ clear: [\"top\", \"stacks\"], atLeast: 0.2 }}",
                kind_of(check)
            ));
        };
        let unknown: Vec<String> = object
            .keys()
            .filter(|key| !KEYS.contains(&key.as_str()))
            .map(|key| match meant(key) {
                Some(key_meant) => format!("\"{key}\" (write {key_meant} instead)"),
                None => format!("\"{key}\""),
            })
            .collect();
        if !unknown.is_empty() {
            return Err(format!(
                "{at} has no key {}. A check's keys are {}. {}",
                unknown.join(", "),
                KEYS.join(", "),
                if_newer()
            ));
        }
        if let Some(r) = object.get("holes").and_then(|h| h.get("radius")).and_then(serde_json::Value::as_f64) {
            return Err(format!(
                "{at}: holes reads a diameter, as a request writes Ø — write diameter: {} for a radius of {r}.",
                2.0 * r
            ));
        }
        if let Err(why) = read::<Check>(check) {
            return Err(format!("{at} could not be read: {why}."));
        }
    }
    Ok(())
}

/// Refuse a mechanism this host cannot read, naming the joint and the key.
/// Shape only — whether it names bodies the part has, and whether its knots
/// span the drive, is `Doc::topo_order`'s.
pub fn check_mechanism(graph: &serde_json::Value) -> Result<(), String> {
    if let Some(mechanism) = graph.get("mechanism") {
        check_one_mechanism(mechanism, "mechanism")?;
    }
    let Some(movements) = graph.get("movements") else {
        return Ok(());
    };
    let Some(movements) = movements.as_array() else {
        return Err(format!("the graph's movements is {}, where this host reads a list of {{ name, drive, joints }}", kind_of(movements)));
    };
    for (index, movement) in movements.iter().enumerate() {
        let at = match movement.get("name").and_then(|name| name.as_str()) {
            Some(name) => format!("movement \"{name}\""),
            None => format!("movement {}", index + 1),
        };
        check_one_mechanism(movement, &at)?;
    }
    Ok(())
}

fn check_one_mechanism(mechanism: &serde_json::Value, named: &str) -> Result<(), String> {
    use crate::mechanism::Mechanism;
    let form = "{ drive: [0, 1], joints: [{ body: \"lever\", turns: { about: \"y\", at: [0, 0, 40] }, knots: [[0, 0], [1, -18]] }] }";
    let Some(object) = mechanism.as_object() else {
        return Err(format!("the graph's {named} is {}, where this host reads an object such as {form}", kind_of(mechanism)));
    };
    if let Some(joints) = object.get("joints").and_then(|j| j.as_array()) {
        for (index, joint) in joints.iter().enumerate() {
            let at = match joint.get("body").and_then(|b| b.as_str()) {
                Some(body) => format!("{named}.{body}"),
                None => format!("{named} joint {}", index + 1),
            };
            let Some(object) = joint.as_object() else {
                return Err(format!("{at} is {}, not a joint such as {{ body, turns, knots }} or {{ body, on }}", kind_of(joint)));
            };
            let unknown: Vec<String> =
                object.keys().filter(|key| !JOINT_KEYS.contains(&key.as_str())).map(|key| format!("\"{key}\"")).collect();
            if !unknown.is_empty() {
                return Err(format!("{at} has no key {}. A joint's keys are {}. {}", unknown.join(", "), JOINT_KEYS.join(", "), if_newer()));
            }
        }
    }
    if let Err(why) = read::<Mechanism>(mechanism) {
        return Err(format!("the {named} could not be read: {why}; this host reads {form}."));
    }
    Ok(())
}

/// Every key a joint of a graph's mechanism may carry.
const JOINT_KEYS: [&str; 5] = ["body", "on", "turns", "slides", "knots"];

/// Refuse a brief this host cannot read, naming the key and the key that was
/// meant. Shape only — whether its numbers are usable is `Doc::topo_order`'s.
pub fn check_brief(graph: &serde_json::Value) -> Result<(), String> {
    use crate::brief::{meant, Brief, KEYS};
    let Some(brief) = graph.get("brief") else {
        return Ok(());
    };
    let Some(object) = brief.as_object() else {
        return Err(format!(
            "the graph's brief is {}, where this host reads an object such as \
             {{ envelope: [95, 70, 16], budgetCm3: 12 }}",
            kind_of(brief)
        ));
    };
    let unknown: Vec<String> = object
        .keys()
        .filter(|key| !KEYS.contains(&key.as_str()))
        .map(|key| match meant(key) {
            Some(key_meant) => format!("\"{key}\" (write {key_meant} instead)"),
            None => format!("\"{key}\""),
        })
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "the brief has no key {}. A brief's keys are {}. {}",
            unknown.join(", "),
            KEYS.join(", "),
            if_newer()
        ));
    }
    if let Err(why) = read::<Brief>(brief) {
        return Err(format!("the brief could not be read: {why}."));
    }
    Ok(())
}

/// Read an intent graph, or say which node and field could not be read and
/// what to do about it.
pub fn parse_doc(graph: serde_json::Value) -> Result<Doc, String> {
    let Some(object) = graph.as_object() else {
        return Err(format!(
            "an intent graph is a JSON object {{ units, root, nodes }}; got {}",
            kind_of(&graph)
        ));
    };
    check_requires(&graph)?;
    check_checks(&graph)?;
    check_mechanism(&graph)?;
    check_brief(&graph)?;
    if let Some(units) = object.get("units") {
        if units.as_str() != Some("mm") {
            return Err(format!(
                "the graph is in units {units}; parcad reads millimetres only, so write every \
                 length in mm and set units to \"mm\""
            ));
        }
    }
    for key in object.keys() {
        if !["units", "root", "nodes", "requires", "checks", "mechanism", "movements", "brief", "anchors"].contains(&key.as_str()) {
            return Err(format!(
                "the graph has a top-level field \"{key}\" this host does not read, alongside \
                 units, root, nodes, requires, checks, mechanism, movements, brief and anchors. {}",
                if_newer()
            ));
        }
    }
    let Some(nodes) = object.get("nodes").and_then(|n| n.as_array()) else {
        return Err("the graph has no nodes list; it needs \"nodes\": [ ... ]".into());
    };
    if !object.get("root").is_some_and(|r| r.is_u64()) {
        return Err(format!(
            "the graph's root is {}; it is the index of the node that is the finished part, \
             e.g. \"root\": {}",
            object.get("root").map_or("missing", kind_of),
            nodes.len().saturating_sub(1)
        ));
    }
    for (id, node) in nodes.iter().enumerate() {
        check_node(id, node)?;
    }
    let doc: Doc = serde_json::from_value(graph).map_err(|e| format!("the graph is not valid: {e}. {}", if_newer()))?;
    check_anchors(&doc)?;
    Ok(doc)
}

/// Each anchor names a body the part returns, or none for a part in one
/// shape, and points somewhere: what the DSL writes, held for a graph from
/// anywhere.
fn check_anchors(doc: &Doc) -> Result<(), String> {
    let bodies: Option<Vec<&str>> = doc.bodies().map(|named| named.iter().map(|b| b.name.as_str()).collect());
    for anchor in &doc.anchors {
        let finite = [anchor.origin, anchor.z].iter().all(|v| v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
        if anchor.name.is_empty() || !finite || anchor.z.length() < 1e-9 {
            return Err(format!(
                "anchor \"{}\" needs a name, a finite origin and a z that points somewhere; got origin {:?}, z {:?}",
                anchor.name, anchor.origin, anchor.z
            ));
        }
        match (&bodies, anchor.body.as_deref()) {
            (Some(names), Some(body)) if names.contains(&body) => {}
            (Some(names), Some(body)) => {
                return Err(format!("anchor \"{}\" is on a body \"{body}\" the part does not return; its bodies are {}", anchor.name, names.join(", ")))
            }
            (Some(names), None) => {
                return Err(format!("anchor \"{}\" names no body, and this part returns several ({}): say which it is on", anchor.name, names.join(", ")))
            }
            (None, Some(body)) => {
                return Err(format!("anchor \"{}\" is on a body \"{body}\", and this part is one shape with no named bodies", anchor.name))
            }
            (None, None) => {}
        }
    }
    Ok(())
}

fn check_node(id: usize, value: &serde_json::Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Err(format!("node {id} is {}, not an object with an op", kind_of(value)));
    };
    let Some(op) = object.get("op").and_then(|o| o.as_str()) else {
        return Err(format!(
            "node {id} has no op; every node names its operation, e.g. {{ \"op\": \"cuboid\", \
             \"size\": {{ \"x\": 1, \"y\": 1, \"z\": 1 }} }}"
        ));
    };
    let parsed = match serde_json::from_value::<Node>(value.clone()) {
        Ok(node) => node,
        Err(error) => return Err(explain(id, op, object, &error.to_string())),
    };

    // serde drops a field it has no slot for, which would build the part
    // without whatever that field asked for. A field absent from the node's
    // own re-serialisation is either a default left out or unknown; only an
    // unknown one still reads when its value is replaced by nonsense.
    let written = serde_json::to_value(&parsed).unwrap_or_default();
    for key in object.keys() {
        if written.get(key).is_some() {
            continue;
        }
        let reads_with = |junk: serde_json::Value| {
            let mut probe = object.clone();
            probe.insert(key.clone(), junk);
            serde_json::from_value::<Node>(serde_json::Value::Object(probe)).is_ok()
        };
        if reads_with(serde_json::json!("\u{0}")) && reads_with(serde_json::json!([[[]]])) {
            return Err(format!(
                "node {id} ({op}) has a field \"{key}\" this host does not read, so building it \
                 would silently leave out whatever \"{key}\" asks for. If it is a typo, fix or \
                 remove it. {}",
                if_newer()
            ));
        }
    }
    Ok(())
}

fn explain(
    id: usize,
    op: &str,
    object: &serde_json::Map<String, serde_json::Value>,
    error: &str,
) -> String {
    if let Some((field, message)) = error
        .strip_prefix(LOCATED)
        .and_then(|rest| rest.split_once("\": "))
    {
        let message = message.strip_suffix('.').unwrap_or(message);
        return if names_something_unknown(message) {
            format!("node {id} ({op}), field \"{field}\": {message}. {}", if_newer())
        } else {
            format!("node {id} ({op}), field \"{field}\": {}.", in_the_callers_words(id, op, message))
        };
    }
    if error.starts_with("unknown variant") {
        return format!(
            "node {id} has op \"{op}\", which this host does not read. If it is a typo, the \
             operations are those of the DSL reference (read_docs, topic dsl). {}",
            if_newer()
        );
    }
    if let Some(field) = error
        .strip_prefix("missing field `")
        .and_then(|rest| rest.split('`').next())
    {
        return format!(
            "node {id} ({op}) has no \"{field}\", which every {op} needs. From a script, the \
             call that makes this node left an argument out or passed undefined: give it every \
             argument the DSL reference lists (read_docs, topic dsl). A graph written by hand \
             needs the field added."
        );
    }
    // The error does not say which field it was; the field whose removal
    // changes it is the one that failed.
    let culprit = object.keys().filter(|k| k.as_str() != "op").find(|key| {
        let mut without = object.clone();
        without.remove(*key);
        match serde_json::from_value::<Node>(serde_json::Value::Object(without)) {
            Ok(_) => true,
            Err(other) => other.to_string() != error,
        }
    });
    let at = match culprit {
        Some(field) => format!("node {id} ({op}), field \"{field}\""),
        None => format!("node {id} ({op})"),
    };
    let error = error.strip_suffix('.').unwrap_or(error);
    if names_something_unknown(error) {
        format!("{at}: {error}. {}", if_newer())
    } else {
        format!("{at}: {}.", in_the_callers_words(id, op, error))
    }
}

fn kind_of(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "a boolean",
        serde_json::Value::Number(_) => "a number",
        serde_json::Value::String(_) => "a string",
        serde_json::Value::Array(_) => "a list",
        serde_json::Value::Object(_) => "an object",
    }
}

/// Read `value` as a `T`, or say which field could not be read and why. A
/// null where a number goes is how a model leaves an axis open, and what a
/// script's NaN or undefined becomes, so it gets its list back with the
/// number to write marked.
fn read<T: serde::de::DeserializeOwned>(value: &serde_json::Value) -> Result<T, String> {
    use serde_json::Value::{Array, Null};
    use serde_path_to_error::Segment;
    const ARRIVES: &str = "a script's NaN or undefined arrives here as null";
    serde_path_to_error::deserialize(value.clone()).map_err(|error| {
        let segments: Vec<&Segment> = error.path().iter().collect();
        let find = |segments: &[&Segment]| {
            segments.iter().try_fold(value, |at, segment| match segment {
                Segment::Seq { index } => at.get(*index),
                Segment::Map { key } => at.get(key.as_str()),
                Segment::Enum { .. } | Segment::Unknown => None,
            })
        };
        let field = field_at(&segments);
        let around = match segments.split_last() {
            Some((Segment::Seq { .. }, outer)) => find(outer).map(|list| (list, field_at(outer))),
            _ => None,
        };
        let (items, list) = match (find(&segments), around) {
            (Some(Array(items)), _) if items.contains(&Null) => (items, field),
            (Some(Null), Some((Array(items), list))) => (items, list),
            (Some(Null), _) => return format!("{field} is null where a number goes: write the number you mean; {ARRIVES}"),
            _ if segments.is_empty() => return error.inner().to_string(),
            _ => return format!("{field}: {}", error.inner()),
        };
        let name = |index: usize| match items.len() {
            3 => ["x", "y", "z"][index].to_string(),
            _ => format!("n{}", index + 1),
        };
        let open: Vec<String> = items.iter().enumerate().filter(|(_, item)| item.is_null()).map(|(i, _)| name(i)).collect();
        let open = open.join(" and ");
        let written: Vec<String> =
            items.iter().enumerate().map(|(i, item)| if item.is_null() { name(i) } else { item.to_string() }).collect();
        format!(
            "{list} has null for {open}: write [{}] with the {open} you mean. Each number in it is held, so none can be \
             left open; {ARRIVES}",
            written.join(", ")
        )
    })
}

/// A field as a script names it: `size.is`, `holes.at[0]`.
fn field_at(segments: &[&serde_path_to_error::Segment]) -> String {
    use serde_path_to_error::Segment;
    let mut field = String::new();
    for segment in segments {
        match segment {
            Segment::Seq { index } => field.push_str(&format!("[{index}]")),
            Segment::Map { key } | Segment::Enum { variant: key } => {
                if !field.is_empty() {
                    field.push('.');
                }
                field.push_str(key);
            }
            Segment::Unknown => field.push_str(if field.is_empty() { "?" } else { ".?" }),
        }
    }
    field
}

#[cfg(test)]
#[path = "envelope_tests.rs"]
mod tests;
