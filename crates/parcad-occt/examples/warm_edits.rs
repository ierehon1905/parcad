//! Whether a worker that has built a part before refuses an edit of it that a fresh one builds.
//!
//!     bun tools/run.ts part.js > part.json
//!     cargo run --profile iterate -p parcad-occt --features kernel --example warm_edits -- [--edits N] [--seed N] part.json...
//!
//! Each graph is edited one number at a time and built on one warm cache, in the mix of requests a hosted worker gets:
//! an agent's overview, a window's drawing and its finish, an export. A build refused while meshing is built again on
//! a fresh cache, and both answers are printed as a JSON line; `warm_only` is the defect
//! docs/DEV_GOTCHAS.md, "A kept face met a neighbour meshed finer", is about.

use parcad_occt::backend::BuildCache;
use parcad_occt::protocol::{Request, Response};
use parcad_occt::serve;
use serde_json::{json, Value};
use std::time::Instant;

/// Keys whose numbers are node ids or counts of nodes, never a size.
const WIRING: [&str; 8] = ["child", "children", "base", "tools", "root", "op", "tag", "node"];

/// A xorshift step: the same seed edits the same numbers on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides.max(1) as u64) as usize
    }
}

fn numbers(value: &Value, at: String, found: &mut Vec<String>) {
    match value {
        Value::Number(_) => found.push(at),
        Value::Array(items) => items.iter().enumerate().for_each(|(i, item)| numbers(item, format!("{at}/{i}"), found)),
        Value::Object(fields) => fields
            .iter()
            .filter(|(key, _)| !WIRING.contains(&key.as_str()))
            .for_each(|(key, item)| numbers(item, format!("{at}/{key}"), found)),
        _ => {}
    }
}

/// The graph with the number at `at` moved the way an author moves one.
fn edited(graph: &Value, at: &str, dice: &mut Dice) -> Value {
    let mut graph = graph.clone();
    let number = graph.pointer_mut(at).expect("a path read off this graph");
    let was = number.as_f64().unwrap_or_default();
    let to = match dice.roll(6) {
        0 => was + 0.5,
        1 => was - 0.5,
        2 => was + 1.0,
        3 => was * 1.1,
        4 => was * 0.9,
        _ => was + 0.2,
    };
    *number = if number.is_u64() || number.is_i64() { json!(to.round() as i64) } else { json!(to) };
    graph
}

fn asked(doc: &Value, kind: usize) -> Option<Request> {
    let mut request = json!({ "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null });
    match kind {
        0..=5 => request["mesh_for"] = json!("overview"),
        6 => request["drawing"] = json!(true),
        7 => request["pairs"] = json!("held"),
        _ => request["stl_path"] = json!(std::env::temp_dir().join(format!("warm-edits-{}.stl", std::process::id()))),
    }
    serde_json::from_value(request).ok()
}

/// What a reply is told apart by: refused at which stage and in what words, or built.
fn answer(response: &Response) -> Result<Value, (String, String)> {
    match response {
        Response::Ok(built) => Ok(json!({ "topology": built.topology, "mass": built.mass, "triangles": built.indices.len() / 3 })),
        Response::Error { stage, message } => Err((stage.clone(), message.clone())),
        other => Err(("other".into(), format!("{other:?}").chars().take(200).collect())),
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1).peekable();
    let (mut edits, mut seed) = (30, 1);
    while let Some(flag) = arguments.next_if(|argument| argument.starts_with("--")) {
        let value = arguments.next().and_then(|value| value.parse().ok()).expect("a whole number after the flag");
        match flag.as_str() {
            "--edits" => edits = value,
            "--seed" => seed = value,
            _ => panic!("unknown flag {flag}: --edits and --seed are the two"),
        }
    }
    for path in arguments {
        let text = std::fs::read_to_string(&path).expect("cannot read the graph");
        let drawn: Value = serde_json::from_str(&text).expect("the graph is not JSON");
        let mut places = Vec::new();
        numbers(&drawn["nodes"], "/nodes".into(), &mut places);
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ (seed as u64 + 1));
        let mut warm = BuildCache::default();
        let started = Instant::now();
        let (mut built, mut refused_meshing, mut warm_only, mut differs) = (0, 0, 0, 0);
        let mut trail: Vec<String> = Vec::new();
        for turn in 0..edits {
            // Back to the part as drawn every third turn: an author tries a value and undoes it.
            let (what, doc) = if turn % 3 == 0 || places.is_empty() {
                ("as drawn".to_string(), drawn.clone())
            } else {
                let at = places[dice.roll(places.len())].clone();
                let doc = edited(&drawn, &at, &mut dice);
                (format!("{at} = {}", doc.pointer(&at).expect("the number just written")), doc)
            };
            let kind = dice.roll(9);
            let Some(request) = asked(&doc, kind) else { continue };
            trail.push(format!("{kind}: {what}"));
            let reply = answer(&serve::run(request, &mut warm));
            let fresh = || answer(&serve::run(asked(&doc, kind).expect("asked once already"), &mut BuildCache::default()));
            match &reply {
                Ok(reply) => {
                    built += 1;
                    if std::env::var_os("WARM_EDITS_COMPARE").is_some() {
                        let cold = fresh();
                        if cold.as_ref().map(|cold| (&cold["topology"], &cold["triangles"])).ok() != Some((&reply["topology"], &reply["triangles"])) {
                            differs += 1;
                            println!("{}", json!({ "graph": path, "differs": what, "asked": kind, "warm": reply, "cold": format!("{cold:?}").chars().take(300).collect::<String>() }));
                        }
                    }
                }
                Err((stage, message)) if stage == "tessellating" => {
                    refused_meshing += 1;
                    let cold = fresh();
                    let only = cold.is_ok();
                    warm_only += usize::from(only);
                    println!("{}", json!({
                        "graph": path, "warm_only": only, "edit": what, "asked": kind,
                        "message": message.chars().take(260).collect::<String>(),
                        "cold": cold.err().map(|(stage, message)| format!("{stage}: {}", message.chars().take(160).collect::<String>())),
                        "after": trail.iter().rev().skip(1).take(8).collect::<Vec<_>>(),
                    }));
                }
                Err(_) => {}
            }
        }
        println!("{}", json!({
            "graph": path, "edits": edits, "built": built, "refused_meshing": refused_meshing, "warm_only_total": warm_only,
            "differs_total": differs, "ms": started.elapsed().as_millis(),
        }));
    }
}
