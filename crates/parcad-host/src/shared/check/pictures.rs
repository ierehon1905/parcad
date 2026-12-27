//! A shared part drawn from the mesh its page shows, from every side and cut
//! open: one view hides what is behind it, and a box can hold something.

use crate::viewer_pack::VIEWER_FORMAT;
use crate::{mesh_read, parts_page};
use parcad_core::graph::{Material, V3};
use parcad_core::measure::Aabb;
use parcad_core::render::{self, RenderOptions, Surface};
use parcad_core::view::{Axis, Section, View};
use serde::Deserialize;

/// Whole squares of 28 pixels, which is what a picture is charged by: 588 tokens each.
const SIZE: [u32; 2] = [784, 588];
const QUALITY: u8 = 85;

/// Four corners of a cube that see all six of its sides, three from each.
const CORNERS: [(&str, [f64; 3]); 4] = [
    ("From the front right, above", [0.72, -1.0, 0.62]),
    ("From the back left, above", [-0.72, 1.0, 0.62]),
    ("From the back right, below", [1.0, 0.72, -0.62]),
    ("From the front left, below", [-1.0, -0.72, -0.62]),
];

/// One picture, a JPEG, and what it shows.
pub struct Picture {
    pub shows: String,
    pub jpeg: Vec<u8>,
}

/// What of the packed header the pictures need.
#[derive(Deserialize)]
struct Header {
    faces: Vec<Face>,
    snapshot: Bounds,
}

#[derive(Deserialize)]
struct Face {
    body: Option<String>,
    material: Option<Material>,
}

#[derive(Deserialize)]
struct Bounds {
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    #[serde(default)]
    named_bodies: Vec<Body>,
}

#[derive(Deserialize)]
struct Body {
    name: String,
    #[serde(default)]
    reference: bool,
}

#[derive(Deserialize)]
struct Packed {
    format: String,
    header: String,
    mesh: String,
}

/// The part in `part.json` from the sides above, its broadest side straight on, and a cut through its middle.
pub(super) fn of(packed: &[u8]) -> Result<Vec<Picture>, String> {
    let packed: Packed = serde_json::from_slice(packed).map_err(|e| format!("reading the shared part: {e}"))?;
    if packed.format != VIEWER_FORMAT {
        return Err(format!("the shared part is in the format {}, and this reads {VIEWER_FORMAT}", packed.format));
    }
    let header: Header = serde_json::from_slice(&unpacked(&packed.header)?).map_err(|e| format!("reading the shared part: {e}"))?;
    let mesh = mesh_read::read(&unpacked(&packed.mesh)?)?;

    let bodies = &header.snapshot.named_bodies;
    let body_of = |face: u32| {
        let name = header.faces.get(face as usize).and_then(|face| face.body.as_deref());
        name.and_then(|name| bodies.iter().position(|body| body.name == name)).unwrap_or(0) as u32
    };
    let by_run = |number: &dyn Fn(u32) -> u32| -> Vec<u32> {
        mesh.face_runs.iter().flat_map(|run| std::iter::repeat_n(number(run.face), run.count as usize)).collect()
    };
    let faces = by_run(&|face| face);
    let triangle_bodies = by_run(&body_of);
    let references: Vec<bool> = bodies.iter().map(|body| body.reference).collect();
    let surface = Surface {
        positions: &mesh.positions,
        normals: &mesh.normals,
        indices: &mesh.indices,
        faces: &faces,
        bodies: &triangle_bodies,
        reference_bodies: &references,
    };
    let colours: Vec<Option<[u8; 3]>> = header.faces.iter().map(|face| face.material.as_ref().and_then(Material::rgb)).collect();
    let corner = |[x, y, z]: [f64; 3]| V3::new(x, y, z);
    let bounds = Aabb { min: corner(header.snapshot.bounds_min), max: corner(header.snapshot.bounds_max) };

    let (axis, toward) = broadest(&bounds);
    let mut pictures = Vec::new();
    let sides = CORNERS.into_iter().chain([("Its broadest side, straight on", toward)]);
    for (shows, toward) in sides {
        let drawn = render::from_side(&surface, bounds, &colours, SIZE, toward).map_err(|e| format!("drawing the shared part: {e:#}"))?;
        pictures.push(Picture { shows: shows.to_string(), jpeg: parts_page::jpeg(&drawn.data, SIZE.map(|side| side as usize), QUALITY)? });
    }
    if let Ok(jpeg) = cut_open(&surface, bounds, &colours, axis, toward) {
        pictures.push(Picture { shows: "The same side, cut through the middle: the cut material is flat orange".to_string(), jpeg });
    }
    Ok(pictures)
}

fn unpacked(text: &str) -> Result<Vec<u8>, String> {
    let small = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, text).map_err(|e| format!("reading the shared part: {e}"))?;
    zstd::decode_all(small.as_slice()).map_err(|e| format!("reading the shared part: {e}"))
}

/// The axis the part is thinnest along, and the way to a viewer who looks along it.
fn broadest(bounds: &Aabb) -> (Axis, [f64; 3]) {
    let size = bounds.size();
    if size.z <= size.x && size.z <= size.y {
        (Axis::Z, [0.0, 0.0, 1.0])
    } else if size.y <= size.x {
        (Axis::Y, [0.0, -1.0, 0.0])
    } else {
        (Axis::X, [1.0, 0.0, 0.0])
    }
}

fn cut_open(surface: &Surface, bounds: Aabb, colours: &[Option<[u8; 3]>], axis: Axis, toward: [f64; 3]) -> Result<Vec<u8>, String> {
    let side = SIZE[1];
    let view = View::toward(toward).unwrap_or(View::Iso);
    let options = RenderOptions { size: side, section: Some(Section { axis, at_mm: None, keep: None }), ..RenderOptions::default() };
    let drawn = render::raster(surface, bounds, view, &options).map_err(|e| format!("cutting the shared part: {e:#}"))?;
    let picture = render::shade_view(&drawn, &options, colours).downsample(options.supersample);
    parts_page::jpeg(&picture.data, [side as usize; 2], QUALITY)
}
