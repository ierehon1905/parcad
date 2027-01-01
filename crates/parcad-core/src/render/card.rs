//! A part's picture for a card in a list of parts, and for a link to it: the
//! window's view drawn without a window, in its colours and from its angle.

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
/// The window's sun, by the way to it, and how dark the shadow it casts lies on the ground.
const SUN: [f32; 3] = [-0.5, -0.9, 1.4];
const SHADOW: f32 = 0.22;
/// How far a shadow's edge fades, as a share of the picture's width.
const PENUMBRA: f32 = 0.004;
/// How much of the light under the sky reaches a side turned away from every lamp.
const AMBIENT: f32 = 0.42;

/// The picture, `width` by three quarters of it. `face_colors` by kernel face number, as [`super::shade_view`] takes them.
pub fn card(surface: &Surface, bounds: Aabb, face_colors: &[Option<[u8; 3]>], width: u32) -> Result<Rgb> {
    drawn_as(surface, bounds, face_colors, [width, width * 3 / 4], FROM, FINER, None)
}

/// The card's drawing for a viewer at `toward` instead of the window's own corner, a little coarser: at the card's own three it took 520 MB for the heaviest part.
pub fn from_side(surface: &Surface, bounds: Aabb, face_colors: &[Option<[u8; 3]>], size: [u32; 2], toward: [f64; 3]) -> Result<Rgb> {
    drawn_as(surface, bounds, face_colors, size, toward, 2, None)
}

/// The part standing in the sun, for a link to it shown large: with its shadow on the ground, and a shine on what faces the light.
/// `corner` is how much of the top left, in pixels, the part stays out of, for what is laid there afterwards.
pub fn sunlit(surface: &Surface, bounds: Aabb, face_colors: &[Option<[u8; 3]>], size: [u32; 2], corner: [u32; 2]) -> Result<Rgb> {
    drawn_as(surface, bounds, face_colors, size, FROM, FINER, Some(corner))
}

fn drawn_as(surface: &Surface, bounds: Aabb, face_colors: &[Option<[u8; 3]>], [width, height]: [u32; 2], toward: [f64; 3], finer: u32, sunlit_beside: Option<[u32; 2]>) -> Result<Rgb> {
    let sun = sunlit_beside.is_some();
    let view = View::toward(toward).unwrap_or(View::Iso);
    let options = RenderOptions { size: width * finer, ssao: false, supersample: 1, section: None, frame: None };
    let drawn = raster(surface, bounds, view, &options)?;

    let shadow = if sun { shadow_on_ground(surface, bounds, &drawn)? } else { Vec::new() };
    let crop = Crop::around(&drawn, &shadow, width as f32 / height as f32).beside(&drawn, sunlit_beside.unwrap_or_default(), [width, height]);
    let shade = shaded(&shadow, &crop, [width, height]);
    let mut picture = Rgb::new(width, height, [0; 3]);
    for y in 0..height {
        let down = y as f32 / (height - 1).max(1) as f32;
        let sky = [0, 1, 2].map(|c| SKY[0][c] + (SKY[1][c] - SKY[0][c]) * down);
        for x in 0..width {
            let dark = shade.get((y * width + x) as usize).map_or(1.0, |covered| 1.0 - SHADOW * covered);
            let ground = sky.map(|c| c * dark);
            let mut sum = [0.0f32; 3];
            for sample in 0..finer * finer {
                let across = (x as f32 + (sample % finer) as f32 / finer as f32) / width as f32;
                let along = (y as f32 + (sample / finer) as f32 / finer as f32) / height as f32;
                let colour = crop.at(&drawn, across, along).and_then(|(px, py)| colour_at(&drawn, face_colors, px, py, ground, sun)).unwrap_or(ground);
                for c in 0..3 {
                    sum[c] += colour[c];
                }
            }
            picture.set(x, y, sum.map(|total| (total / (finer * finer) as f32).round() as u8));
        }
    }
    Ok(picture)
}

fn colour_at(drawn: &GeometryBuffer, face_colors: &[Option<[u8; 3]>], x: u32, y: u32, ground: [f32; 3], sun: bool) -> Option<[f32; 3]> {
    // Glass over whatever is behind it, as the window draws the thing a part holds.
    let reference = drawn.reference_surface(x, y);
    let part = drawn.image[(y as usize, x as usize)];
    let of_the_part = part.depth != 0 && !drawn.body_at(x, y).is_some_and(|body| drawn.is_reference(body));
    let under = of_the_part.then(|| {
        if is_depth_edge(drawn, x, y) || is_crease(drawn, x, y) {
            return EDGE;
        }
        let own = drawn.face_at(x, y).and_then(|face| face_colors.get(face as usize).copied().flatten());
        let shine = if sun { shine(part.normal) } else { 0.0 };
        lit(own.unwrap_or(PART), part.normal).map(|c| c + (255.0 - c) * shine)
    });
    if reference.depth == 0 {
        return under;
    }
    let opacity = crate::graph::Material::reference().opacity as f32;
    let glass = lit(crate::graph::REFERENCE_RGB, reference.normal);
    let behind = under.unwrap_or(ground);
    Some([0, 1, 2].map(|c| glass[c] * opacity + behind[c] * (1.0 - opacity)))
}

fn lit(colour: [u8; 3], normal: [f32; 3]) -> [f32; 3] {
    let light = AMBIENT + direct_light(normal) * 0.95;
    colour.map(|c| (f32::from(c) * light).min(255.0))
}

/// How much of the key lamp a smooth face throws at the viewer, for a view-space normal.
fn shine(normal: [f32; 3]) -> f32 {
    /// Halfway between the key lamp of [`direct_light`] and the viewer.
    const HALFWAY: [f32; 3] = [-0.45, 0.65, 1.62];
    const TIGHT: i32 = 48;
    super::dot(normalize(normal), normalize(HALFWAY)).max(0.0).powi(TIGHT) * 0.45
}

/// Each triangle of the part cast onto the ground it stands on, in the drawing's pixels. What a reference body casts is not the part's.
fn shadow_on_ground(surface: &Surface, bounds: Aabb, drawn: &GeometryBuffer) -> Result<Vec<[[f32; 2]; 3]>> {
    let to_screen = drawn.screen_to_model.try_inverse().ok_or_else(|| anyhow::anyhow!("the view transform is not invertible"))?;
    let floor = bounds.min.z as f32;
    let cast = |vertex: usize| {
        let [x, y, z] = [0, 1, 2].map(|axis| surface.positions[vertex * 3 + axis]);
        let along = (z - floor).max(0.0) / SUN[2];
        let on_screen = to_screen.transform_point(&nalgebra::Point3::new(x - SUN[0] * along, y - SUN[1] * along, floor));
        [on_screen.x, on_screen.y]
    };
    let is_reference = |triangle: usize| surface.bodies.get(triangle).and_then(|body| surface.reference_bodies.get(*body as usize)).copied().unwrap_or(false);
    let own = surface.triangles().into_iter().enumerate().filter(|(at, _)| !is_reference(*at));
    Ok(own.map(|(_, corners)| corners.map(cast)).collect())
}

/// How much of each pixel of the picture a shadow covers, its edge softened.
fn shaded(shadow: &[[[f32; 2]; 3]], crop: &Crop, [width, height]: [u32; 2]) -> Vec<f32> {
    if shadow.is_empty() {
        return Vec::new();
    }
    let scale = width as f32 / crop.width;
    let mut covered = vec![0.0f32; (width * height) as usize];
    for corners in shadow {
        let [a, b, c] = corners.map(|[x, y]| [(x - crop.left) * scale, (y - crop.top) * scale]);
        let side = |from: [f32; 2], to: [f32; 2], at: [f32; 2]| (to[0] - from[0]) * (at[1] - from[1]) - (to[1] - from[1]) * (at[0] - from[0]);
        let span = |axis: usize, most: u32| {
            let (least, greatest) = (a[axis].min(b[axis]).min(c[axis]), a[axis].max(b[axis]).max(c[axis]));
            (least.floor().clamp(0.0, most as f32) as u32, greatest.ceil().clamp(0.0, most as f32) as u32)
        };
        let ((left, right), (top, bottom)) = (span(0, width), span(1, height));
        for y in top..bottom {
            for x in left..right {
                let at = [x as f32 + 0.5, y as f32 + 0.5];
                let sides = [side(a, b, at), side(b, c, at), side(c, a, at)];
                if sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0) {
                    covered[(y * width + x) as usize] = 1.0;
                }
            }
        }
    }
    let reach = ((width as f32 * PENUMBRA).round() as usize).max(1);
    // Three passes of a box are a bell to the eye.
    for _ in 0..3 {
        covered = averaged(&covered, width as usize, 1, reach);
        covered = averaged(&covered, width as usize, width as usize, reach);
    }
    covered
}

/// Each value averaged with its neighbours `reach` steps of `step` either way, those past the picture left out.
fn averaged(values: &[f32], width: usize, step: usize, reach: usize) -> Vec<f32> {
    let height = values.len() / width;
    (0..values.len())
        .map(|at| {
            let (place, most) = if step == 1 { (at % width, width) } else { (at / width, height) };
            let (first, last) = (place.saturating_sub(reach), (place + reach).min(most - 1));
            let start = at - (place - first) * step;
            (0..=last - first).map(|n| values[start + n * step]).sum::<f32>() / (last - first + 1) as f32
        })
        .collect()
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
    /// Round the part and its shadow, which may reach past the drawing.
    fn around(drawn: &GeometryBuffer, shadow: &[[[f32; 2]; 3]], aspect: f32) -> Self {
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
        let (mut least, mut most) = (least.map(|at| at as f32), most.map(|at| at as f32));
        for corner in shadow.iter().flatten() {
            for axis in 0..2 {
                least[axis] = least[axis].min(corner[axis]);
                most[axis] = most[axis].max(corner[axis]);
            }
        }
        let filled = [0, 1].map(|axis| (most[axis] - least[axis]) * (1.0 + 2.0 * MARGIN));
        let width = filled[0].max(filled[1] * aspect);
        let height = width / aspect;
        let middle = [0, 1].map(|axis| (least[axis] + most[axis]) / 2.0);
        Self { left: middle[0] - width / 2.0, top: middle[1] - height / 2.0, width, height }
    }

    /// Drawn back until nothing of the part is in the top left `corner` of a picture of `size`.
    fn beside(mut self, drawn: &GeometryBuffer, corner: [u32; 2], [width, height]: [u32; 2]) -> Self {
        const STEP: f32 = 1.05;
        /// Enough to halve the part, which then ends far from any corner.
        const MOST_STEPS: usize = 15;
        for _ in 0..MOST_STEPS {
            let is_part = |x: u32, y: u32| {
                let shown = self.at(drawn, x as f32 / width as f32, y as f32 / height as f32);
                shown.is_some_and(|(px, py)| drawn.image[(py as usize, px as usize)].depth != 0 || drawn.reference_surface(px, py).depth != 0)
            };
            if !(0..corner[1]).any(|y| (0..corner[0]).any(|x| is_part(x, y))) {
                break;
            }
            self.left -= self.width * (STEP - 1.0) / 2.0;
            self.top -= self.height * (STEP - 1.0) / 2.0;
            self.width *= STEP;
            self.height *= STEP;
        }
        self
    }

    fn at(&self, drawn: &GeometryBuffer, across: f32, along: f32) -> Option<(u32, u32)> {
        let x = self.left + across * self.width;
        let y = self.top + along * self.height;
        let inside = |at: f32| at >= 0.0 && at < drawn.size as f32;
        (inside(x) && inside(y)).then_some((x as u32, y as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::V3;

    /// A block on the ground, `x` by `y` and `h` tall, its sides and top.
    fn block([x, y, h]: [f32; 3]) -> (Vec<f32>, Vec<f32>) {
        let (mut positions, mut normals) = (Vec::new(), Vec::new());
        let mut quad = |corners: [[f32; 3]; 4], normal: [f32; 3]| {
            for corner in [0, 1, 2, 0, 2, 3] {
                positions.extend(corners[corner]);
                normals.extend(normal);
            }
        };
        let (a, b) = (x / 2.0, y / 2.0);
        quad([[-a, -b, 0.0], [a, -b, 0.0], [a, -b, h], [-a, -b, h]], [0.0, -1.0, 0.0]);
        quad([[a, -b, 0.0], [a, b, 0.0], [a, b, h], [a, -b, h]], [1.0, 0.0, 0.0]);
        quad([[a, b, 0.0], [-a, b, 0.0], [-a, b, h], [a, b, h]], [0.0, 1.0, 0.0]);
        quad([[-a, b, 0.0], [-a, -b, 0.0], [-a, -b, h], [-a, b, h]], [-1.0, 0.0, 0.0]);
        quad([[-a, -b, h], [a, -b, h], [a, b, h], [-a, b, h]], [0.0, 0.0, 1.0]);
        (positions, normals)
    }

    #[test]
    fn a_part_in_the_sun_stands_on_its_shadow_and_a_card_has_none() {
        let (positions, normals) = block([10.0, 10.0, 60.0]);
        let surface = Surface { positions: &positions, normals: &normals, indices: &[], faces: &[0; 10], bodies: &[], reference_bodies: &[] };
        /// So dark that no side of it is taken for sky or shadow.
        const COLOUR: [Option<[u8; 3]>; 1] = [Some([10, 10, 10])];
        let bounds = Aabb { min: V3::new(-5.0, -5.0, 0.0), max: V3::new(5.0, 5.0, 60.0) };
        const SIZE: [u32; 2] = [240, 126];
        /// Pixels darker than the sky of their row, each side of the part's own.
        fn darkened(picture: &Rgb) -> [usize; 2] {
            let mut sides = [0; 2];
            let row = |y: u32| (0..SIZE[0]).map(move |x| i32::from(picture.data[((y * SIZE[0] + x) * 3) as usize]));
            for y in 0..SIZE[1] {
                let sky = row(y).next().unwrap();
                let drawn: Vec<usize> = row(y).enumerate().filter(|(_, red)| (red - sky).abs() > 45).map(|(x, _)| x).collect();
                let (Some(first), Some(last)) = (drawn.first(), drawn.last()) else { continue };
                sides[0] += row(y).take(*first).filter(|red| sky - red > 12).count();
                sides[1] += row(y).skip(last + 1).filter(|red| sky - red > 12).count();
            }
            sides
        }
        let sun = darkened(&sunlit(&surface, bounds, &COLOUR, SIZE, [0, 0]).unwrap());
        // The edge of the part itself blends with the sky, a pixel a row.
        let plain = darkened(&from_side(&surface, bounds, &COLOUR, SIZE, FROM).unwrap());
        assert!(sun[1] > plain[1] + 300 && sun[0] <= plain[0] + 5, "the shadow falls to the right, away from the sun: {sun:?}, and {plain:?} with none");
    }

    #[test]
    fn a_part_stays_out_of_the_corner_kept_for_the_logo() {
        // A wall along x begins at the top left of the window's view.
        let (positions, normals) = block([200.0, 10.0, 60.0]);
        let surface = Surface { positions: &positions, normals: &normals, indices: &[], faces: &[0; 10], bodies: &[], reference_bodies: &[] };
        const COLOUR: [Option<[u8; 3]>; 1] = [Some([10, 10, 10])];
        let bounds = Aabb { min: V3::new(-100.0, -5.0, 0.0), max: V3::new(100.0, 5.0, 60.0) };
        const SIZE: [u32; 2] = [240, 126];
        const CORNER: [u32; 2] = [64, 28];
        let dark = |picture: &Rgb, across: u32, down: u32| {
            let red = |x: u32, y: u32| picture.data[((y * SIZE[0] + x) * 3) as usize];
            (0..down).flat_map(|y| (0..across).map(move |x| (x, y))).filter(|(x, y)| red(*x, *y) < 100).count()
        };
        let anywhere = sunlit(&surface, bounds, &COLOUR, SIZE, [0, 0]).unwrap();
        let beside = sunlit(&surface, bounds, &COLOUR, SIZE, CORNER).unwrap();
        assert!(dark(&anywhere, CORNER[0], CORNER[1]) > 0, "this part does not reach the corner, so it shows nothing");
        assert_eq!(dark(&beside, CORNER[0], CORNER[1]), 0);
        let [whole, smaller] = [&anywhere, &beside].map(|picture| dark(picture, SIZE[0], SIZE[1]));
        assert!(smaller > whole / 2, "drawn back no further than it must be: {smaller} pixels of {whole}");
    }
}
