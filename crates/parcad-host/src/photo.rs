//! A photo of a built part, for a person: the built mesh split into its
//! bodies, each dressed in what the script or the request says it is made of,
//! and handed to `parcad-photo` (crates/parcad-photo).

use parcad_evaluation::Evaluated;
use parcad_photo::{scene::linear_from_hex, Body, Finish, Material, Photo, Scene, View};
use serde::Serialize;
use std::time::Duration;

/// The window's body colours (`--color-body-N` in app/src/style.css, held to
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
        .map_err(|_| format!("unknown scene {name:?}; expected \"studio\", \"clay\", \"dark\" or \"outdoor\""))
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
        Scene::Clay => "clay",
        Scene::Dark => "dark",
        Scene::Outdoor => "outdoor",
    }
}

pub fn material_name(material: Material) -> String {
    serde_json::to_value(material).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// Whether this host can take photos, and of what: the window shows its
/// control only where the answer is yes.
pub fn offered() -> serde_json::Value {
    let available = parcad_photo::available();
    serde_json::json!({
        "available": available,
        "scenes": if available { vec!["studio", "clay", "dark", "outdoor"] } else { vec![] },
        "materials": if available { Material::ALL.iter().map(|m| material_name(*m)).collect::<Vec<_>>() } else { vec![] },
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
    let names: Vec<String> = if evaluated.body_names.is_empty() { vec!["part".to_string()] } else { evaluated.body_names.clone() };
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
        if evaluated.reference_bodies.contains(name) || asked.body.as_ref().is_some_and(|b| b != name) {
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
        bodies.push(compact(name, &mine, evaluated, finish));
        dressed.push(Dressed { body: name.clone(), ..look });
    }
    if bodies.is_empty() {
        return Err("the part has no body to photograph: every body is a .reference()".into());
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
}

/// Photographs a built part. A hosted server lets the renderer have half its
/// cores: a photo holds one build slot, and the builds beside it need theirs.
pub fn take(evaluated: &Evaluated, asked: &Asked, timeout: Duration) -> Result<Taken, String> {
    let (bodies, dressed) = bodies(evaluated, asked)?;
    let photo = Photo { scene: asked.scene, view: asked.view, width: asked.width, height: asked.height, samples: asked.samples, bodies };
    let hosted = crate::tenant::current().mode == crate::tenant::Mode::Hosted;
    let threads = hosted.then(|| std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)));
    let (png, timings) = parcad_photo::render(&photo, timeout, threads).map_err(|e| e.to_string())?;
    Ok(Taken { png, timings, dressed })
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
        let css = include_str!("../../../app/src/style.css");
        for (i, hex) in PALETTE.iter().enumerate() {
            let token = format!("--color-body-{}: {hex};", i + 1);
            assert!(css.contains(&token), "style.css no longer says {token}");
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
