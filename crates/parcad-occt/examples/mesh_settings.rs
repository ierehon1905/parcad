//! What each mesher setting costs and gives on a part: wall time of
//! `BRepMesh` alone, triangles, how far the mesh strays from the exact
//! surface (sampled as `mesh_deviation` samples, on at most `SAMPLED`
//! triangles spread evenly through the mesh, so the worst is a lower bound
//! on a large mesh), whether it closes, and how far its enclosed volume is
//! from the solid's. The part is built once; each setting starts from a
//! shape with no triangulation.
//!
//!     bun tools/run.ts examples/bracket.js > /tmp/bracket.json
//!     cargo run -p parcad-occt --release --features kernel --example mesh_settings -- /tmp/bracket.json
//!
//! `SETTINGS=base,d0.05` picks settings by name; `RUNS=3` takes the median time of three.

use opencascade::mesh::{Mesh, MeshSettings};
use parcad_occt::backend;
use std::time::Instant;

const SAMPLED: usize = 40_000;

fn settings() -> Vec<(&'static str, MeshSettings)> {
    let base = MeshSettings::default();
    let d = |deflection: f64| MeshSettings { deflection, ..base };
    vec![
        ("base", base),
        ("d0.02", d(0.02)),
        ("d0.05", d(0.05)),
        ("d0.1", d(0.1)),
        ("d0.2", d(0.2)),
        ("no-surface-check", MeshSettings { control_surface_deflection: false, ..base }),
        ("interior0.05", MeshSettings { deflection_interior: 0.05, ..base }),
        ("angle-int0.5", MeshSettings { angle_interior: 0.5, ..base }),
        ("angle-int2", MeshSettings { angle_interior: 2.0, ..base }),
        ("min0.05", MeshSettings { min_size: 0.05, ..base }),
        ("adjust-min", MeshSettings { adjust_min_size: true, ..base }),
        ("delabella", MeshSettings { delabella: true, ..base }),
        ("d0.05-a0.3", MeshSettings { deflection: 0.05, angle: 0.3, ..base }),
        ("serial", MeshSettings { in_parallel: false, ..base }),
    ]
}

/// The rule under test for a mesh nothing draws, on a body with a free-form
/// face: a five-thousandth of the diagonal, to the micron below, between
/// 0.01 and 0.05 mm. An analytic body keeps 0.01.
fn measuring_deflection(diagonal: f64) -> f64 {
    ((diagonal / 5.0).floor() / 1000.0).clamp(0.01, 0.05)
}

struct Read {
    tris: usize,
    worst: f64,
    over: usize,
    samples: usize,
    unprojected: usize,
    watertight: bool,
    open_edges: usize,
    volume: f64,
    faces_meshed: usize,
}

fn read(shape: &opencascade::primitives::Shape, mesh: &Mesh, deflection: f64) -> Read {
    let tris = mesh.indices.len() / 3;
    let stride = tris.div_ceil(SAMPLED).max(1);
    let mut nearest = shape.nearest_boundary();
    let (mut worst, mut over, mut samples, mut unprojected) = (0.0_f64, 0, 0, 0);
    for run in &mesh.faces {
        let mut t = run.start + (run.start % stride);
        while t < run.start + run.count {
            let p = [mesh.vertices[mesh.indices[3 * t]], mesh.vertices[mesh.indices[3 * t + 1]], mesh.vertices[mesh.indices[3 * t + 2]]];
            for i in 0..=4 {
                for j in 0..=(4 - i) {
                    let k = 4 - i - j;
                    let q = p[0] * (i as f64 / 4.0) + p[1] * (j as f64 / 4.0) + p[2] * (k as f64 / 4.0);
                    samples += 1;
                    match nearest.project(run.face, q) {
                        Some((at, _)) => {
                            let dist = (at - q).length();
                            over += usize::from(dist > deflection * 1.0001);
                            worst = worst.max(dist);
                        }
                        None => unprojected += 1,
                    }
                }
            }
            t += stride;
        }
    }
    let welded = parcad_core::mesh::Tessellation {
        vertices: mesh.vertices.iter().map(|v| [v.x as f32, v.y as f32, v.z as f32]).collect(),
        triangles: mesh.indices.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        resolution_mm: deflection,
    }
    .weld(1e-3);
    let stats = welded.stats();
    let mut volume = 0.0;
    for t in mesh.indices.chunks_exact(3) {
        let (a, b, c) = (mesh.vertices[t[0]], mesh.vertices[t[1]], mesh.vertices[t[2]]);
        volume += a.dot(b.cross(c)) / 6.0;
    }
    Read {
        tris,
        worst,
        over,
        samples,
        unprojected,
        watertight: stats.watertight,
        open_edges: stats.non_manifold_edges,
        volume,
        faces_meshed: mesh.faces.len(),
    }
}

fn main() {
    let runs: usize = std::env::var("RUNS").ok().and_then(|r| r.parse().ok()).unwrap_or(1);
    let only: Option<Vec<String>> = std::env::var("SETTINGS").ok().map(|s| s.split(',').map(str::to_owned).collect());
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("cannot read the graph");
        let doc: parcad_core::graph::Doc = serde_json::from_str(&text).expect("the graph is not valid");
        let shape = match backend::build(&doc) {
            Ok(s) => s,
            Err(e) => {
                println!("{path}: refused: {e:#}");
                continue;
            }
        };
        let faces = shape.faces().count();
        let (solid_volume, _) = shape.volume_properties();
        let t = Instant::now();
        let exact = shape.bounds_optimal().expect("the shape has an extent");
        let exact_ms = t.elapsed().as_secs_f64() * 1e3;
        let exact_size = exact.1 - exact.0;
        println!(
            "{path}: {faces} faces{}, solid {solid_volume:.3} mm³, exact size {:.4} x {:.4} x {:.4} in {exact_ms:.0} ms",
            if shape.is_analytic() { ", analytic" } else { "" },
            exact_size.x, exact_size.y, exact_size.z
        );
        println!(
            "{:<18} {:>9} {:>9} {:>10} {:>9} {:>8} {:>7} {:>11} {:>9}",
            "setting", "mesh_ms", "read_ms", "tris", "worst_mm", "over%", "closed", "vol_err%", "faces"
        );
        println!("{:>110}", "size_short_mm (exact minus mesh vertices, worst axis)");
        let diagonal = shape.bounds_enclosing().map_or(exact_size.length(), |(lo, hi)| (hi - lo).length());
        let measuring = MeshSettings {
            deflection: if shape.is_analytic() { 0.01 } else { measuring_deflection(diagonal) },
            ..MeshSettings::default()
        };
        for (name, settings) in settings().into_iter().chain([("measuring", measuring)]) {
            if only.as_ref().is_some_and(|only| !only.iter().any(|o| o == name)) {
                continue;
            }
            let mut times = Vec::new();
            let mut mesh = None;
            for _ in 0..runs {
                shape.clear_mesh();
                let t0 = Instant::now();
                if let Err(e) = shape.mesh_with(&settings).map(|m| mesh = Some(m)) {
                    println!("{name:<18} failed: {e}");
                }
                times.push(t0.elapsed().as_secs_f64() * 1e3);
            }
            times.sort_by(f64::total_cmp);
            let Some(_) = mesh else { continue };
            // The time to read it back alone, the triangulation now in place.
            let t1 = Instant::now();
            let mesh = Mesh::read(&shape);
            let read_ms = t1.elapsed().as_secs_f64() * 1e3;
            let r = read(&shape, &mesh, settings.deflection);
            let (lo, hi) = mesh.vertices.iter().fold((glam::DVec3::splat(f64::INFINITY), glam::DVec3::splat(f64::NEG_INFINITY)), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            let short = (exact_size - (hi - lo)).max_element();
            let name = if name == "measuring" { format!("measuring@{}", settings.deflection) } else { name.to_string() };
            println!(
                "{:<18} {:>9.0} {:>9.0} {:>10} {:>9.4} {:>7.2}% {:>7} {:>+10.4}% {:>5}/{:<3} short {:.4}{}",
                name,
                times[times.len() / 2],
                read_ms,
                r.tris,
                r.worst,
                100.0 * r.over as f64 / r.samples.max(1) as f64,
                if r.watertight { "yes".to_string() } else { format!("{} open", r.open_edges) },
                100.0 * (r.volume - solid_volume) / solid_volume,
                r.faces_meshed,
                faces,
                short,
                if r.unprojected > 0 { format!(" ({} unprojected)", r.unprojected) } else { String::new() },
            );
        }
    }
}
