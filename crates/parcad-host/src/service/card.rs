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

/// The logo and the name, for whoever meets the picture away from its link. site/pictures/link-mark.ts draws it.
const LINK_MARK: &[u8] = include_bytes!("link-mark.png");
const LINK_MARK_AT: [u32; 2] = [44, 40];
/// Between the mark and the part.
const LINK_MARK_CLEAR: u32 = 24;

/// One drawing of the part, twice.
pub struct LinkPictures {
    /// What its page shows until the part is there in 3D.
    pub plain: Vec<u8>,
    /// What a messenger shows, with the logo and the name.
    pub marked: Vec<u8>,
}

/// The part as its page and a messenger show a link to it.
pub fn link_pictures(evaluated: &Evaluated) -> Result<LinkPictures, String> {
    let (mark, size) = link_mark()?;
    let corner = [0, 1].map(|axis| LINK_MARK_AT[axis] + size[axis] + LINK_MARK_CLEAR);
    let mut picture =
        drawn(evaluated, |surface, bounds, colours| parcad_core::render::sunlit(surface, bounds, colours, LINK_PICTURE, corner)).map_err(|e| format!("drawing the link's picture: {e:#}"))?;
    let encoded = |data: &[u8]| crate::parts_page::jpeg(data, LINK_PICTURE.map(|side| side as usize), LINK_PICTURE_QUALITY);
    let plain = encoded(&picture.data)?;
    for (at, pixel) in mark.chunks_exact(4).enumerate() {
        let (x, y) = (LINK_MARK_AT[0] + at as u32 % size[0], LINK_MARK_AT[1] + at as u32 / size[0]);
        let under = ((y * picture.width + x) * 3) as usize;
        let alpha = u32::from(pixel[3]);
        for (shown, own) in picture.data[under..under + 3].iter_mut().zip(pixel) {
            *shown = ((u32::from(*own) * alpha + u32::from(*shown) * (255 - alpha) + 127) / 255) as u8;
        }
    }
    Ok(LinkPictures { plain, marked: encoded(&picture.data)? })
}

/// The mark's pixels, red, green, blue and alpha, and its size.
fn link_mark() -> Result<(Vec<u8>, [u32; 2]), String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(LINK_MARK)).read_info().map_err(|e| e.to_string())?;
    let mut pixels = vec![0; reader.output_buffer_size().ok_or("the logo is too large")?];
    let frame = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
    if (frame.color_type, frame.bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) {
        return Err("link-mark.png is not RGBA of eight bits: draw it with site/pictures/link-mark.ts".to_string());
    }
    Ok((pixels, [frame.width, frame.height]))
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
