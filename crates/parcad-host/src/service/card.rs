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
    drawn(evaluated, |surface, bounds, colours| parcad_core::render::card(surface, bounds, colours, width))
        .and_then(|picture| picture.to_png())
        .map_err(|e| format!("drawing the part's picture: {e:#}"))
}

/// What a messenger shows of a link: the size they all take, as a JPEG, which they all read.
const LINK_PICTURE: [u32; 2] = [1200, 630];
/// WhatsApp shows no picture over 600 KB, and a drawn part at this quality is a tenth of that.
const LINK_PICTURE_QUALITY: u8 = 88;

/// The part as a messenger shows a link to it.
pub fn link_picture(evaluated: &Evaluated) -> Result<Vec<u8>, String> {
    let picture = drawn(evaluated, |surface, bounds, colours| parcad_core::render::sunlit(surface, bounds, colours, LINK_PICTURE)).map_err(|e| format!("drawing the link's picture: {e:#}"))?;
    crate::parts_page::jpeg(&picture.data, LINK_PICTURE.map(|side| side as usize), LINK_PICTURE_QUALITY)
}

fn drawn(
    evaluated: &Evaluated,
    picture: impl FnOnce(&parcad_core::render::Surface, parcad_core::measure::Aabb, &[Option<[u8; 3]>]) -> anyhow::Result<parcad_core::render::Rgb>,
) -> anyhow::Result<parcad_core::render::Rgb> {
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
    picture(&surface, evaluated.bounds, &colours_of_faces(evaluated))
}

/// [`card`] of the build of `doc` still kept, and `None` where none is: no part is built for its picture.
pub fn card_of_kept(doc: &Doc, width: u32) -> Option<Vec<u8>> {
    let graph = serde_json::to_string(doc).ok()?;
    let built = builds::found(&crate::tenant::key(&graph), false, MeshFor::Overview)?;
    let measures = built.measures().ok()?;
    let evaluated = parcad_evaluation::evaluated_with(doc, &built.success, &measures, built.wall_ms, built.reused).ok()?;
    card(&evaluated, width).ok()
}
