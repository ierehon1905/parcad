//! What the finish census says about a built part: docs/PERCEPTION.md §28.
//!
//!     bun tools/run.ts part.js > part.json
//!     cargo run --profile iterate -p parcad-occt --features kernel --example finish_audit -- part.json...
//!
//! One JSON line per graph: every `uneven_finish` entry the worker would
//! send, and how long the whole request took. It is how the two rules were
//! measured over `examples/`; a line there is either an accent its author
//! meant or a false alarm, and reading each is the measurement.

use parcad_occt::backend::BuildCache;
use parcad_occt::protocol::{Request, Response};
use parcad_occt::serve;
use serde_json::json;
use std::time::Instant;

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("cannot read the graph");
        let doc: parcad_core::graph::Doc = serde_json::from_str(&text).expect("the graph is not valid");
        let request: Request = serde_json::from_value(json!({
            "doc": doc, "deflection": 0.01, "step_path": null, "stl_path": null,
        }))
        .expect("a request of a parsed document");
        let started = Instant::now();
        match serve::run(request, &mut BuildCache::default()) {
            Response::Ok(success) => println!(
                "{}",
                json!({ "graph": path, "ms": started.elapsed().as_millis(), "uneven_finish": success.uneven_finish })
            ),
            Response::Error { stage, message } => {
                println!("{}", json!({ "graph": path, "built": false, "stage": stage, "message": message }))
            }
            other => println!(
                "{}",
                json!({ "graph": path, "built": false, "unexpected": format!("{other:?}").chars().take(200).collect::<String>() })
            ),
        }
    }
}
