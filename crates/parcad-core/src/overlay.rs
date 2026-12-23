//! What a person marked on the part, drawn over a render for a model to read:
//! a pin as a dot, a line laid on the surface as a stroke, a loop as an
//! outline over a tint, each with its number on a plate beside it. Only what
//! the depth buffer shows is drawn, so a mark on the far side of the part does
//! not appear through it.

use crate::render::{GeometryBuffer, Rgb};

/// One mark, in model millimetres.
#[derive(Debug, Clone)]
pub enum Overlay {
    Pin { at: [f64; 3], number: u32 },
    /// Points of a line on the surface, in order; `closed` for a loop round a region.
    /// `breaks` are the points after which the line leaves the surface (an edge of the part, or off it): no stroke joins them to the next.
    Line { points: Vec<[f64; 3]>, closed: bool, breaks: Vec<usize>, number: u32 },
}

/// Bright against the renderer's greys and its dark ground, and no colour a region map uses.
const MARK: [u8; 3] = [255, 200, 0];
const INK: [u8; 3] = [20, 20, 20];
/// A loop's inside, mixed this much over what is under it.
const TINT: f32 = 0.3;
/// How far behind the visible surface, in voxels, a point may lie and still be drawn: it was taken off that surface.
const SEEN_WITHIN: f32 = 3.0;

/// Draw `overlays` onto `image`, which is `buf` downsampled by `ss`.
pub fn draw(image: &mut Rgb, buf: &GeometryBuffer, ss: u32, overlays: &[Overlay]) {
    let mut numbered = std::collections::HashSet::new();
    let Some(to_screen) = buf.screen_to_model.try_inverse() else { return };
    let ss = ss.max(1) as f32;
    let scale = (image.width / 256).max(1);
    // Where a point lands in `image`, if the part does not hide it there.
    let seen = |p: [f64; 3]| -> Option<(f32, f32)> {
        let s = to_screen.transform_point(&nalgebra::Point3::new(p[0] as f32, p[1] as f32, p[2] as f32));
        let (x, y) = (s.x.round(), s.y.round());
        if x < 0.0 || y < 0.0 || x >= buf.size as f32 || y >= buf.size as f32 {
            return None;
        }
        let front = buf.image[(y as usize, x as usize)].depth as f32;
        (front == 0.0 || s.z >= front - SEEN_WITHIN).then_some((s.x / ss, s.y / ss))
    };
    for overlay in overlays {
        match overlay {
            Overlay::Pin { at, number } => {
                let Some((x, y)) = seen(*at) else { continue };
                disc(image, x, y, 4.0 * scale as f32, INK);
                disc(image, x, y, 3.0 * scale as f32, MARK);
                if numbered.insert(*number) {
                    plate(image, x + 6.0 * scale as f32, y - 14.0 * scale as f32, *number, scale);
                }
            }
            // A loop drawn round the outside of the part lies on none of it.
            Overlay::Line { points, .. } if points.is_empty() => {}
            Overlay::Line { points, closed, breaks, number } => {
                let drawn: Vec<Option<(f32, f32)>> = points.iter().map(|p| seen(*p)).collect();
                if *closed {
                    let outline: Vec<(f32, f32)> = points.iter().filter_map(|p| project(&to_screen, *p, ss)).collect();
                    tint(image, &outline, buf, ss);
                }
                let width = if *closed { 1.5 } else { 4.0 } * scale as f32;
                let mut pairs: Vec<_> = drawn.windows(2).enumerate().filter(|(i, _)| !breaks.contains(i)).map(|(_, w)| (w[0], w[1])).collect();
                if *closed && !breaks.contains(&(drawn.len() - 1)) {
                    pairs.push((drawn[drawn.len() - 1], drawn[0]));
                }
                for (a, b) in pairs {
                    if let (Some(a), Some(b)) = (a, b) {
                        segment(image, a, b, width, MARK);
                    }
                }
                if let Some(top) = drawn.iter().flatten().copied().min_by(|a, b| a.1.total_cmp(&b.1)) {
                    if numbered.insert(*number) {
                        plate(image, top.0, top.1 - 16.0 * scale as f32, *number, scale);
                    }
                }
            }
        }
    }
}

/// Where a point lands in the downsampled image, seen or not.
fn project(to_screen: &nalgebra::Matrix4<f32>, p: [f64; 3], ss: f32) -> Option<(f32, f32)> {
    let s = to_screen.transform_point(&nalgebra::Point3::new(p[0] as f32, p[1] as f32, p[2] as f32));
    s.x.is_finite().then_some((s.x / ss, s.y / ss))
}

/// A loop's inside, tinted only where the part is.
fn tint(image: &mut Rgb, outline: &[(f32, f32)], buf: &GeometryBuffer, ss: f32) {
    if outline.len() < 3 {
        return;
    }
    let (x0, x1) = outline.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    let (y0, y1) = outline.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    for y in y0.max(0.0) as u32..=(y1.min(image.height as f32 - 1.0)) as u32 {
        for x in x0.max(0.0) as u32..=(x1.min(image.width as f32 - 1.0)) as u32 {
            let (bx, by) = ((x as f32 * ss) as usize, (y as f32 * ss) as usize);
            if by >= buf.size as usize || bx >= buf.size as usize || buf.image[(by, bx)].depth == 0 {
                continue;
            }
            if inside(outline, x as f32 + 0.5, y as f32 + 0.5) {
                let under = image.get(x, y);
                image.set(x, y, std::array::from_fn(|i| (under[i] as f32 * (1.0 - TINT) + MARK[i] as f32 * TINT) as u8));
            }
        }
    }
}

fn inside(outline: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut within = false;
    let mut j = outline.len() - 1;
    for i in 0..outline.len() {
        let (xi, yi) = outline[i];
        let (xj, yj) = outline[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            within = !within;
        }
        j = i;
    }
    within
}

fn disc(image: &mut Rgb, cx: f32, cy: f32, r: f32, colour: [u8; 3]) {
    for y in (cy - r).floor().max(0.0) as u32..=(cy + r).ceil() as u32 {
        for x in (cx - r).floor().max(0.0) as u32..=(cx + r).ceil() as u32 {
            if (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2) <= r * r {
                image.set(x, y, colour);
            }
        }
    }
}

fn segment(image: &mut Rgb, a: (f32, f32), b: (f32, f32), width: f32, colour: [u8; 3]) {
    let steps = ((b.0 - a.0).hypot(b.1 - a.1)).ceil().max(1.0) as u32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        disc(image, a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, width / 2.0, colour);
    }
}

/// A mark's number on a plate of its colour.
fn plate(image: &mut Rgb, x: f32, y: f32, number: u32, scale: u32) {
    image.label(x.max(0.0) as u32, y.max(0.0) as u32, &number.to_string(), scale, INK, MARK);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{raster, RenderOptions, Surface};
    use crate::view::View;

    #[test]
    fn a_loop_with_no_point_on_the_part_draws_nothing() {
        let (positions, normals) = ([-5.0, -5.0, 0.0, 5.0, -5.0, 0.0, 0.0, 5.0, 0.0], [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
        let surface = Surface { positions: &positions, normals: &normals, indices: &[0, 1, 2], faces: &[], bodies: &[], reference_bodies: &[] };
        let bounds = crate::measure::Aabb::from_center_half(crate::graph::V3 { x: 0.0, y: 0.0, z: 0.0 }, crate::graph::V3 { x: 5.0, y: 5.0, z: 1.0 });
        let opts = RenderOptions { size: 64, depth_samples: 64, supersample: 1, ..Default::default() };
        let buf = raster(&surface, bounds, View::Top, &opts).expect("raster");
        let drawn = |mark: Overlay| {
            let mut image = Rgb::new(64, 64, [0, 0, 0]);
            draw(&mut image, &buf, 1, &[mark]);
            image.data.iter().any(|&v| v != 0)
        };
        assert!(!drawn(Overlay::Line { points: vec![], closed: true, breaks: vec![], number: 1 }));
        assert!(drawn(Overlay::Pin { at: [0.0, 0.0, 0.0], number: 1 }));
    }

    #[test]
    fn a_point_inside_a_loop_is_inside_and_one_beside_it_is_not() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(inside(&square, 5.0, 5.0));
        assert!(!inside(&square, 15.0, 5.0));
    }
}
