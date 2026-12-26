//! A [`World`] written small for a page to trace, uncompressed: `unpack` in `app/src/photo-tracer.ts` reads it.
//!
//! A triangle on its own costs 116 bytes and says again what its neighbours say, so each corner is written
//! once and pointed back to, and the tree is written as how many triangles each node holds: its boxes are the
//! page's to measure. `eval/viewer-photo.json` holds the two sides together.

use crate::world::World;
use glam::Vec3;
use std::collections::HashMap;

/// Steps over the part's longest side. Fewer, and a rounded edge's narrow strips turn on the grid: at 16 bits
/// 0.03 % of a rocker's surface faced more than 10° off, at 20 bits a millionth.
const POSITION_BITS: u32 = 20;
/// Even steps either side of nothing, so a face square to an axis stays square to it.
const NORMAL_STEPS: f32 = 2047.0;
/// Of the 23 bits after a light's or a distance's first, what is written: an error of one in 4096.
const KEPT_BITS: u32 = 11;

/// What a page needs to read [`World::written`], beside its bytes.
#[derive(Clone, serde::Serialize)]
pub struct Layout {
    pub nodes: usize,
    pub triangles: usize,
    pub vertices: usize,
    /// Where the grid of the corners starts, and its step, in mm.
    pub low: [f32; 3],
    pub step: f32,
    /// Bytes of the materials, the lights, the sky and the tables, in that order.
    pub lengths: [usize; 4],
}

/// Like bytes beside like: every number's lowest, then every number's next.
fn planes(out: &mut Vec<u8>, values: &[u32], bytes: u32) {
    for byte in 0..bytes {
        out.extend(values.iter().map(|v| (v >> (8 * byte)) as u8));
    }
}

/// Small either way from nothing.
fn zigzag(change: i32) -> u32 {
    ((change << 1) ^ (change >> 31)) as u32
}

/// The way `n` points, on an octahedron unfolded into a square.
fn unfolded(n: Vec3) -> [i32; 2] {
    let n = n / n.abs().element_sum().max(f32::MIN_POSITIVE);
    let side = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
    let (x, y) = if n.z < 0.0 { ((1.0 - n.y.abs()) * side(n.x), (1.0 - n.x.abs()) * side(n.y)) } else { (n.x, n.y) };
    [x, y].map(|v| (v * NORMAL_STEPS).round() as i32)
}

fn coarse(value: f32) -> u32 {
    let dropped = 23 - KEPT_BITS;
    (value.to_bits() + (1 << (dropped - 1))) & !((1 << dropped) - 1)
}

impl World {
    /// The scene but for [`World::parts`]' `still`, and how to read it.
    pub fn written(&self) -> (Layout, Vec<u8>) {
        let corners: Vec<[Vec3; 3]> = self
            .triangles
            .iter()
            .map(|[a, e1, e2]| {
                let [a, e1, e2] = [a, e1, e2].map(|v| Vec3::from_slice(&v[..3]));
                [a, a + e1, a + e2]
            })
            .collect();
        let (low, high) = corners.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let step = ((high - low).max_element() / ((1 << POSITION_BITS) - 1) as f32).max(f32::MIN_POSITIVE);

        // Left child first, as the triangles run.
        let mut held = Vec::with_capacity(self.nodes.len());
        let mut todo = vec![0];
        while let Some(at) = todo.pop() {
            let node = self.nodes[at];
            held.push(node.count);
            if node.count == 0 {
                todo.extend([node.first as usize + 1, node.first as usize]);
            }
        }

        let mut met: HashMap<[i32; 5], u32> = HashMap::new();
        let mut back = Vec::with_capacity(3 * corners.len());
        let mut changes: [Vec<u32>; 5] = Default::default();
        let mut before = [0; 5];
        for (corners, normals) in corners.iter().zip(&self.normals) {
            for (corner, normal) in corners.iter().zip(normals.chunks_exact(3)) {
                let [x, y, z] = ((*corner - low) / step).round().as_ivec3().to_array();
                let [u, v] = unfolded(Vec3::from_slice(normal));
                let vertex = [x, y, z, u, v];
                let count = met.len() as u32;
                let known = *met.entry(vertex).or_insert(count);
                back.push(count - known);
                if known == count {
                    for ((changes, now), before) in changes.iter_mut().zip(vertex).zip(before) {
                        changes.push(zigzag(now - before));
                    }
                }
                before = vertex;
            }
        }

        let layout = Layout {
            nodes: self.nodes.len(),
            triangles: self.triangles.len(),
            vertices: met.len(),
            low: low.into(),
            step,
            lengths: [size_of_val(&self.materials[..]), size_of_val(&self.quads[..]), size_of_val(&self.sky.texels[..]), size_of_val(&self.tables[..])],
        };
        let mut out = Vec::new();
        planes(&mut out, &held, 1);
        planes(&mut out, &back, 3);
        let of_each = |values: fn(&[[f32; 4]; 3]) -> f32| self.triangles.iter().map(|t| values(t) as u32).collect::<Vec<_>>();
        planes(&mut out, &of_each(|t| t[0][3]), 2);
        planes(&mut out, &of_each(|t| t[1][3]), 3);
        for (axis, changes) in changes.iter().enumerate() {
            planes(&mut out, changes, if axis < 3 { 3 } else { 2 });
        }
        let mut words: Vec<u32> = bytemuck::cast_slice(&self.materials).to_vec();
        words.extend_from_slice(bytemuck::cast_slice(&self.quads));
        words.extend(self.sky.texels.iter().map(|&light| coarse(light)));
        let (exact, distances) = self.tables.split_at(self.distances_from);
        words.extend_from_slice(bytemuck::cast_slice(exact));
        words.extend(distances.iter().flatten().map(|&far| coarse(far)));
        planes(&mut out, &words, 4);
        (layout, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_along_an_axis_comes_to_a_whole_step() {
        assert_eq!(unfolded(Vec3::Z), [0, 0]);
        assert_eq!(unfolded(Vec3::X), [2047, 0]);
        assert_eq!(unfolded(Vec3::NEG_Y), [0, -2047]);
        assert_eq!(unfolded(Vec3::NEG_Z), [2047, 2047]);
    }

    #[test]
    fn a_number_is_kept_to_one_in_four_thousand() {
        for value in [0.0f32, 1.0, 0.15, 3.999_9, 1234.5, 1e-6] {
            let kept = f32::from_bits(coarse(value));
            assert!((kept - value).abs() <= value / 4096.0, "{value} {kept}");
        }
    }
}
