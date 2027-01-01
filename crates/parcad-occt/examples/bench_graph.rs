//! Build and measure a graph in this process, several times, and print each
//! run's build, mesh and whole time: a worker that lives long enough to be
//! sampled (`sample bench_graph 5`), and timings without a process per run.
//!
//!     cargo run -p parcad-occt --features kernel --profile iterate --example bench_graph -- \
//!         graph.json [--runs N] [--warm] [--edit before.json] [--drawing] [--overview] [--reply out.json] [--one-at-a-time] [--nearest N]
//!
//! Each run builds from an empty cache unless `--warm`, which keeps one cache
//! across runs, as a worker serving the same part again does. `--edit` builds
//! `before.json` into the run's cache first, untimed, so the run times the
//! graph as an edit of it. `--reply` writes the last run's reply with its
//! timings zeroed, to compare two builds of the worker reply for reply.
//! `--nearest` measures that many of the nearest body pairs exactly, as an
//! evaluate from the app does with 17; without it every pair is measured,
//! which takes minutes on a part of a hundred bodies.

use parcad_occt::backend::BuildCache;
use parcad_occt::protocol::{Exactly, MeshFor, Pairs, Request, Response, SHOWN_DEFLECTION_MM};
use std::time::Instant;

fn main() {
    parcad_occt::resident::share_pools();
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: bench_graph <graph.json> [--runs N] [--warm] [--edit before.json] [--drawing] [--overview] [--reply out.json] [--one-at-a-time] [--nearest N]");
        std::process::exit(2);
    };
    let mut runs = 5;
    let mut warm = false;
    let mut drawing = false;
    let mut one_at_a_time = false;
    let mut nearest: Option<usize> = None;
    let mut mesh_for = MeshFor::Showing;
    let mut before: Option<parcad_core::graph::Doc> = None;
    let mut reply: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--nearest" => nearest = args.next().and_then(|n| n.parse().ok()),
            "--runs" => runs = args.next().and_then(|n| n.parse().ok()).expect("--runs takes a number"),
            "--warm" => warm = true,
            "--drawing" => drawing = true,
            "--one-at-a-time" => one_at_a_time = true,
            "--overview" => mesh_for = MeshFor::Overview,
            "--reply" => reply = Some(args.next().expect("--reply takes a path")),
            "--edit" => {
                let path = args.next().expect("--edit takes a graph");
                before = Some(serde_json::from_str(&std::fs::read_to_string(path).expect("cannot read the graph to edit")).expect("the graph to edit is not valid"));
            }
            other => panic!("unknown flag {other}"),
        }
    }
    let text = std::fs::read_to_string(&path).expect("cannot read the graph");
    let doc: parcad_core::graph::Doc = serde_json::from_str(&text).expect("the graph is not valid");
    let request = |doc: &parcad_core::graph::Doc| Request {
        doc: Some(doc.clone()),
        probe_step: None,
        fit_against: None,
        inspect_target: None,
        perceive: None,
        deflection: SHOWN_DEFLECTION_MM,
        mesh_for,
        step_path: None,
        step_title: Default::default(),
        stl_path: None,
        uncached: false,
        pairs: Pairs::Every,
        drawing,
        omit_mesh: false,
        exactly: nearest.map(|nearest| Exactly { nearest, ..Exactly::default() }),
        fit_pairs: None,
        one_at_a_time,
        within_ms: None,
        drawn_to: None,
    };
    let mut cache = BuildCache::default();
    for run in 0..runs {
        if !warm {
            cache = BuildCache::default();
        }
        if let Some(before) = &before {
            parcad_occt::serve::run(request(before), &mut cache);
        }
        let started = Instant::now();
        let mut response = parcad_occt::serve::run(request(&doc), &mut cache);
        let elapsed = started.elapsed();
        if let (Some(path), true) = (&reply, run + 1 == runs) {
            let timings = match &mut response {
                Response::Ok(s) => Some(std::mem::take(&mut s.timings)),
                _ => None,
            };
            std::fs::write(path, serde_json::to_string(&response).unwrap()).expect("cannot write the reply");
            if let (Response::Ok(s), Some(timings)) = (&mut response, timings) {
                s.timings = timings;
            }
        }
        match response {
            Response::Ok(s) => println!(
                "run {run}: build {} ms, mesh {} ms, whole {} ms, {} faces",
                s.timings.build_ms,
                s.timings.mesh_ms,
                elapsed.as_millis(),
                s.topology.faces
            ),
            Response::Error { stage, message } => println!("run {run}: refused at {stage}: {message}"),
            _ => println!("run {run}: another kind of reply"),
        }
    }
}
