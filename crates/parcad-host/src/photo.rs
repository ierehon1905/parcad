//! A photo of a built part, for a person: the built mesh split into its
//! bodies, each dressed in what the script or the request says it is made of,
//! and handed to `parcad-photo` (crates/parcad-photo).

use parcad_evaluation::Evaluated;
pub use parcad_photo::Processor;
use parcad_photo::{scene::linear_from_hex, Body, Finish, Layers, Material, Photo, Scene, View};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// The window's body colours (`--color-body-N` in app/src/tokens.css, held to
/// it by a test), so a body is the colour it is on screen.
pub const PALETTE: [&str; 8] = ["#e8dcc0", "#6cc04a", "#5ab4e6", "#f29b38", "#e8675a", "#a88be0", "#f2d04b", "#9aa6b4"];

/// What the caller asked for, read and checked.
#[derive(Clone, Debug)]
pub struct Asked {
    pub scene: Scene,
    /// Every body in this material, over what the script draws.
    pub material: Option<Material>,
    /// `#rrggbb`, over the script's and the palette's.
    pub colour: Option<String>,
    pub view: View,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    /// One body alone, by name.
    pub body: Option<String>,
    /// Bodies left out, by name.
    pub without: Vec<String>,
    /// Exactly where the camera stands, over `view`.
    pub eye: Option<parcad_photo::Eye>,
    /// The printed bodies and the way up of each, to show their layer lines; empty for none.
    pub printed: Vec<(String, [f32; 3])>,
}

/// A photo as a window or a script asks for it, over whichever transport.
#[derive(Deserialize)]
pub struct Request {
    graph: serde_json::Value,
    #[serde(default)]
    scene: Option<String>,
    #[serde(default)]
    material: Option<String>,
    #[serde(default)]
    colour: Option<String>,
    #[serde(default)]
    azimuth_deg: Option<f32>,
    #[serde(default)]
    elevation_deg: Option<f32>,
    #[serde(default)]
    focal_length_mm: Option<f32>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    samples: Option<u32>,
    /// Bodies the window hides.
    #[serde(default)]
    without: Vec<String>,
    /// The lines a printer leaves, on the bodies it makes.
    #[serde(default)]
    layer_lines: bool,
}

impl Request {
    pub fn read(self) -> Result<(parcad_core::graph::Doc, Asked), String> {
        let doc = crate::service::parse_graph(self.graph)?;
        let view = View::default();
        let printed = if self.layer_lines { printed(&doc) } else { Vec::new() };
        let asked = Asked {
            scene: self.scene.as_deref().map(scene_named).transpose()?.unwrap_or_default(),
            material: self.material.as_deref().map(material_named).transpose()?,
            colour: self.colour,
            view: View {
                azimuth_deg: self.azimuth_deg.unwrap_or(view.azimuth_deg),
                elevation_deg: self.elevation_deg.unwrap_or(view.elevation_deg),
                focal_length_mm: self.focal_length_mm.unwrap_or(view.focal_length_mm),
            },
            width: self.width.unwrap_or(1280),
            height: self.height.unwrap_or(720),
            samples: self.samples.unwrap_or(parcad_photo::DEFAULT_SAMPLES),
            body: None,
            without: self.without,
            eye: None,
            printed,
        };
        Ok((doc, asked))
    }
}

/// How a photo a page traces is dressed (`photo_scene.rs`).
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Dress {
    scene: Option<String>,
    material: Option<String>,
    layer_lines: bool,
    without: Vec<String>,
}

impl Dress {
    pub(crate) fn on(self, doc: &parcad_core::graph::Doc) -> Result<Asked, String> {
        Ok(Asked {
            scene: self.scene.as_deref().map(scene_named).transpose()?.unwrap_or_default(),
            material: self.material.as_deref().map(material_named).transpose()?,
            colour: None,
            view: View::default(),
            width: 1,
            height: 1,
            samples: 1,
            body: None,
            without: self.without,
            eye: None,
            printed: if self.layer_lines { printed(doc) } else { Vec::new() },
        })
    }
}

/// Keeps a photo beside its part, under a name no earlier photo has.
pub fn keep(project: &str, png: &[u8]) -> Result<std::path::PathBuf, String> {
    if !png.starts_with(b"\x89PNG") {
        return Err("a photo is kept as a PNG, and this is none".into());
    }
    for number in 1..=MOST_KEPT {
        let label = if number == 1 { "photo".to_string() } else { format!("photo-{number}") };
        let path = crate::projects::export_path(project, Some(&label), "png")?;
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                std::io::Write::write_all(&mut file, png).map_err(|e| format!("writing {}: {e}", path.display()))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("writing {}: {e}", path.display())),
        }
    }
    Err(format!("{project} has {MOST_KEPT} photos beside it already: move some elsewhere first"))
}

const MOST_KEPT: usize = 999;

/// The layer height a printer is set to unless somebody changes it.
const LAYER_MM: f32 = 0.2;
const WHOLE: &str = "part";

/// The bodies a printer makes, and the way up of each.
pub fn printed(doc: &parcad_core::graph::Doc) -> Vec<(String, [f32; 3])> {
    let Some(bodies) = doc.bodies() else { return vec![(WHOLE.to_string(), [0.0, 0.0, 1.0])] };
    let up = |b: &parcad_core::graph::NamedBody| [b.up().x as f32, b.up().y as f32, b.up().z as f32];
    bodies.iter().filter(|b| b.printed()).map(|b| (b.name.clone(), up(b))).collect()
}

/// How one body was dressed, as the reply says it.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema, PartialEq)]
pub struct Dressed {
    pub body: String,
    /// A material name, or `drawn` for the script's own `.material()`.
    pub material: String,
    /// `#rrggbb`, sRGB; absent for a bare metal, which has its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
}

pub fn scene_named(name: &str) -> Result<Scene, String> {
    serde_json::from_value(serde_json::Value::String(name.to_string()))
        .map_err(|_| format!("unknown scene {name:?}; expected \"studio\", \"window\", \"clay\", \"dark\" or \"outdoor\""))
}

pub fn material_named(name: &str) -> Result<Material, String> {
    serde_json::from_value(serde_json::Value::String(name.to_string())).map_err(|_| {
        let known: Vec<String> = Material::ALL.iter().map(|m| material_name(*m)).collect();
        format!("unknown material {name:?}; expected one of {}", known.join(", "))
    })
}

pub fn scene_word(scene: Scene) -> &'static str {
    match scene {
        Scene::Studio => "studio",
        Scene::Window => "window",
        Scene::Clay => "clay",
        Scene::Dark => "dark",
        Scene::Outdoor => "outdoor",
    }
}

pub fn material_name(material: Material) -> String {
    serde_json::to_value(material).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// The scenes and materials there are to pick from.
pub(crate) fn dresses() -> serde_json::Value {
    serde_json::json!({
        "scenes": Scene::ALL.map(scene_word),
        "materials": Material::ALL.map(material_name),
        "printed_in_lines": Material::ALL.into_iter().filter(|m| m.printed_in_lines()).map(material_name).collect::<Vec<_>>(),
    })
}

/// Whether this host can take photos, and of what: the window shows its
/// control only where the answer is yes.
pub fn offered() -> serde_json::Value {
    let available = parcad_photo::available();
    serde_json::json!({
        "available": available,
        // Turning a part live holds the machine's own graphics card, which a shared server has none of.
        "live": cfg!(feature = "gpu-photo") && available && !hosted(),
        "processors": Processor::here().collect::<Vec<_>>(),
        "trace_on": processor(),
        // The page may trace one itself, on the card of whoever looks: `photo_scene.rs`, by `photo/scene`.
        "in_page": true,
        "scenes": if available { vec!["studio", "window", "clay", "dark", "outdoor"] } else { vec![] },
        "materials": if available { Material::ALL.iter().map(|m| material_name(*m)).collect::<Vec<_>>() } else { vec![] },
        "printed_in_lines": Material::ALL.iter().filter(|m| m.printed_in_lines()).map(|m| material_name(*m)).collect::<Vec<_>>(),
    })
}

/// The part's bodies as the renderer takes them, references left out: they
/// stand for what the part meets, and are no part of it.
pub fn bodies(evaluated: &Evaluated, asked: &Asked) -> Result<(Vec<Body>, Vec<Dressed>), String> {
    let triangles = evaluated.indices.len() / 3;
    let mut face_of = vec![usize::MAX; triangles];
    for run in &evaluated.face_runs {
        for t in run.start..run.start + run.count {
            if let Some(slot) = face_of.get_mut(t as usize) {
                *slot = run.face as usize;
            }
        }
    }
    let names: Vec<String> = if evaluated.body_names.is_empty() { vec![WHOLE.to_string()] } else { evaluated.body_names.clone() };
    if let Some(wanted) = &asked.body {
        if !names.contains(wanted) || evaluated.reference_bodies.contains(wanted) {
            let known: Vec<&str> = names.iter().filter(|n| !evaluated.reference_bodies.contains(n)).map(String::as_str).collect();
            return Err(format!("the part has no body {wanted:?} to photograph; its bodies are {}", known.join(", ")));
        }
    }
    let colour_asked = match &asked.colour {
        Some(hex) => Some(linear_from_hex(hex).ok_or_else(|| format!("colour {hex:?} is not six hex digits, e.g. \"#c83c32\""))?),
        None => None,
    };

    let mut bodies = Vec::new();
    let mut dressed = Vec::new();
    for (index, name) in names.iter().enumerate() {
        if evaluated.reference_bodies.contains(name) || asked.without.contains(name) || asked.body.as_ref().is_some_and(|b| b != name) {
            continue;
        }
        let mine: Vec<usize> = (0..triangles)
            .filter(|&t| evaluated.triangle_bodies.get(t).map_or(index == 0, |&b| b as usize == index))
            .collect();
        if mine.is_empty() {
            continue;
        }
        let drawn = mine
            .iter()
            .find_map(|&t| evaluated.faces.get(face_of[t]).and_then(|f| f.material.clone()));
        let palette = PALETTE[index % PALETTE.len()];
        let (finish, look) = dress(asked.material, colour_asked, asked.colour.as_deref(), drawn.as_ref(), palette);
        let mut body = compact(name, &mine, evaluated, finish);
        let up = asked.printed.iter().find(|(printed, _)| printed == name).map(|(_, up)| *up);
        body.layers = up.filter(|_| parcad_photo::scene::laid_in_lines(&finish)).map(|up| standing(&body.positions, up));
        bodies.push(body);
        dressed.push(Dressed { body: name.clone(), ..look });
    }
    if bodies.is_empty() {
        return Err("the part has no body to photograph: every body is a .reference() or hidden".into());
    }
    Ok((bodies, dressed))
}

fn dress(
    material: Option<Material>,
    colour: Option<[f32; 3]>,
    colour_hex: Option<&str>,
    drawn: Option<&parcad_core::graph::Material>,
    palette: &str,
) -> (Finish, Dressed) {
    let drawn_hex = drawn.map(|m| m.color.as_str());
    match (material, drawn) {
        (None, Some(m)) => {
            let hex = colour_hex.unwrap_or(&m.color).to_string();
            let colour = colour.or_else(|| linear_from_hex(&m.color)).unwrap_or([0.8, 0.8, 0.8]);
            let finish = Finish::Drawn {
                colour,
                roughness: m.roughness as f32,
                metalness: m.metalness as f32,
                opacity: m.opacity as f32,
                emissive: m.emissive.as_deref().and_then(linear_from_hex),
                clearcoat: m.clearcoat as f32,
            };
            (finish, Dressed { body: String::new(), material: "drawn".into(), colour: Some(hex) })
        }
        _ => {
            let material = material.unwrap_or_default();
            let hex = colour_hex.or(drawn_hex).unwrap_or(palette).to_string();
            let linear = colour.or_else(|| linear_from_hex(&hex)).unwrap_or([0.8, 0.8, 0.8]);
            let shown = material.takes_colour().then_some(hex);
            (
                Finish::Preset { material, colour: linear },
                Dressed { body: String::new(), material: material_name(material), colour: shown },
            )
        }
    }
}

fn standing(positions: &[f32], up: [f32; 3]) -> Layers {
    let along = |p: &[f32]| p.iter().zip(up).map(|(a, b)| a * b).sum::<f32>();
    let bed_mm = positions.chunks_exact(3).map(along).fold(f32::INFINITY, f32::min);
    Layers { up, bed_mm, height_mm: LAYER_MM }
}

/// One body's triangles with only the vertices they use.
fn compact(name: &str, triangles: &[usize], evaluated: &Evaluated, finish: Finish) -> Body {
    let mut renumbered = std::collections::HashMap::new();
    let mut body = Body { name: name.to_string(), finish, ..Body::default() };
    for &t in triangles {
        for &old in &evaluated.indices[3 * t..3 * t + 3] {
            let next = renumbered.len() as u32;
            let new = *renumbered.entry(old).or_insert_with(|| {
                let o = old as usize;
                body.positions.extend_from_slice(&evaluated.positions[3 * o..3 * o + 3]);
                body.normals.extend_from_slice(&evaluated.normals[3 * o..3 * o + 3]);
                next
            });
            body.indices.push(new);
        }
    }
    body
}

pub struct Taken {
    pub png: Vec<u8>,
    pub timings: parcad_photo::Timings,
    pub dressed: Vec<Dressed>,
    pub on: Processor,
    /// Why the processor asked for did not take it.
    pub fell_back: Option<String>,
}

/// Photographs a built part. A hosted server lets the renderer have half its
/// cores: a photo holds one build slot, and the builds beside it need theirs.
pub fn take(evaluated: &Evaluated, asked: &Asked, timeout: Duration) -> Result<Taken, String> {
    let (photo, dressed) = set_up(evaluated, asked)?;
    let parcad_photo::Taken { png, timings, on, fell_back } = develop(&photo, processor(), timeout, None)?;
    Ok(Taken { png, timings, dressed, on, fell_back })
}

pub(crate) fn set_up(evaluated: &Evaluated, asked: &Asked) -> Result<(Photo, Vec<Dressed>), String> {
    let (bodies, dressed) = bodies(evaluated, asked)?;
    let (width, height, samples) = (asked.width, asked.height, asked.samples);
    Ok((Photo { scene: asked.scene, view: asked.view, eye: asked.eye, width, height, samples, bodies }, dressed))
}

pub(crate) fn develop(photo: &Photo, on: Processor, timeout: Duration, stop: Option<&AtomicBool>) -> Result<parcad_photo::Taken, String> {
    let threads = hosted().then(|| std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)));
    parcad_photo::render(photo, on, parcad_photo::Within { timeout, threads, stop }).map_err(|e| e.to_string())
}

pub(crate) fn hosted() -> bool {
    crate::tenant::current().mode == crate::tenant::Mode::Hosted
}

/// What the person set photos to be traced on, kept beside their parts so that
/// the window and an agent's `photograph_part` read the same choice.
const CHOICE: &str = ".photo.json";

#[derive(Default, Serialize, serde::Deserialize)]
struct Choice {
    trace_on: Processor,
}

/// The graphics card unless the person chose otherwise; a photo falls back where there is none.
pub fn processor() -> Processor {
    let kept = std::fs::read(crate::tenant::current().root.join(CHOICE)).ok();
    kept.and_then(|bytes| serde_json::from_slice::<Choice>(&bytes).ok()).unwrap_or_default().trace_on
}

pub fn choose_processor(trace_on: Processor) -> Result<(), String> {
    let path = crate::tenant::current().root.join(CHOICE);
    let bytes = serde_json::to_vec(&Choice { trace_on }).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| format!("could not keep the choice in {}: {e}", path.display()))
}

/// A smaller copy for the reply itself, lossless WebP: a model sees what the
/// person will, without a megabyte of base64.
pub fn preview(png: &[u8], max_side: u32) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    if info.color_type != png::ColorType::Rgb || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let (w, h) = (info.width, info.height);
    let step = w.max(h).div_ceil(max_side).max(1);
    let (sw, sh) = (w / step, h / step);
    let mut data = Vec::with_capacity((sw * sh * 3) as usize);
    for y in 0..sh {
        for x in 0..sw {
            for c in 0..3 {
                let mut sum = 0u32;
                for dy in 0..step {
                    for dx in 0..step {
                        sum += buffer[(((y * step + dy) * w + x * step + dx) * 3 + c) as usize] as u32;
                    }
                }
                data.push((sum / (step * step)) as u8);
            }
        }
    }
    parcad_core::render::Rgb { width: sw, height: sh, data }.to_webp().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_is_the_windows() {
        let css = include_str!("../../../app/src/tokens.css");
        for (i, hex) in PALETTE.iter().enumerate() {
            let token = format!("--color-body-{}: {hex};", i + 1);
            assert!(css.contains(&token), "tokens.css no longer says {token}");
        }
    }

    #[test]
    fn names_read_both_ways() {
        for m in Material::ALL {
            assert_eq!(material_named(&material_name(m)).unwrap(), m);
        }
        assert!(material_named("gold").unwrap_err().contains("brass"));
        assert!(scene_named("night").unwrap_err().contains("outdoor"));
    }

    fn drawn(hex: &str) -> parcad_core::graph::Material {
        parcad_core::graph::Material { color: hex.into(), roughness: 0.3, metalness: 1.0, opacity: 1.0, emissive: None, clearcoat: 0.0 }
    }

    #[test]
    fn the_script_dresses_a_body_unless_the_request_does() {
        let (finish, look) = dress(None, None, None, Some(&drawn("#c0c0c0")), PALETTE[0]);
        assert!(matches!(finish, Finish::Drawn { metalness, .. } if metalness == 1.0));
        assert_eq!(look.material, "drawn");
        let (finish, look) = dress(Some(Material::Petg), None, None, Some(&drawn("#c83c32")), PALETTE[0]);
        assert!(matches!(finish, Finish::Preset { material: Material::Petg, .. }));
        assert_eq!(look.colour.as_deref(), Some("#c83c32"), "the script's colour carries into the asked material");
        let (_, look) = dress(None, None, None, None, PALETTE[2]);
        assert_eq!((look.material.as_str(), look.colour.as_deref()), ("pla", Some(PALETTE[2])));
        let (_, look) = dress(Some(Material::Brass), None, Some("#ff0000"), None, PALETTE[0]);
        assert_eq!(look.colour, None, "brass has its own colour");
    }
}
