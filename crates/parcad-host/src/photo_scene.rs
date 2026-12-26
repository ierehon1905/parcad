//! A photo's scene, for a page to trace on the graphics card of whoever looks:
//! the chat viewer's and ParCAD web's. What a photo looks like is decided here,
//! as for every other photo; the page (`app/src/photo-tracer.ts`) adds the
//! camera and runs the shader.

use crate::{in_pieces, photo, service};
use parcad_core::graph::Doc;
use parcad_photo::{wire::Layout, world::World};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How `parcad_photo::wire` writes it; a page that reads another says so.
pub(crate) const FORMAT: &str = "parcad-photo/2";
const ZSTD_LEVEL: i32 = 6;

/// A part of more triangles is photographed at a glance (`MeshFor::Glance`): a
/// pixel's worth coarser, and as light to set up and to send as any other.
const WHOLE_MAX_TRIANGLES: usize = 400_000;
/// The longest scene a page is sent.
const MAX_BYTES: usize = in_pieces::PIECE_BYTES * in_pieces::MOST_PIECES;

/// How many are kept: a chat loads its page anew when the person comes back, and a scene is picked, left and picked again.
const KEPT: usize = 3;

/// One photo, held while it is being set up: whoever asks for the same meanwhile waits for it.
type Held = Arc<Mutex<Option<Packed>>>;
static PHOTOS: Mutex<VecDeque<(String, Held)>> = Mutex::new(VecDeque::new());

/// A build that stopped midway leaves a lock poisoned and nothing in it, so it is only set up again.
fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `PackedPhoto` in `app/src/photo-tracer.ts`.
#[derive(Clone, Serialize)]
pub(crate) struct Packed {
    format: &'static str,
    still: String,
    sky_turns: bool,
    layout: Layout,
    pub(crate) scene: String,
    offers: serde_json::Value,
}

/// The part on its stage, dressed as asked.
pub(crate) fn of(doc: &Doc, dress: photo::Dress, budget: Duration) -> Result<Packed, String> {
    let held = held_as(service::script_sha256(&serde_json::json!([doc, dress]).to_string()));
    let mut photo = locked(&held);
    if photo.is_none() {
        *photo = Some(set_up(doc, dress, budget)?);
    }
    Ok(photo.clone().expect("set up just now"))
}

fn held_as(name: String) -> Held {
    let mut photos = locked(&PHOTOS);
    let held = photos.iter().position(|(known, _)| *known == name).and_then(|at| photos.remove(at)).map_or_else(Held::default, |(_, held)| held);
    photos.push_back((name, held.clone()));
    if photos.len() > KEPT {
        photos.pop_front();
    }
    held
}

fn set_up(doc: &Doc, dress: photo::Dress, budget: Duration) -> Result<Packed, String> {
    let asked = dress.on(doc)?;
    let set = |evaluated: &service::Evaluated| {
        let (photo, _) = photo::set_up(evaluated, &asked)?;
        packed(&World::of(&photo)?)
    };
    let whole = service::evaluate_to_view(doc, budget)?;
    if whole.indices.len() / 3 <= WHOLE_MAX_TRIANGLES {
        let sent = set(&whole)?;
        if sent.scene.len() <= MAX_BYTES {
            return Ok(sent);
        }
    }
    let sent = set(&service::evaluate_at_a_glance(doc, budget)?)?;
    if sent.scene.len() > MAX_BYTES {
        let mb = |bytes: usize| bytes as f64 / 1e6;
        return Err(format!(
            "the photo comes to {:.1} MB, over the {:.1} MB sent to a page; hide some bodies and take it again",
            mb(sent.scene.len()),
            mb(MAX_BYTES)
        ));
    }
    Ok(sent)
}

fn packed(world: &World) -> Result<Packed, String> {
    let (layout, bytes) = world.written();
    let packed = zstd::encode_all(bytes.as_slice(), ZSTD_LEVEL).map_err(|e| format!("compressing the photo's scene: {e}"))?;
    let base64 = |bytes: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    Ok(Packed {
        format: FORMAT,
        still: base64(&world.parts().0),
        sky_turns: world.sky.turns,
        layout,
        scene: base64(&packed),
        offers: photo::dresses(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_asked_for_again_is_the_one_being_set_up() {
        let first = held_as("a photo".into());
        assert!(Arc::ptr_eq(&first, &held_as("a photo".into())));
        for other in 0..KEPT {
            held_as(format!("another {other}"));
        }
        assert!(!Arc::ptr_eq(&first, &held_as("a photo".into())), "crowded out, it is set up again");
    }

    /// A bent sheet 12 mm across, printed lying: a flat to lay lines on, a slope, and between them an edge to soften.
    fn bent_sheet() -> parcad_photo::Body {
        let along = [([0.0, 5.0], [0.0, 1.0]), ([7.0, 5.0], [0.0, 1.0]), ([7.0, 5.0], [0.6, 0.8]), ([12.0, 1.25], [0.6, 0.8])];
        let mut body = parcad_photo::Body {
            name: "sheet".into(),
            layers: Some(parcad_photo::Layers { up: [0.0, 0.0, 1.0], bed_mm: 0.0, height_mm: 0.2 }),
            ..Default::default()
        };
        for y in [0.0f32, 5.0] {
            for ([x, z], [nx, nz]) in along {
                body.positions.extend([x, y, z]);
                body.normals.extend([nx, 0.0, nz]);
            }
        }
        body.indices = vec![0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6];
        body
    }

    /// What `app/src/photo-tracer.test.ts` unpacks into the same buffers.
    #[test]
    fn agrees_with_the_shared_photo() {
        use parcad_photo::world::World;
        let (scene, view) = (parcad_photo::Scene::Studio, parcad_photo::View::default());
        let photo = parcad_photo::Photo { scene, view, eye: None, width: 64, height: 32, samples: 1, bodies: vec![bent_sheet()] };
        let mut world = World::of(&photo).unwrap();
        // Enough of the two long buffers to hold the format to; what they say is the photo's own business.
        world.sky.texels.truncate(6);
        world.tables.drain(4..world.distances_from - 3);
        world.distances_from = 7;
        world.tables.truncate(40);
        let mut packed = serde_json::json!(packed(&world).unwrap());
        packed["offers"] = serde_json::Value::Null;
        let of = |t: &[[f32; 4]; 3]| t.iter().flatten().copied().collect::<Vec<f32>>();
        let shared = serde_json::json!({
            "packed": packed,
            "triangles": world.triangles.iter().map(of).collect::<Vec<_>>(),
            "normals": world.normals.iter().map(|n| n.to_vec()).collect::<Vec<_>>(),
            "materials": world.materials.iter().flatten().flatten().collect::<Vec<_>>(),
            "quads": world.quads.iter().flatten().flatten().collect::<Vec<_>>(),
            "sky": world.sky.texels,
            "tables": world.tables.iter().flatten().collect::<Vec<_>>(),
        });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/viewer-photo.json");
        if std::env::var_os("PARCAD_RECORD").is_some() {
            std::fs::write(path, format!("{shared}\n")).unwrap();
        }
        let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        // Both through text, which may keep a number to its last digit but one.
        let shared: serde_json::Value = serde_json::from_str(&shared.to_string()).unwrap();
        for part in ["layout", "scene"] {
            assert_eq!(
                recorded["packed"][part], shared["packed"][part],
                "the photo is written another way: change app/src/photo-tracer.ts and PHOTO_FORMAT with it, then record with PARCAD_RECORD=1"
            );
        }
    }
}
