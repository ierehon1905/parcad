//! Every opening the worker finds on a built part: docs/PERCEPTION.md §49.
//!
//!     bun tools/run.ts part.js > part.json
//!     cargo run --profile iterate -p parcad-occt --features kernel --example openings -- part.json...
//!
//! One JSON line per graph: the openings, how many round holes `perceive`
//! finds by their rims that no opening here is, and how loosely a body its
//! checks name stands in one.

use parcad_occt::backend::BuildCache;
use parcad_occt::protocol::{Perceive, Request, Response};
use parcad_occt::serve;
use serde_json::json;

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("cannot read the graph");
        let doc: parcad_core::graph::Doc = serde_json::from_str(&text).expect("the graph is not valid");
        let request = |perceive: Option<Perceive>| -> Request {
            serde_json::from_value(json!({
                "doc": doc, "deflection": 0.05, "step_path": null, "stl_path": null, "perceive": perceive,
            }))
            .expect("a request of a parsed document")
        };
        let mut cache = BuildCache::default();
        let Response::Ok(built) = serve::run(request(None), &mut cache) else {
            println!("{}", json!({ "graph": path, "built": false }));
            continue;
        };
        let rims = match serve::run(request(Some(Perceive { holes: true, ..Perceive::default() })), &mut cache) {
            Response::Perceived(answer) => answer.holes,
            _ => Vec::new(),
        };
        let missed: Vec<_> = rims
            .iter()
            .filter(|hole| {
                !built.openings.iter().any(|o| {
                    let between = glam::DVec3::from(o.center) - glam::DVec3::from(hole.center);
                    let axis = glam::DVec3::from(hole.axis);
                    (between - axis * between.dot(axis)).length() < 0.01 && (o.across_mm[1] - hole.diameter_mm).abs() < 0.01
                })
            })
            .collect();
        println!("{}", json!({ "graph": path, "faces": built.faces.len(), "openings": built.openings, "loosest": built.loosest, "rims": rims.len(), "missed": missed }));
    }
}
