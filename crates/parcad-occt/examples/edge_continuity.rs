//! How smoothly the two faces of every edge meet, over built parts: the turn
//! between their normals and the step in mean curvature, at the three points
//! the split rule samples, against what `Shape::logical_edges` then decides.
//!
//!     bun tools/run.ts part.js > part.json
//!     cargo run --profile iterate -p parcad-occt --features kernel --example edge_continuity -- part.json...
//!
//! Per graph: creases, tangent edges and the edges left out as splits of one
//! surface. At the end, every edge under a degree of turn tallied by decade
//! of turn and of curvature step relative to the faces' own curvature, which
//! is where the split rule's tolerances were read from: a blend builder's
//! noise and a fillet's real step have to fall in different cells
//! (docs/DEV_GOTCHAS.md, "A smooth blend drew half of its boundaries").

use opencascade::primitives::{Edge, Face};
use parcad_occt::backend;
use std::collections::{BTreeMap, HashMap, HashSet};

type Key = Vec<[i64; 3]>;

fn key(edge: &Edge) -> Key {
    let forward: Key = edge
        .approximation_segments()
        .map(|p| [(p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64, (p.z * 1000.0).round() as i64])
        .collect();
    let backward: Key = forward.iter().rev().copied().collect();
    forward.min(backward)
}

/// The widest turn between the faces' normals, in radians, and the largest
/// step in mean curvature with the larger of the two curvatures there.
fn join(sides: &[(Face, Edge)]) -> Option<(f64, f64, f64)> {
    let [(first, on_first), (second, on_second)] = sides else { return None };
    let mut turn = 0.0_f64;
    let mut step = (0.0_f64, 0.0_f64);
    for t in [0.2, 0.5, 0.8] {
        let a = on_first.bend_on(first, t).ok()??;
        let b = on_second.bend_on(second, t).ok()??;
        turn = turn.max(a.normal.dot(b.normal).clamp(-1.0, 1.0).acos());
        let here = (a.mean - b.mean).abs();
        if here >= step.0 {
            step = (here, a.mean.abs().max(b.mean.abs()));
        }
    }
    Some((turn, step.0, step.1))
}

fn decade(value: f64, floor: i32) -> i32 {
    if value <= 0.0 {
        return floor;
    }
    (value.log10().floor() as i32).max(floor)
}

fn main() {
    // (decade of turn in radians, decade of relative curvature step) -> (edges, of them left out as splits)
    let mut cells: BTreeMap<(i32, i32), (usize, usize)> = BTreeMap::new();
    let mut totals = [0usize; 4];
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("cannot read the graph");
        let doc: parcad_core::graph::Doc = serde_json::from_str(&text).expect("the graph is not valid");
        let shape = match backend::build(&doc) {
            Ok(shape) => shape,
            Err(e) => {
                println!("{path}: refused: {}", format!("{e:#}").chars().take(100).collect::<String>());
                continue;
            }
        };
        let mut sides: HashMap<Key, Vec<(Face, Edge)>> = HashMap::new();
        for face in shape.faces() {
            let mut seen = HashSet::new();
            for edge in face.edges() {
                let key = key(&edge);
                if seen.insert(key.clone()) {
                    sides.entry(key).or_default().push((face.clone(), edge));
                }
            }
        }
        let drawn: HashSet<Key> = match backend::logical_edges(&shape) {
            Ok(edges) => edges.iter().flat_map(|edge| &edge.pieces).map(key).collect(),
            Err(e) => {
                println!("{path}: edges not grouped: {e:#}");
                continue;
            }
        };
        let mut counts = [0usize; 4]; // creases, tangent, splits, unmeasured
        for (key, sides) in &sides {
            let Some((turn, step, bend)) = join(sides) else {
                counts[3] += usize::from(sides.len() == 2);
                continue;
            };
            let split = !drawn.contains(key);
            if turn.to_degrees() > 1.0 {
                counts[0] += 1;
                continue;
            }
            counts[if split { 2 } else { 1 }] += 1;
            let relative = if bend > 0.0 { step / bend } else { 0.0 };
            let cell = cells.entry((decade(turn, -9), decade(relative, -9))).or_default();
            cell.0 += 1;
            cell.1 += usize::from(split);
        }
        println!("{path}: {} creases, {} tangent, {} splits, {} unmeasured", counts[0], counts[1], counts[2], counts[3]);
        for (total, count) in totals.iter_mut().zip(counts) {
            *total += count;
        }
    }
    println!("total: {} creases, {} tangent, {} splits, {} unmeasured", totals[0], totals[1], totals[2], totals[3]);
    println!("edges under 1 degree of turn, as edges (of them splits), by decade:");
    let steps: Vec<i32> = (-9..=0).collect();
    println!("  turn, rad \\ step/bend {}", steps.iter().map(|s| format!("{:>11}", format!("1e{s}"))).collect::<String>());
    for turn in -9..=-1 {
        let row: String = steps
            .iter()
            .map(|step| match cells.get(&(turn, *step)) {
                Some((edges, splits)) => format!("{:>11}", format!("{edges} ({splits})")),
                None => format!("{:>11}", "."),
            })
            .collect();
        println!("  {:>20} {row}", format!("1e{turn}"));
    }
}
