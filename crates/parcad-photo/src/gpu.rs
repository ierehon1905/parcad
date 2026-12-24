//! A [`Photo`] traced on the graphics card: Metal, Vulkan or DirectX 12, whichever this machine has.
//! The surfaces, lights and camera are [`scene`]'s, as OSPRay's are; only the tracer differs.

use crate::bvh;
use crate::denoise::{Denoiser, Quality};
use crate::{edges, flats, gloss, layers};
use crate::scene::{self, Bounds, Light};
use crate::{Eye, Photo};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

/// From this many samples the denoiser leaves nothing a longer wait would improve.
pub const SETTLED_SAMPLES: u32 = 128;
/// One submission's length: past about two seconds an operating system resets the card.
const SUBMIT_FOR: Duration = Duration::from_millis(30);
/// A shadow or bounce ray starts this far off its surface, in the part's radii.
const LIFT: f32 = 5e-5;
/// A sun is this far from the part, in its radii, and as wide as the real one looks.
const SUN_RADII: f32 = 400.0;
const SUN_WIDE_DEG: f32 = 0.53;

type Vec4 = [f32; 4];

/// `Params` in trace.wgsl, field for field.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    eye: Vec4,
    forward: Vec4,
    right: Vec4,
    up: Vec4,
    centre_radius: Vec4,
    floor: Vec4,
    backdrop_top_reach: Vec4,
    backdrop_floor_ambient: Vec4,
    surroundings: Vec4,
    width_height_first_samples: [u32; 4],
    lights_bounces: [u32; 4],
}

pub struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    trace: wgpu::ComputePipeline,
    pub name: String,
    in_software: bool,
}

impl Card {
    pub fn open() -> Result<Card, String> {
        let instance = wgpu::Instance::default();
        let in_software = std::env::var_os(crate::SOFTWARE_CARD).is_some();
        let wanted = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: in_software,
            ..Default::default()
        };
        let adapter = pollster::block_on(instance.request_adapter(&wanted)).map_err(|e| format!("no graphics card: {e}"))?;
        let info = adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu && !in_software {
            return Err(format!("no graphics card: {} draws on the processor", info.name));
        }
        let limits = wgpu::Limits {
            max_storage_buffer_binding_size: adapter.limits().max_storage_buffer_binding_size,
            max_buffer_size: adapter.limits().max_buffer_size,
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }))
            .map_err(|e| format!("{} would not start: {e}", info.name))?;
        let shader = device.create_shader_module(wgpu::include_wgsl!("trace.wgsl"));
        let pipeline = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let trace = pipeline("main");
        Ok(Card { device, queue, trace, name: info.name, in_software })
    }

    fn storage(&self, bytes: &[u8]) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytes, usage: wgpu::BufferUsages::STORAGE })
    }

    fn empty(&self, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false })
    }

    fn bind(&self, pipeline: &wgpu::ComputePipeline, buffers: &[(u32, &wgpu::Buffer)]) -> wgpu::BindGroup {
        let entries: Vec<_> = buffers.iter().map(|(at, b)| wgpu::BindGroupEntry { binding: *at, resource: b.as_entire_binding() }).collect();
        let layout = pipeline.get_bind_group_layout(0);
        self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &layout, entries: &entries })
    }

    fn finish(&self) -> Result<(), String> {
        self.device.poll(wgpu::PollType::wait_indefinitely()).map(|_| ()).map_err(|e| format!("the graphics card stopped: {e}"))
    }

    fn read<T: Pod>(&self, from: &wgpu::Buffer) -> Result<Vec<T>, String> {
        let to = self.empty(from.size(), wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let mut work = self.device.create_command_encoder(&Default::default());
        work.copy_buffer_to_buffer(from, 0, &to, 0, from.size());
        self.queue.submit([work.finish()]);
        let (said, hear) = std::sync::mpsc::channel();
        to.map_async(wgpu::MapMode::Read, .., move |r| drop(said.send(r)));
        self.finish()?;
        hear.recv().map_err(|e| e.to_string())?.map_err(|e| format!("the picture could not be read back: {e}"))?;
        let view = to.get_mapped_range(..).map_err(|e| e.to_string())?;
        Ok(bytemuck::cast_slice(&view).to_vec())
    }
}

/// The part on its stage, on the card.
struct Set {
    bounds: Bounds,
    scene: crate::Scene,
    nodes: wgpu::Buffer,
    triangles: wgpu::Buffer,
    normals: wgpu::Buffer,
    materials: wgpu::Buffer,
    tables: wgpu::Buffer,
    beads_from: u32,
    flats_from: u32,
    bounces: u32,
}

/// One size of picture from one place, and the samples it has so far.
struct Film {
    eye: Eye,
    width: u32,
    height: u32,
    params: Params,
    uniform: wgpu::Buffer,
    sums: wgpu::Buffer,
    trace: wgpu::BindGroup,
    samples: u32,
}

pub struct Tracer {
    card: Card,
    set: Set,
    film: Option<Film>,
    ms_per_sample_pixel: f64,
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
            (sky.strength, sky.facing) = (strength, facing);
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

struct Sky {
    texels: Vec<f32>,
    strength: f32,
    facing: Vec3,
    ambient: f32,
}

impl Tracer {
    pub fn new(photo: &Photo) -> Result<Tracer, String> {
        let card = Card::open()?;
        let set = Set::of(photo, &card)?;
        Ok(Tracer { card, set, film: None, ms_per_sample_pixel: 0.0 })
    }

    pub fn card(&self) -> &str {
        &self.card.name
    }

    /// The samples to take where `asked` were asked for: a card has the settled picture in the time a
    /// processor needs for a few samples, so only a card in software keeps to the number.
    pub fn samples_for(&self, asked: u32) -> u32 {
        if self.card.in_software { asked } else { asked.max(SETTLED_SAMPLES) }
    }

    pub fn restage(&mut self, photo: &Photo) -> Result<(), String> {
        self.set = Set::of(photo, &self.card)?;
        self.film = None;
        Ok(())
    }

    /// Points the camera; a view already on the film keeps its samples.
    pub fn look(&mut self, eye: Eye, width: u32, height: u32) {
        let eye = scene::above_floor(eye, &self.set.bounds);
        if self.film.as_ref().is_some_and(|f| (f.eye, f.width, f.height) == (eye, width, height)) {
            return;
        }
        self.film = Some(Film::new(&self.card, &self.set, eye, width, height));
    }

    /// Adds samples for about `budget`, up to `most` in all, and says how many there are.
    pub fn expose(&mut self, budget: Duration, most: u32) -> Result<u32, String> {
        let film = self.film.as_mut().ok_or("nothing is being looked at")?;
        let started = Instant::now();
        let pixels = f64::from(film.width) * f64::from(film.height);
        while film.samples < most {
            let ms = self.ms_per_sample_pixel * pixels;
            let left = SUBMIT_FOR.min(budget.saturating_sub(started.elapsed())).as_secs_f64() * 1000.0;
            let some = if ms > 0.0 { (left / ms) as u32 } else { 1 };
            let some = some.clamp(1, most - film.samples);
            let from = Instant::now();
            film.add(&self.card, some)?;
            self.ms_per_sample_pixel = from.elapsed().as_secs_f64() * 1000.0 / (pixels * f64::from(some));
            if started.elapsed() >= budget {
                break;
            }
        }
        Ok(film.samples)
    }

    /// The picture so far, denoised: sRGB with an opaque alpha, rows from the top.
    pub fn clean_picture(&self, denoiser: &mut Denoiser, quality: Quality) -> Result<Vec<u8>, String> {
        let film = self.film.as_ref().ok_or("nothing is being looked at")?;
        let mut layers: Vec<Vec4> = self.card.read(&film.sums)?;
        let share = 1.0 / film.samples.max(1) as f32;
        layers.iter_mut().flatten().for_each(|v| *v *= share);
        let clean = denoiser.clean(&layers, quality, film.width as usize, film.height as usize)?;
        let mut shown = vec![255u8; clean.len() * 4];
        let run = clean.len().div_ceil(8).max(1);
        let rows = shown.chunks_mut(run * 4).zip(clean.chunks(run)).zip((0..).step_by(run));
        std::thread::scope(|threads| {
            for ((to, from), first) in rows {
                threads.spawn(move || {
                    for ((o, q), number) in to.chunks_exact_mut(4).zip(from).zip(first..) {
                        let c = scene::pbr_neutral(Vec3::new(q[0], q[1], q[2]));
                        o[..3].copy_from_slice(&scene::srgb_pixel(c, number));
                    }
                });
            }
        });
        Ok(shown)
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

impl Set {
    fn of(photo: &Photo, card: &Card) -> Result<Set, String> {
        let bounds = Bounds::of(&photo.bodies).ok_or("the part has no triangles to photograph")?;
        let floor = scene::stage(photo.scene, &bounds, photo.view).floor;
        let mut surfaces = vec![floor];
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
        let most = card.device.limits().max_storage_buffer_binding_size;
        if std::mem::size_of_val(&triangles[..]) as u64 > most as u64 {
            return Err(format!("{} triangles are more than {} takes at once", triangles.len(), card.name));
        }
        Ok(Set {
            bounds,
            scene: photo.scene,
            nodes: card.storage(bytemuck::cast_slice(&nodes)),
            triangles: card.storage(bytemuck::cast_slice(&triangles)),
            normals: card.storage(bytemuck::cast_slice(&normals)),
            materials: card.storage(bytemuck::cast_slice(&materials)),
            tables: card.storage(bytemuck::cast_slice(&tables)),
            beads_from,
            flats_from,
            bounces: scene::max_path_length(&surfaces) as u32,
        })
    }
}

impl Film {
    fn new(card: &Card, set: &Set, eye: Eye, width: u32, height: u32) -> Film {
        let bounds = &set.bounds;
        let stage = scene::stage(set.scene, bounds, eye.view());
        let mut sky = Sky { texels: vec![0.0; 3], strength: 0.0, facing: Vec3::X, ambient: 0.0 };
        let quads: Vec<[Vec4; 4]> = stage.lights.iter().filter_map(|l| lit(l, bounds, &mut sky)).collect();

        let forward = Vec3::from(eye.direction).normalize();
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward);
        let half = (eye.fovy_deg.to_radians() / 2.0).tan();
        let backdrop = stage.backdrop;
        let none = [0.0; 4];
        let params = Params {
            eye: Vec3::from(eye.position).extend(0.0).into(),
            forward: forward.extend(0.0).into(),
            right: (right * half * width as f32 / height as f32).extend(0.0).into(),
            up: (up * half).extend(0.0).into(),
            centre_radius: bounds.centre().extend(bounds.radius()).into(),
            floor: backdrop.map_or([bounds.lo.z, 0.0, 1.0, 0.0], |b| [bounds.lo.z, b.floor_thins, b.floor_gone, 1.0]),
            backdrop_top_reach: backdrop.map_or(none, |b| b.top.extend(b.reach).into()),
            backdrop_floor_ambient: backdrop.map_or([0.0, 0.0, 0.0, sky.ambient], |b| b.floor.extend(sky.ambient).into()),
            surroundings: [sky.facing.x, sky.facing.y, sky.strength, bounds.radius() * LIFT],
            width_height_first_samples: [width, height, 0, 0],
            lights_bounces: [quads.len() as u32, set.bounces, set.beads_from, set.flats_from],
        };

        use wgpu::BufferUsages as Use;
        let pixels = u64::from(width) * u64::from(height);
        let uniform = card.empty(std::mem::size_of::<Params>() as u64, Use::UNIFORM | Use::COPY_DST);
        let sums = card.empty(pixels * 16 * 3, Use::STORAGE | Use::COPY_SRC);
        let quads = card.storage(bytemuck::cast_slice(&quads));
        let texels = card.storage(bytemuck::cast_slice(&sky.texels));
        let trace = card.bind(
            &card.trace,
            &[
                (0, &uniform),
                (1, &set.nodes),
                (2, &set.triangles),
                (3, &set.normals),
                (4, &set.materials),
                (5, &quads),
                (6, &texels),
                (7, &sums),
                (8, &set.tables),
            ],
        );
        Film { eye, width, height, params, uniform, sums, trace, samples: 0 }
    }

    fn add(&mut self, card: &Card, samples: u32) -> Result<(), String> {
        self.params.width_height_first_samples = [self.width, self.height, self.samples, samples];
        card.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&self.params));
        let mut work = card.device.create_command_encoder(&Default::default());
        let mut pass = work.begin_compute_pass(&Default::default());
        pass.set_pipeline(&card.trace);
        pass.set_bind_group(0, &self.trace, &[]);
        pass.dispatch_workgroups(self.width.div_ceil(8), self.height.div_ceil(8), 1);
        drop(pass);
        card.queue.submit([work.finish()]);
        card.finish()?;
        self.samples += samples;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::naga;

    /// A photo falls back to the processor when this renderer dies, so a shader that does not build shows nowhere else.
    #[test]
    fn the_shader_builds_and_shares_the_tables_sizes() {
        let text = include_str!("trace.wgsl");
        let module = naga::front::wgsl::parse_str(text).unwrap_or_else(|e| panic!("{}", e.emit_to_string(text)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(text)));
        for (name, value) in [
            ("ROWS", format!("{}u", layers::LINES * layers::STEPS)),
            ("ROWS_A_LINE", format!("{:?}", layers::STEPS as f32)),
            ("LEVELS", format!("{}u", layers::LEVELS)),
            ("PIXELS_A_ROW", format!("{:?}", layers::PIXELS_A_ROW)),
            ("OUTLINES", format!("{:?}", flats::OUTLINES as f32)),
            ("LIES_FLAT", format!("{:?}", layers::LIES_FLAT)),
            ("LINE_WIDE", format!("{:?}", layers::LINE_WIDE_MM)),
            ("GLOSS_STEPS", format!("{}u", gloss::STEPS)),
        ] {
            assert!(text.contains(&format!("const {name} = {value};")), "{name} is {value} in Rust");
        }
    }

    #[test]
    fn a_needle_is_measured_from_its_blunt_end_and_keeps_its_way_round() {
        let corners = [Vec3::ZERO, Vec3::new(50.0, 0.1, 0.0), Vec3::new(50.0, -0.1, 0.0)];
        let [a, b, c] = from_the_widest_corner([0, 1, 2], |i| corners[i as usize]);
        assert_ne!(a, 0, "the point is the one corner to avoid");
        assert_eq!((b, c), ((a + 1) % 3, (a + 2) % 3), "turned, not flipped");
    }
}
