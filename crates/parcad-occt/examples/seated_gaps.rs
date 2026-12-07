//! Which body pairs of a part touch, and how far apart each is beside the contact.
//!
//!     bun tools/run.ts part.js > part.json
//!     cargo run --profile iterate -p parcad-occt --features kernel --example seated_gaps -- part.json...
//!
//! One JSON line per graph: every pair of bodies that touch, the surface they
//! share, the gap beside it and where, how many faces each body has, how long
//! the gap took to measure and how long the whole fit did, the gap included. `gap_mm` is null where no two faces look at
//! each other across open space.

use parcad_occt::backend::{build_part, fit_between};
use parcad_occt::perceive::gap_beside_contact;
use serde_json::json;
use std::time::Instant;

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("cannot read the graph");
        let Ok(doc) = serde_json::from_str::<parcad_core::graph::Doc>(&text) else {
            println!("{}", json!({ "graph": path, "ok": false, "why": "not a graph" }));
            continue;
        };
        let Ok(part) = build_part(&doc) else {
            println!("{}", json!({ "graph": path, "ok": false, "why": "did not build" }));
            continue;
        };
        let mut touching = Vec::new();
        for (i, a) in part.bodies.iter().enumerate() {
            for b in &part.bodies[i + 1..] {
                let fitting = Instant::now();
                let Ok(fit) = fit_between(&a.shape, &b.shape) else { continue };
                let fit_ms = fitting.elapsed().as_secs_f64() * 1e3;
                if fit.verdict != "touching" {
                    continue;
                }
                let started = Instant::now();
                let gap = gap_beside_contact(&a.shape, &b.shape);
                touching.push(json!({
                    "a": a.name, "b": b.name, "contact_mm2": fit.contact_mm2,
                    "gap_mm": gap.map(|(mm, _, _)| mm), "at": gap.map(|(_, on_a, on_b)| [on_a.to_array(), on_b.to_array()]),
                    "faces": [a.shape.faces().count(), b.shape.faces().count()],
                    "ms": started.elapsed().as_secs_f64() * 1e3,
                    "fit_ms": fit_ms,
                }));
            }
        }
        println!("{}", json!({ "graph": path, "ok": true, "bodies": part.bodies.len(), "touching": touching }));
    }
}
