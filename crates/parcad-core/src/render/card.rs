//! A part's picture for a card in a list of parts: the window's thumbnail
//! drawn without a window, in the window's colours and from its angle.

use super::{direct_light, is_depth_edge, normalize, raster, GeometryBuffer, RenderOptions, Rgb, Surface};
use crate::measure::Aabb;
use crate::view::View;
use anyhow::Result;

/// `LOOK` in app/src/viewport.ts: the sky from top to bottom, a part of no material of its own, its edges.
const SKY: [[f32; 3]; 2] = [[206.0, 214.0, 224.0], [139.0, 154.0, 175.0]];
const PART: [u8; 3] = [138, 150, 168];
const EDGE: [f32; 3] = [43.0, 52.0, 64.0];
/// `VIEWS.threeQuarter` there.
const FROM: [f64; 3] = [0.72, -1.0, 0.62];

/// Free space round the part, as a share of what it fills.
const MARGIN: f32 = 0.16;
/// Pixels rasterised per pixel shown.
const FINER: u32 = 3;
/// How much of the light under the sky reaches a side turned away from every lamp.
const AMBIENT: f32 = 0.42;

/// The picture, `width` by three quarters of it. `face_colors` by kernel face number, as [`super::shade_view`] takes them.
pub fn card(surface: &Surface, bounds: Aabb, face_colors: &[Option<[u8; 3]>], width: u32) -> Result<Rgb> {
    let height = width * 3 / 4;
    let view = View::toward(FROM).unwrap_or(View::Iso);
    let options = RenderOptions { size: width * FINER, ssao: false, supersample: 1, section: None, frame: None };
    let drawn = raster(surface, bounds, view, &options)?;

    let crop = Crop::around(&drawn, width as f32 / height as f32);
    let mut picture = Rgb::new(width, height, [0; 3]);
    for y in 0..height {
        let down = y as f32 / (height - 1).max(1) as f32;
        let sky = [0, 1, 2].map(|c| SKY[0][c] + (SKY[1][c] - SKY[0][c]) * down);
        for x in 0..width {
            let mut sum = [0.0f32; 3];
            for sample in 0..FINER * FINER {
                let across = (x as f32 + (sample % FINER) as f32 / FINER as f32) / width as f32;
                let along = (y as f32 + (sample / FINER) as f32 / FINER as f32) / height as f32;
                let colour = crop.at(&drawn, across, along).and_then(|(px, py)| colour_at(&drawn, face_colors, px, py, sky)).unwrap_or(sky);
                for c in 0..3 {
                    sum[c] += colour[c];
                }
            }
            picture.set(x, y, sum.map(|total| (total / (FINER * FINER) as f32).round() as u8));
        }
    }
    Ok(picture)
}

fn colour_at(drawn: &GeometryBuffer, face_colors: &[Option<[u8; 3]>], x: u32, y: u32, sky: [f32; 3]) -> Option<[f32; 3]> {
    // Glass over whatever is behind it, as the window draws the thing a part holds.
    let reference = drawn.reference_surface(x, y);
    let part = drawn.image[(y as usize, x as usize)];
    let of_the_part = part.depth != 0 && !drawn.body_at(x, y).is_some_and(|body| drawn.is_reference(body));
    let under = of_the_part.then(|| {
        if is_depth_edge(drawn, x, y) || is_crease(drawn, x, y) {
            return EDGE;
        }
        let own = drawn.face_at(x, y).and_then(|face| face_colors.get(face as usize).copied().flatten());
        lit(own.unwrap_or(PART), part.normal)
    });
    if reference.depth == 0 {
        return under;
    }
    let opacity = crate::graph::Material::reference().opacity as f32;
    let glass = lit(crate::graph::REFERENCE_RGB, reference.normal);
    let behind = under.unwrap_or(sky);
    Some([0, 1, 2].map(|c| glass[c] * opacity + behind[c] * (1.0 - opacity)))
}

fn lit(colour: [u8; 3], normal: [f32; 3]) -> [f32; 3] {
    let light = AMBIENT + direct_light(normal) * 0.95;
    colour.map(|c| (f32::from(c) * light).min(255.0))
}

/// Where two faces meet at an angle: the line the window draws between them.
fn is_crease(drawn: &GeometryBuffer, x: u32, y: u32) -> bool {
    /// Faces nearer in direction than this run on into each other.
    const SAME_WAY: f32 = 0.94;
    let here = drawn.image[(y as usize, x as usize)];
    [(1, 0), (0, 1)].into_iter().any(|(dx, dy)| {
        let (nx, ny) = (x + dx, y + dy);
        if nx >= drawn.size || ny >= drawn.size || drawn.face_at(nx, ny) == drawn.face_at(x, y) {
            return false;
        }
        let other = drawn.image[(ny as usize, nx as usize)];
        other.depth != 0 && super::dot(normalize(here.normal), normalize(other.normal)) < SAME_WAY
    })
}

/// The part of the drawing the picture shows, in its pixels; past the drawing there is only sky.
struct Crop {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl Crop {
    fn around(drawn: &GeometryBuffer, aspect: f32) -> Self {
        let (mut least, mut most) = ([drawn.size; 2], [0u32; 2]);
        for y in 0..drawn.size {
            for x in 0..drawn.size {
                if drawn.image[(y as usize, x as usize)].depth == 0 && drawn.reference_surface(x, y).depth == 0 {
                    continue;
                }
                least = [least[0].min(x), least[1].min(y)];
                most = [most[0].max(x + 1), most[1].max(y + 1)];
            }
        }
        if most[0] <= least[0] {
            (least, most) = ([0; 2], [drawn.size; 2]);
        }
        let filled = [0, 1].map(|axis| (most[axis] - least[axis]) as f32 * (1.0 + 2.0 * MARGIN));
        let width = filled[0].max(filled[1] * aspect);
        let height = width / aspect;
        let middle = [0, 1].map(|axis| (least[axis] + most[axis]) as f32 / 2.0);
        Self { left: middle[0] - width / 2.0, top: middle[1] - height / 2.0, width, height }
    }

    fn at(&self, drawn: &GeometryBuffer, across: f32, along: f32) -> Option<(u32, u32)> {
        let x = self.left + across * self.width;
        let y = self.top + along * self.height;
        let inside = |at: f32| at >= 0.0 && at < drawn.size as f32;
        (inside(x) && inside(y)).then_some((x as u32, y as u32))
    }
}
