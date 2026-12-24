//! Photographs a part's mesh as `parcad PART.js --geometry G.json` wrote it:
//!     cargo run -p parcad-photo --example photograph -- G.json OUT.png [scene] [material] [#rrggbb] [elevation] [azimuth] [lens mm]
//! On the graphics card, or with CPU=1 in the environment on the processor.
//! The renderer is found as the host finds it: PARCAD_PHOTO, or beside this binary.
use parcad_photo::{scene, Body, Finish, Material, Photo, Processor, Scene, View};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, geometry, out, ..] = args.as_slice() else {
        eprintln!("usage: photograph G.json OUT.png [studio|clay|dark|outdoor] [material] [#rrggbb] [elevation] [azimuth] [lens mm]");
        std::process::exit(2);
    };
    let word = |i: usize| args.get(i).map(|s| format!("\"{s}\""));
    let scene: Scene = word(3).map_or(Scene::Studio, |s| serde_json::from_str(&s).expect("a scene"));
    let material: Material = word(4).map_or(Material::Pla, |s| serde_json::from_str(&s).expect("a material"));
    let colour = args.get(5).and_then(|h| scene::linear_from_hex(h)).unwrap_or([0.69, 0.11, 0.01]);
    let g: serde_json::Value = serde_json::from_slice(&std::fs::read(geometry).expect("readable")).expect("json");
    let floats = |k: &str| g[k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect::<Vec<_>>();
    let body = Body {
        name: "part".into(),
        positions: floats("positions"),
        normals: floats("normals"),
        indices: g["indices"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect(),
        finish: Finish::Preset { material, colour },
        layers: None,
    };
    let number = |i: usize, usual: f32| args.get(i).map_or(usual, |n| n.parse().expect("a number"));
    let usual = View::default();
    let view = View {
        elevation_deg: number(6, usual.elevation_deg),
        azimuth_deg: number(7, usual.azimuth_deg),
        focal_length_mm: number(8, usual.focal_length_mm),
    };
    let photo = Photo { scene, view, eye: None, width: 1280, height: 720, samples: 4, bodies: vec![body] };
    let started = Instant::now();
    let on = if std::env::var_os("CPU").is_some() { Processor::Cpu } else { Processor::Gpu };
    let taken = parcad_photo::render(&photo, on, parcad_photo::Within { timeout: Duration::from_secs(60), threads: None, stop: None }).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    std::fs::write(out, taken.png).expect("writable");
    println!("{:?} {:?}  whole call {:.0} ms", taken.timings, taken.fell_back, started.elapsed().as_secs_f64() * 1000.0);
}
