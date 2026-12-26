//! A [`Photo`] traced on the graphics card: Metal, Vulkan or DirectX 12, whichever this machine has.
//! The surfaces, lights and camera are [`scene`]'s, as OSPRay's are; only the tracer differs.

use crate::denoise::{Denoiser, Quality};
use crate::scene;
use crate::world::{Params, Vec4, World};
use crate::{Eye, Photo};
use bytemuck::Pod;
use glam::Vec3;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;

/// From this many samples the denoiser leaves nothing a longer wait would improve.
pub const SETTLED_SAMPLES: u32 = 128;
/// One submission's length: past about two seconds an operating system resets the card.
const SUBMIT_FOR: Duration = Duration::from_millis(30);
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
    world: World,
    nodes: wgpu::Buffer,
    triangles: wgpu::Buffer,
    normals: wgpu::Buffer,
    materials: wgpu::Buffer,
    quads: wgpu::Buffer,
    sky: wgpu::Buffer,
    tables: wgpu::Buffer,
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
        let eye = scene::above_floor(eye, &self.set.world.bounds);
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

impl Set {
    fn of(photo: &Photo, card: &Card) -> Result<Set, String> {
        let world = World::of(photo)?;
        let most = card.device.limits().max_storage_buffer_binding_size;
        let [nodes, triangles, normals, materials, quads, sky, tables] = world.parts().1;
        if triangles.len() as u64 > most as u64 {
            return Err(format!("{} triangles are more than {} takes at once", world.triangles.len(), card.name));
        }
        let [nodes, triangles, normals, materials, quads, sky, tables] =
            [nodes, triangles, normals, materials, quads, sky, tables].map(|bytes| card.storage(bytes));
        Ok(Set { world, nodes, triangles, normals, materials, quads, sky, tables })
    }
}

impl Film {
    fn new(card: &Card, set: &Set, eye: Eye, width: u32, height: u32) -> Film {
        let params = set.world.seen_from(eye, width, height);
        use wgpu::BufferUsages as Use;
        let pixels = u64::from(width) * u64::from(height);
        let uniform = card.empty(std::mem::size_of::<Params>() as u64, Use::UNIFORM | Use::COPY_DST);
        let sums = card.empty(pixels * 16 * 3, Use::STORAGE | Use::COPY_SRC);
        let trace = card.bind(
            &card.trace,
            &[
                (0, &uniform),
                (1, &set.nodes),
                (2, &set.triangles),
                (3, &set.normals),
                (4, &set.materials),
                (5, &set.quads),
                (6, &set.sky),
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
    use crate::{flats, gloss, layers};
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
}
