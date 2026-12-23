//! A [`Photo`] made into an OSPRay world, traced, denoised and tone mapped.

use crate::ospray::{self as osp, Object};
use crate::scene::{self, Backdrop, Bounds, Light, Principled};
use crate::{Photo, Timings};
use glam::Vec3;
use std::time::Instant;

/// From this many samples a photo is a final one, denoised at the best quality.
pub const FINAL_SAMPLES: u32 = 32;

/// The finished picture, sRGB, rows from the top.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

pub fn render(photo: &Photo) -> Result<(Picture, Timings), String> {
    photo.check().map_err(|e| e.to_string())?;
    let started = Instant::now();
    let bounds = Bounds::of(&photo.bodies).ok_or("the part has no triangles to photograph")?;
    let radius = bounds.radius();
    let _device = osp::Device::start()?;

    let surfaces: Vec<Principled> = photo.bodies.iter().map(|b| scene::surface(&b.finish, photo.scene, radius)).collect();
    let mut models = Vec::new();
    for (body, surface) in photo.bodies.iter().zip(&surfaces) {
        if body.indices.is_empty() {
            continue;
        }
        let vertices = body.positions.len() / 3;
        let mesh = osp::geometry("mesh")?;
        mesh.object("vertex.position", osp::DATA, &osp::data(&body.positions, osp::VEC3F, vertices, 1)?)
            .object("vertex.normal", osp::DATA, &osp::data(&body.normals, osp::VEC3F, vertices, 1)?)
            .object("index", osp::DATA, &osp::data(&body.indices, osp::VEC3UI, body.indices.len() / 3, 1)?)
            .commit();
        models.push(model(&mesh, &material(surface)?)?);
    }
    let stage = scene::stage(photo.scene, &bounds, photo.view);
    models.push(match &stage.backdrop {
        Some(backdrop) => sweep(&stage.floor, backdrop, &bounds)?,
        None => endless_floor(&stage.floor, &bounds)?,
    });

    let group = osp::group()?;
    group.object("geometry", osp::DATA, &osp::objects(&models.iter().collect::<Vec<_>>(), osp::GEOMETRIC_MODEL)?).commit();
    let instance = osp::instance(&group)?;
    instance.commit();
    let lights = stage.lights.iter().map(light).collect::<Result<Vec<_>, _>>()?;
    let world = osp::world()?;
    world
        .object("instance", osp::DATA, &osp::objects(&[&instance], osp::INSTANCE)?)
        .object("light", osp::DATA, &osp::objects(&lights.iter().collect::<Vec<_>>(), osp::LIGHT)?)
        .commit();

    let view = scene::camera(photo.view, &bounds, photo.width as f32 / photo.height as f32);
    let camera = osp::camera("perspective")?;
    camera
        .float("aspect", photo.width as f32 / photo.height as f32)
        .float("fovy", view.fovy_deg)
        .vec3("position", view.position)
        .vec3("direction", view.direction)
        .vec3("up", view.up)
        .commit();

    let renderer = osp::renderer("pathtracer")?;
    renderer
        .int("pixelSamples", photo.samples as i32)
        .int("maxPathLength", scene::max_path_length(&surfaces))
        // One light sampled per bounce, not all: a third of the time, the same picture once denoised.
        .int("lightSamples", 1);
    if let Some(backdrop) = &stage.backdrop {
        renderer.object("map_backplate", osp::TEXTURE, &backplate(backdrop, photo.height)?);
    }
    renderer.commit();

    let denoiser = osp::image_operation("denoiser")?;
    // LOW looked the same as MEDIUM at 4 samples and is the faster on the server; a photo asked
    // for at 32 or more is a final one, worth HIGH's 4×.
    let quality = if photo.samples >= FINAL_SAMPLES { osp::DENOISER_QUALITY_HIGH } else { osp::DENOISER_QUALITY_LOW };
    denoiser.uint("quality", quality).commit();
    let fb = osp::frame_buffer(photo.width, photo.height, osp::FB_RGBA32F, osp::FB_COLOR | osp::FB_ACCUM | osp::FB_ALBEDO | osp::FB_NORMAL)?;
    fb.object("imageOperation", osp::DATA, &osp::objects(&[&denoiser], osp::IMAGE_OPERATION)?).commit();
    let setup_ms = started.elapsed().as_secs_f64() * 1000.0;

    let frame = Instant::now();
    osp::render(&fb, &renderer, &camera, &world)?;
    let linear = osp::pixels(&fb, photo.width, photo.height);
    let frame_ms = frame.elapsed().as_secs_f64() * 1000.0;

    let (w, h) = (photo.width as usize, photo.height as usize);
    let mut rgb = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let q = &linear[4 * ((h - 1 - y) * w + x)..][..3];
            let c = scene::pbr_neutral(Vec3::new(q[0], q[1], q[2]));
            let o = &mut rgb[3 * (y * w + x)..][..3];
            o[0] = scene::srgb8(c.x);
            o[1] = scene::srgb8(c.y);
            o[2] = scene::srgb8(c.z);
        }
    }
    Ok((Picture { width: photo.width, height: photo.height, rgb }, Timings { setup_ms, frame_ms }))
}

fn model(geometry: &Object, material: &Object) -> Result<Object, String> {
    let m = osp::geometric_model(geometry)?;
    m.object("material", osp::MATERIAL, material).commit();
    Ok(m)
}

fn endless_floor(surface: &Principled, bounds: &Bounds) -> Result<Object, String> {
    let floor = osp::geometry("plane")?;
    // OSPRay puts this plane at z = d (measured: −lo.z put it on the part's top face).
    floor.object("plane.coefficients", osp::DATA, &osp::data(&[0.0f32, 0.0, 1.0, bounds.lo.z], osp::VEC4F, 1, 1)?).commit();
    model(&floor, &material(surface)?)
}

/// The floor under the part, thinning into the backdrop well before the horizon.
fn sweep(surface: &Principled, backdrop: &Backdrop, bounds: &Bounds) -> Result<Object, String> {
    const TEXELS: usize = 512;
    let half = bounds.radius() * backdrop.floor_gone;
    let c = bounds.centre();
    let z = bounds.lo.z;
    let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]].map(|[x, y]| [c.x + x * half, c.y + y * half, z]);
    let floor = osp::geometry("mesh")?;
    floor
        .object("vertex.position", osp::DATA, &osp::data(&corners, osp::VEC3F, 4, 1)?)
        .object("vertex.texcoord", osp::DATA, &osp::data(&[[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], osp::VEC2F, 4, 1)?)
        .object("index", osp::DATA, &osp::data(&[[0u32, 1, 2], [0, 2, 3]], osp::VEC3UI, 2, 1)?)
        .commit();
    let from_middle = |i: usize| ((i as f32 + 0.5) / TEXELS as f32 * 2.0 - 1.0) * backdrop.floor_gone;
    let opacity: Vec<f32> =
        (0..TEXELS * TEXELS).map(|k| backdrop.floor_opacity(from_middle(k % TEXELS).hypot(from_middle(k / TEXELS)))).collect();
    let map = osp::texture("texture2d")?;
    map.uint("format", osp::TEXTURE_R32F).object("data", osp::DATA, &osp::data(&opacity, osp::FLOAT, TEXELS, TEXELS)?).commit();
    let surface = material(surface)?;
    surface.object("map_opacity", osp::TEXTURE, &map).commit();
    model(&floor, &surface)
}

/// The backdrop as OSPRay's screen-filling image, a texel a row, row 0 the bottom.
fn backplate(backdrop: &Backdrop, height: u32) -> Result<Object, String> {
    let rows: Vec<Vec3> = (0..height).rev().map(|row| backdrop.tone((row as f32 + 0.5) / height as f32)).collect();
    let map = osp::texture("texture2d")?;
    map.uint("format", osp::TEXTURE_RGB32F).object("data", osp::DATA, &osp::data(&rows, osp::VEC3F, 1, rows.len())?).commit();
    Ok(map)
}

fn material(s: &Principled) -> Result<Object, String> {
    let m = osp::material("principled")?;
    m.vec3("baseColor", s.base_colour)
        .float("metallic", s.metallic)
        .float("roughness", s.roughness)
        .float("specular", s.specular)
        .float("ior", s.ior)
        .float("sheen", s.sheen)
        .float("sheenRoughness", s.sheen_roughness)
        .float("coat", s.coat)
        .vec3("emissiveColor", s.emissive);
    if s.transmissive() {
        m.float("transmission", s.transmission)
            .vec3("transmissionColor", s.transmission_colour)
            .float("transmissionDepth", s.transmission_depth);
    }
    m.commit();
    Ok(m)
}

fn light(l: &Light) -> Result<Object, String> {
    match *l {
        Light::Quad { position, edge1, edge2, radiance } => {
            let q = osp::light("quad")?;
            q.vec3("position", position)
                .vec3("edge1", edge1)
                .vec3("edge2", edge2)
                .float("intensity", radiance)
                .boolean("visible", false)
                .commit();
            Ok(q)
        }
        Light::Ambient { intensity } => {
            let a = osp::light("ambient")?;
            // Seen by the camera, it would add to the backdrop behind it.
            a.float("intensity", intensity).boolean("visible", false).commit();
            Ok(a)
        }
        Light::SunSky { towards_sun, turbidity, intensity } => {
            let s = osp::light("sunSky")?;
            s.vec3("up", Vec3::Z)
                .vec3("direction", -towards_sun)
                .float("turbidity", turbidity)
                .float("intensity", intensity)
                .commit();
            Ok(s)
        }
        Light::Environment { kind, strength, facing } => {
            let (w, h, texels) = scene::environment(kind);
            let map = osp::texture("texture2d")?;
            map.uint("format", osp::TEXTURE_RGB32F).object("data", osp::DATA, &osp::data(&texels, osp::VEC3F, w, h)?).commit();
            let e = osp::light("hdri")?;
            e.vec3("up", Vec3::Z)
                .vec3("direction", facing)
                .object("map", osp::TEXTURE, &map)
                .float("intensity", strength)
                .boolean("visible", false)
                .commit();
            Ok(e)
        }
    }
}

/// The picture as a PNG.
pub fn png(picture: &Picture) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&picture.rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

