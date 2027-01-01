//! Build many graphs at once in one process and compare each reply with the
//! one the graph gives alone: whether the kernel answers a body the same with
//! other bodies being built beside it.
//!
//!     cargo run -p parcad-occt --features kernel --profile iterate --example side_by_side -- \
//!         DIR [--rounds N] [--threads N] [--part K/N] [--only TEXT]
//!
//! Each round also builds every graph with its own bodies side by side, as the
//! worker does, and compares that with the same graph built one body at a time.
//!
//! Each graph is built alone twice first: one whose two replies differ says
//! nothing about its neighbours, and is counted apart. `--part 0/4` takes
//! every fourth graph, to run four of these at once. `--compare no` only
//! builds each graph once, its bodies side by side beside other graphs: for a
//! build of this with a race detector, which does the comparing.

use parcad_core::graph::Doc;
use parcad_occt::backend::BuildCache;
use parcad_occt::protocol::{MeshFor, Pairs, Request, Response, SHOWN_DEFLECTION_MM};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

type Said = (String, u64, usize);

fn digest(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

fn reply_to(name: &str, doc: &Doc, one_at_a_time: bool) -> Said {
    let request = Request {
        doc: Some(doc.clone()),
        probe_step: None,
        fit_against: None,
        inspect_target: None,
        perceive: None,
        deflection: SHOWN_DEFLECTION_MM,
        mesh_for: MeshFor::Showing,
        step_path: None,
        step_title: Default::default(),
        stl_path: None,
        uncached: false,
        pairs: Pairs::Every,
        drawing: true,
        omit_mesh: false,
        exactly: None,
        fit_pairs: None,
        one_at_a_time,
        within_ms: None,
        drawn_to: None,
    };
    let mut response = parcad_occt::serve::run(request, &mut BuildCache::default());
    if let Response::Ok(success) = &mut response {
        success.timings = Default::default();
    }
    let said = serde_json::to_vec(&response).expect("a reply is JSON");
    (name.to_owned(), digest(&said), said.len())
}

/// Each of `docs`, taken in the order given by `threads` threads; replies by name.
fn all(docs: &[&(String, Doc)], threads: usize, one_at_a_time: bool) -> Vec<Said> {
    let next = AtomicUsize::new(0);
    let said = Mutex::new(Vec::new());
    let run = || {
        while let Some((name, doc)) = docs.get(next.fetch_add(1, Ordering::Relaxed)) {
            let reply = reply_to(name, doc, one_at_a_time);
            said.lock().unwrap().push(reply);
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..threads {
            std::thread::Builder::new().stack_size(32 << 20).spawn_scoped(scope, run).expect("a thread starts");
        }
    });
    let mut said = said.into_inner().unwrap();
    said.sort();
    said
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("usage: side_by_side DIR [--rounds N] [--threads N] [--part K/N] [--only TEXT]");
    let mut rounds = 3;
    let mut threads = 14;
    let mut only = String::new();
    let mut part = (0, 1);
    let mut compare = true;
    while let Some(arg) = args.next() {
        let value = args.next().expect("every flag takes a value");
        match arg.as_str() {
            "--rounds" => rounds = value.parse().expect("--rounds takes a number"),
            "--threads" => threads = value.parse().expect("--threads takes a number"),
            "--only" => only = value,
            "--compare" => compare = value != "no",
            "--part" => {
                let (at, of) = value.split_once('/').expect("--part takes K/N");
                part = (at.parse().expect("K is a number"), of.parse().expect("N is a number"));
            }
            other => panic!("unknown flag {other}"),
        }
    }
    let mut paths: Vec<_> = std::fs::read_dir(&dir).expect("cannot read the folder of graphs").filter_map(|entry| Some(entry.ok()?.path())).collect();
    paths.sort();
    let docs: Vec<(String, Doc)> = paths
        .iter()
        .enumerate()
        .filter(|(at, _)| at % part.1 == part.0)
        .filter_map(|(_, path)| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let text = std::fs::read_to_string(path).ok().filter(|_| name.contains(&only))?;
            Some((name, serde_json::from_str(&text).ok()?))
        })
        .collect();
    let in_order: Vec<_> = docs.iter().collect();
    if !compare {
        println!("{} graphs built", all(&in_order, threads, false).len());
        return;
    }
    let alone = all(&in_order, 1, true);
    let again = all(&in_order, 1, true);
    let steady: Vec<bool> = alone.iter().zip(&again).map(|(a, b)| a == b).collect();
    println!("{} graphs, {} give another reply when built alone twice", docs.len(), steady.iter().filter(|s| !**s).count());
    let mut differ = std::collections::BTreeMap::new();
    for round in 0..rounds {
        // Another order each round, so each graph meets other neighbours.
        let mut order = in_order.clone();
        order.sort_by_key(|(name, _)| digest((round, name)));
        for one_at_a_time in [true, false] {
            for ((said, alone), steady) in all(&order, threads, one_at_a_time).iter().zip(&alone).zip(&steady) {
                if *steady && said != alone {
                    *differ.entry((said.0.clone(), one_at_a_time)).or_insert(0) += 1;
                }
            }
        }
    }
    // Two alike replies can be luck: one that differed is built alone again, until it differs there too or keeps not to.
    differ.retain(|(name, _), _| {
        let doc = &docs.iter().find(|(of, _)| of == name).expect("a graph that was built").1;
        let first = reply_to(name, doc, true);
        (0..8).all(|_| reply_to(name, doc, true) == first)
    });
    println!("{rounds} rounds on {threads} threads: {} graphs gave another reply beside others and never alone", differ.len());
    for ((name, one_at_a_time), times) in &differ {
        let how = if *one_at_a_time { "one body at a time" } else { "its bodies side by side" };
        println!("  {name}, {how}: {times} of {rounds}");
    }
    std::process::exit(i32::from(!differ.is_empty()));
}
