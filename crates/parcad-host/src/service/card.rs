//! The part as a list of parts shows it, and what of a built part every drawing reads.

use super::{builds, Evaluated};
use parcad_core::graph::Doc;
use parcad_occt::MeshFor;

/// The kernel's face number per triangle, from the runs the mesher recorded.
pub(super) fn faces_of_triangles(evaluated: &Evaluated) -> Vec<u32> {
    let mut faces = vec![parcad_core::render::NO_FACE; evaluated.indices.len() / 3];
    for run in &evaluated.face_runs {
        for t in run.start..run.start + run.count {
            if let Some(slot) = faces.get_mut(t as usize) {
                *slot = run.face;
            }
        }
    }
    faces
}

/// The colour each face's authored material gives it, by kernel face number.
pub(super) fn colours_of_faces(evaluated: &Evaluated) -> Vec<Option<[u8; 3]>> {
    evaluated.faces.iter().map(|face| face.material.as_ref().and_then(|m| m.rgb())).collect()
}

/// The part as a list of parts shows it, a PNG `width` across.
pub fn card(evaluated: &Evaluated, width: u32) -> Result<Vec<u8>, String> {
    let faces = faces_of_triangles(evaluated);
    let references: Vec<bool> = evaluated.body_names.iter().map(|name| evaluated.reference_bodies.contains(name)).collect();
    let surface = parcad_core::render::Surface {
        positions: &evaluated.positions,
        normals: &evaluated.normals,
        indices: &evaluated.indices,
        faces: &faces,
        bodies: &evaluated.triangle_bodies,
        reference_bodies: &references,
    };
    parcad_core::render::card(&surface, evaluated.bounds, &colours_of_faces(evaluated), width)
        .and_then(|picture| picture.to_png())
        .map_err(|e| format!("drawing the part's picture: {e:#}"))
}

/// [`card`] of the build of `doc` still kept, and `None` where none is: no part is built for its picture.
pub fn card_of_kept(doc: &Doc, width: u32) -> Option<Vec<u8>> {
    let graph = serde_json::to_string(doc).ok()?;
    let built = builds::found(&crate::tenant::key(&graph), false, MeshFor::Overview)?;
    let measures = built.measures().ok()?;
    let evaluated = parcad_evaluation::evaluated_with(doc, &built.success, &measures, built.wall_ms, built.reused).ok()?;
    card(&evaluated, width).ok()
}
