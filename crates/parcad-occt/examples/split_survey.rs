//! Which bodies the print check offers to split, and what each split leaves.
//!
//!     bun tools/run.ts part.js > part.json
//!     cargo run --profile iterate -p parcad-occt --features kernel --example split_survey -- part.json...
//!
//! One JSON line per graph: for each body with anything facing down, how much
//! does, and the split the worker offers at its largest ceiling: how many
//! pieces under and over the plane, what they leave facing down, what they
//! join on and the smallest of them. `split` is null where none is offered.

use parcad_occt::backend::BuildCache;
use parcad_occt::protocol::{Request, Response};
use parcad_occt::serve;
use serde_json::json;

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("cannot read the graph");
        let Ok(doc) = serde_json::from_str::<parcad_core::graph::Doc>(&text) else {
            println!("{}", json!({ "graph": path, "ok": false, "why": "not a graph" }));
            continue;
        };
        let request: Request = serde_json::from_value(json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
        }))
        .expect("a request of a parsed document");
        let Response::Ok(success) = serve::run(request, &mut BuildCache::default()) else {
            println!("{}", json!({ "graph": path, "ok": false, "why": "did not build" }));
            continue;
        };
        let bodies: Vec<_> = success
            .overhang
            .iter()
            .filter(|o| o.unsupported_mm2 > 0.0)
            .map(|o| json!({ "body": o.body, "facing_down_mm2": o.unsupported_mm2, "split": o.split }))
            .collect();
        println!("{}", json!({ "graph": path, "ok": true, "bodies": bodies }));
    }
}
