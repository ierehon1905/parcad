//! Which body pairs of a part interfere, which of those are a press fit, and what reading it cost.
//!
//!     bun tools/run.ts part.js > part.json
//!     cargo run --profile iterate -p parcad-occt --features kernel --example press_fits -- part.json...
//!
//! One JSON line per graph: every pair of bodies that interfere, how deep,
//! the press fit read off the overlap or null, and the median of nine runs
//! of the fit without that reading and with it, ms. `pairs_ms` is the same
//! two medians over every pair of the part, interfering or not.

use parcad_occt::backend::{build_part, fit_between, fit_seated};
use serde_json::json;
use std::time::Instant;

const RUNS: usize = 9;

fn median_ms(mut run: impl FnMut()) -> f64 {
    let mut took: Vec<f64> = (0..RUNS)
        .map(|_| {
            let started = Instant::now();
            run();
            started.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    took.sort_by(f64::total_cmp);
    took[RUNS / 2]
}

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
        let mut interfering = Vec::new();
        let mut pairs_ms = [0.0, 0.0];
        for (i, a) in part.bodies.iter().enumerate() {
            for b in &part.bodies[i + 1..] {
                let plain_ms = median_ms(|| drop(fit_between(&a.shape, &b.shape)));
                let seated_ms = median_ms(|| drop(fit_seated(&a.shape, &b.shape)));
                pairs_ms[0] += plain_ms;
                pairs_ms[1] += seated_ms;
                let Ok((fit, seat)) = fit_seated(&a.shape, &b.shape) else { continue };
                if fit.verdict != "interfering" {
                    continue;
                }
                interfering.push(json!({
                    "a": a.name, "b": b.name, "depth_mm": fit.depth_mm,
                    "press_fit": seat.map(|seat| seat.named(&a.name, &b.name)),
                    "faces": [a.shape.faces().count(), b.shape.faces().count()],
                    "fit_ms": plain_ms, "with_press_fit_ms": seated_ms,
                }));
            }
        }
        println!("{}", json!({ "graph": path, "ok": true, "bodies": part.bodies.len(), "pairs_ms": pairs_ms, "interfering": interfering }));
    }
}
