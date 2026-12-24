//! The picture a model gets of what a person marked in the chat viewer: the
//! renderer's own view of the part, from the side the person was looking at,
//! with each pin and drawn line on it and the ruler in the corner. Drawn from
//! the marks' points, never a screenshot of the viewer's shaded scene.

use parcad_core::overlay::Overlay;
use parcad_core::render::{RenderOptions, Surface, NO_FACE};
use parcad_core::view::View;

use crate::service::Evaluated;

/// The long side of the picture, in pixels: enough to read a loop, few image tokens.
pub const SIZE: u32 = 512;

/// Render `evaluated` looking from `toward` (any length, toward the viewer) with `marks` drawn on it, as PNG bytes.
pub fn png(evaluated: &Evaluated, toward: [f64; 3], marks: &[Overlay]) -> Result<Vec<u8>, String> {
    let length = toward.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length < 1e-9 {
        return Err("the direction the view was seen from is zero; send the camera's direction toward the viewer".into());
    }
    let view = View::Toward(toward.map(|v| (v / length * 1000.0).round() as i32));
    let mut triangle_faces = vec![NO_FACE; evaluated.indices.len() / 3];
    for run in &evaluated.face_runs {
        for t in run.start..run.start + run.count {
            if let Some(slot) = triangle_faces.get_mut(t as usize) {
                *slot = run.face;
            }
        }
    }
    let reference_of_body: Vec<bool> = evaluated.body_names.iter().map(|name| evaluated.reference_bodies.contains(name)).collect();
    let surface = Surface {
        positions: &evaluated.positions,
        normals: &evaluated.normals,
        indices: &evaluated.indices,
        faces: if evaluated.face_runs.is_empty() { &[] } else { &triangle_faces },
        bodies: &evaluated.triangle_bodies,
        reference_bodies: &reference_of_body,
    };
    let opts = RenderOptions { size: SIZE, ..Default::default() };
    let buffer = parcad_core::render::raster(&surface, evaluated.bounds, view, &opts).map_err(|e| format!("drawing the marked view: {e:#}"))?;
    let ss = opts.supersample.clamp(1, 4);
    let mut image = parcad_core::render::shade_view(&buffer, &opts, &[]).downsample(ss);
    parcad_core::overlay::draw(&mut image, &buffer, ss, marks);
    parcad_core::scale_bar::draw_scale(&mut image, parcad_core::view::Frame::whole(evaluated.bounds));
    image.to_png().map_err(|e| format!("encoding the marked view: {e:#}"))
}

/// What the chat viewer sends to have its marks drawn: the side it was looking from, and each mark's points.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    /// The camera's direction toward the viewer.
    pub toward: [f64; 3],
    pub marks: Vec<Mark>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Mark {
    Pin { at: [f64; 3], number: u32 },
    Line {
        points: Vec<[f64; 3]>,
        closed: bool,
        /// Points after which the line leaves the surface: no stroke to the next.
        #[serde(default)]
        breaks: Vec<usize>,
        number: u32,
    },
}

/// At most this many marks are drawn, and this many points of a line: more is not a person pointing.
const MOST_MARKS: usize = 32;
const MOST_POINTS: usize = 4_000;

/// The saved `project`, built as the viewer draws it, with `asked`'s marks on it.
pub fn of_project(project: &str, variant: Option<String>, asked: &Asked) -> Result<Vec<u8>, String> {
    if asked.marks.len() > MOST_MARKS || asked.marks.iter().any(|m| matches!(m, Mark::Line { points, .. } if points.len() > MOST_POINTS)) {
        return Err(format!("at most {MOST_MARKS} marks of {MOST_POINTS} points each are drawn"));
    }
    let budget = crate::service::budget(Some(crate::viewer_pack::VIEWER_KERNEL_S));
    let source = crate::service::resolve_script(None, Some(project), &[], None)?.in_variant(variant)?;
    let built = source.build(budget.script)?;
    let doc = crate::service::parse_graph(built.graph.clone())?;
    let evaluated = crate::service::evaluate_to_view(&doc, budget.kernel).map_err(|e| crate::mcp::located(&built, &doc, e))?;
    let marks: Vec<Overlay> = asked
        .marks
        .iter()
        .map(|mark| match mark {
            Mark::Pin { at, number } => Overlay::Pin { at: *at, number: *number },
            Mark::Line { points, closed, breaks, number } => Overlay::Line { points: points.clone(), closed: *closed, breaks: breaks.clone(), number: *number },
        })
        .collect();
    png(&evaluated, asked.toward, &marks)
}
