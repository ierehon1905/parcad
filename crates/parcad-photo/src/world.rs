//! A [`Photo`] as the buffers `trace.wgsl` reads: the part on its stage, before any camera or graphics card.
//! The desktop's renderer uploads them and the chat viewer's page does the same through WebGPU
//! (`app/src/viewer/photo.ts`), so what a photo looks like is worked out here for both.

use crate::bvh::{self, Node};
use crate::scene::{self, Bounds, Light};
use crate::{edges, flats, gloss, layers};
use crate::{Eye, Photo};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/// A shadow or bounce ray starts this far off its surface, in the part's radii.
const LIFT: f32 = 5e-5;
/// A sun is this far from the part, in its radii, and as wide as the real one looks.
const SUN_RADII: f32 = 400.0;
const SUN_WIDE_DEG: f32 = 0.53;

pub type Vec4 = [f32; 4];

/// `Params` in trace.wgsl, field for field.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Params {
    pub eye: Vec4,
    pub forward: Vec4,
    pub right: Vec4,
    pub up: Vec4,
    pub centre_radius: Vec4,
    pub floor: Vec4,
    pub backdrop_top_reach: Vec4,
    pub backdrop_floor_ambient: Vec4,
    pub surroundings: Vec4,
    pub width_height_first_samples: [u32; 4],
    pub lights_bounces: [u32; 4],
}

/// What a ray that meets nothing sees: a map, and a light the same from everywhere.
pub struct Sky {
    /// 512 × 256 RGB, or one texel where the scene has no map.
    pub texels: Vec<f32>,
    pub strength: f32,
    /// The level way its azimuth 0 looks.
    pub facing: Vec3,
    /// Whether it turns with the camera, as a studio's reflections do.
    pub turns: bool,
    pub ambient: f32,
}

/// The part on its stage, as the shader binds it.
pub struct World {
    pub bounds: Bounds,
    pub nodes: Vec<Node>,
    pub triangles: Vec<[Vec4; 3]>,
    pub normals: Vec<[f32; 9]>,
    pub materials: Vec<[Vec4; 7]>,
    pub quads: Vec<[Vec4; 4]>,
    /// Each surface's gloss, every side's beads, then the flat faces.
    pub tables: Vec<[f32; 2]>,
    /// Where in the tables the flat faces' distances start: what is before them is read as whole numbers.
    pub distances_from: usize,
    pub sky: Sky,
    /// Everything of [`Params`] that no camera changes.
    still: Params,
}

fn lit(l: &Light, bounds: &Bounds, sky: &mut Sky) -> Option<[Vec4; 4]> {
    let quad = |position: Vec3, edge1: Vec3, edge2: Vec3, radiance: Vec3| {
        let across = edge1.cross(edge2);
        let facing = across.normalize().extend(across.length());
        [position.extend(radiance.x).into(), edge1.extend(radiance.y).into(), edge2.extend(radiance.z).into(), facing.into()]
    };
    match *l {
        Light::Quad { position, edge1, edge2, radiance } => Some(quad(position, edge1, edge2, Vec3::splat(radiance))),
        Light::Ambient { intensity } => {
            sky.ambient = intensity;
            None
        }
        Light::Environment { kind, strength, facing } => {
            sky.texels = scene::environment(kind).2;
            (sky.strength, sky.facing, sky.turns) = (strength, facing, true);
            None
        }
        Light::SunSky { towards_sun, turbidity, intensity } => {
            sky.texels = scene::daylight(towards_sun, turbidity);
            (sky.strength, sky.facing) = (intensity, Vec3::Y);
            let away = bounds.radius() * SUN_RADII;
            let wide = away * SUN_WIDE_DEG.to_radians();
            match scene::softbox(bounds.centre(), towards_sun, away, wide, wide, intensity) {
                Light::Quad { position, edge1, edge2, radiance } => Some(quad(position, edge1, edge2, scene::SUN * radiance)),
                _ => None,
            }
        }
    }
}

/// The triangle, turned to start opposite its longest side. The shader measures a hit along the two
/// sides from the first corner, and a needle's two long sides are nearly one line: measured along
/// those, a hit falls through the surface and shades itself (docs/ARCHITECTURE.md, "A photo's dark wedges").
fn from_the_widest_corner(t: [u32; 3], at: impl Fn(u32) -> Vec3) -> [u32; 3] {
    let opposite = |k: usize| at(t[(k + 1) % 3]).distance_squared(at(t[(k + 2) % 3]));
    let first = (0..3).max_by(|&i, &j| opposite(i).total_cmp(&opposite(j))).unwrap_or(0);
    [t[first], t[(first + 1) % 3], t[(first + 2) % 3]]
}

/// Each flat's place and size, three pairs, then every flat's distances, two to a pair. Whole numbers go as
/// floats, exact this small: a card may flush the bits of a small integer to nothing.
fn packed<'a>(flats: impl Iterator<Item = &'a flats::Flat> + Clone) -> Vec<[f32; 2]> {
    let mut starts = 6 * flats.clone().count();
    let mut out = Vec::new();
    for flat in flats.clone() {
        out.extend([[flat.least.x, flat.least.y], [flat.texel, starts as f32], [flat.width as f32, flat.height as f32]]);
        starts += flat.inside.len().next_multiple_of(2);
    }
    for flat in flats {
        out.extend(flat.inside.chunks(2).map(|two| [two[0], two.get(1).copied().unwrap_or(0.0)]));
    }
    out
}

impl World {
    pub fn of(photo: &Photo) -> Result<World, String> {
        let bounds = Bounds::of(&photo.bodies).ok_or("the part has no triangles to photograph")?;
        let mut sky = Sky { texels: vec![0.0; 3], strength: 0.0, facing: Vec3::X, turns: false, ambient: 0.0 };
        let stage = scene::stage(photo.scene, &bounds, photo.view);
        let quads: Vec<[Vec4; 4]> = stage.lights.iter().filter_map(|l| lit(l, &bounds, &mut sky)).collect();
        let mut surfaces = vec![stage.floor];
        surfaces.extend(photo.bodies.iter().map(|b| scene::worn(b, photo.scene, bounds.radius())));
        let laid = std::iter::once(None).chain(photo.bodies.iter().map(|b| b.layers));
        let materials: Vec<[Vec4; 7]> = surfaces
            .iter()
            .zip(laid)
            .zip(0u32..)
            .map(|((s, laid), index)| {
                let (up, height, bed, across) = laid.map_or((Vec3::Z, 0.0, 0.0, Vec3::X), |l| (l.up.into(), l.height_mm, l.bed_mm, l.across()));
                [
                    s.base_colour.extend(s.metallic).into(),
                    s.transmission_colour.extend(s.roughness).into(),
                    [s.specular, s.ior, s.transmission, s.transmission_depth],
                    [s.coat, s.sheen, s.sheen_roughness, index as f32],
                    s.emissive.extend(bed).into(),
                    up.extend(height).into(),
                    across.extend(s.seeps).into(),
                ]
            })
            .collect();
        // One buffer, as a card need take only eight: each surface's gloss, then every side's beads.
        let mut tables: Vec<[f32; 2]> = surfaces.iter().flat_map(|s| gloss::table(s).into_iter().chain(gloss::sheen_table(s))).collect();
        let beads_from = tables.len() as u32;
        let beads = layers::Side::ALL.map(layers::table);
        let spreads = beads.iter().flat_map(|side| layers::undrawn(side));
        tables.extend(beads.iter().flatten().flatten().map(|bead| bead.to_array()).chain(spreads.map(|spread| [spread, 0.0])));

        let flats_from = tables.len() as u32;
        let laid_flat: Vec<_> = photo.bodies.iter().map(|b| b.layers.map_or((Vec::new(), Vec::new()), |laid| flats::of(b, &laid))).collect();
        let distances_from = tables.len() + 3 * laid_flat.iter().map(|(flats, _)| flats.len()).sum::<usize>();
        tables.extend(packed(laid_flat.iter().flat_map(|(flats, _)| flats)));
        let mut before = 0;

        let mut boxes = Vec::new();
        let mut corners: Vec<[Vec4; 3]> = Vec::new();
        let mut normals: Vec<[f32; 9]> = Vec::new();
        for ((body, material), (flats, belongs)) in photo.bodies.iter().zip(1u32..).zip(&laid_flat) {
            let at = |values: &[f32], i: u32| Vec3::from_slice(&values[3 * i as usize..][..3]);
            let softened = body.layers.map(|_| edges::rounded(body));
            let body = softened.as_ref().map_or(body, |(soft, _)| soft);
            for (number, t) in body.indices.chunks_exact(3).enumerate() {
                let designed = softened.as_ref().map_or(number, |(_, from)| from[number]);
                let flat = belongs.get(designed).copied().flatten().map_or(0, |flat| before + flat + 1);
                let t = from_the_widest_corner([t[0], t[1], t[2]], |i| at(&body.positions, i));
                let [a, b, c] = t.map(|i| at(&body.positions, i));
                let [na, nb, nc] = t.map(|i| at(&body.normals, i));
                boxes.push((a.min(b).min(c), a.max(b).max(c)));
                corners.push([a.extend(material as f32).into(), (b - a).extend(flat as f32).into(), (c - a).extend(0.0).into()]);
                normals.push([na.x, na.y, na.z, nb.x, nb.y, nb.z, nc.x, nc.y, nc.z]);
            }
            before += flats.len();
        }
        let (nodes, order) = bvh::build(&boxes);
        let triangles: Vec<_> = order.iter().map(|&i| corners[i as usize]).collect();
        let normals: Vec<_> = order.iter().map(|&i| normals[i as usize]).collect();
        let none = [0.0; 4];
        let backdrop = stage.backdrop;
        let still = Params {
            centre_radius: bounds.centre().extend(bounds.radius()).into(),
            floor: backdrop.map_or([bounds.lo.z, 0.0, 1.0, 0.0], |b| [bounds.lo.z, b.floor_thins, b.floor_gone, 1.0]),
            backdrop_top_reach: backdrop.map_or(none, |b| b.top.extend(b.reach).into()),
            backdrop_floor_ambient: backdrop.map_or([0.0, 0.0, 0.0, sky.ambient], |b| b.floor.extend(sky.ambient).into()),
            surroundings: [sky.facing.x, sky.facing.y, sky.strength, bounds.radius() * LIFT],
            lights_bounces: [quads.len() as u32, scene::max_path_length(&surfaces) as u32, beads_from, flats_from],
            ..Params::zeroed()
        };
        Ok(World { bounds, nodes, triangles, normals, materials, quads, tables, distances_from, sky, still })
    }

    /// The camera at `eye`, for a picture of this size with no samples yet.
    pub fn seen_from(&self, eye: Eye, width: u32, height: u32) -> Params {
        let forward = Vec3::from(eye.direction).normalize();
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward);
        let half = (eye.fovy_deg.to_radians() / 2.0).tan();
        let mut params = self.still;
        params.eye = Vec3::from(eye.position).extend(0.0).into();
        params.forward = forward.extend(0.0).into();
        params.right = (right * half * width as f32 / height as f32).extend(0.0).into();
        params.up = (up * half).extend(0.0).into();
        params.width_height_first_samples = [width, height, 0, 0];
        if self.sky.turns {
            let facing = scene::from(eye.view().azimuth_deg, 0.0);
            params.surroundings[..2].copy_from_slice(&[facing.x, facing.y]);
        }
        params
    }

    /// For another process to upload: what no camera changes, then every buffer in the order the shader binds them.
    pub fn parts(&self) -> (Vec<u8>, [&[u8]; 7]) {
        let still = bytemuck::bytes_of(&self.still).to_vec();
        let buffers = [
            bytemuck::cast_slice(&self.nodes),
            bytemuck::cast_slice(&self.triangles),
            bytemuck::cast_slice(&self.normals),
            bytemuck::cast_slice(&self.materials),
            bytemuck::cast_slice(&self.quads),
            bytemuck::cast_slice(&self.sky.texels),
            bytemuck::cast_slice(&self.tables),
        ];
        (still, buffers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_needle_is_measured_from_its_blunt_end_and_keeps_its_way_round() {
        let corners = [Vec3::ZERO, Vec3::new(50.0, 0.1, 0.0), Vec3::new(50.0, -0.1, 0.0)];
        let [a, b, c] = from_the_widest_corner([0, 1, 2], |i| corners[i as usize]);
        assert_ne!(a, 0, "the point is the one corner to avoid");
        assert_eq!((b, c), ((a + 1) % 3, (a + 2) % 3), "turned, not flipped");
    }

    /// The page works out only where the camera stands and which way the map faces: nothing else may follow the camera.
    #[test]
    fn a_stage_keeps_its_lights_as_the_camera_goes_round() {
        let bounds = Bounds { lo: Vec3::ZERO, hi: Vec3::new(40.0, 30.0, 20.0) };
        for scene in [crate::Scene::Studio, crate::Scene::Window, crate::Scene::Clay, crate::Scene::Dark, crate::Scene::Outdoor] {
            let lights = |azimuth_deg| {
                let view = crate::View { azimuth_deg, ..Default::default() };
                let still = |l: &Light| !matches!(l, Light::Environment { .. });
                scene::stage(scene, &bounds, view).lights.into_iter().filter(still).collect::<Vec<_>>()
            };
            assert_eq!(lights(35.0), lights(200.0), "{scene:?}");
        }
    }
}
