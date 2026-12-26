//! A [`Photo`] made into an OSPRay world, traced, denoised and tone mapped.

use crate::ospray::{self as osp, Object};
use crate::scene::{self, Backdrop, Bounds, Light, Principled};
use crate::denoise::{Denoiser, On, Quality};
use crate::edges::{divide, Corner};
use crate::layers::{self, Side};
use crate::{edges, flats, Body, Eye, Layers, Photo, Timings};
use glam::{Vec2, Vec3};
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

    let surfaces: Vec<Principled> = photo.bodies.iter().map(|b| scene::worn(b, photo.scene, radius)).collect();
    let view = photo.camera(&bounds);
    let away = (Vec3::from(view.position) - bounds.centre()).length();
    let seen_mm = 2.0 * away * (view.fovy_deg.to_radians() / 2.0).tan() / photo.height as f32;
    let mut models = Vec::new();
    for (body, surface) in photo.bodies.iter().zip(&surfaces) {
        if body.indices.is_empty() {
            continue;
        }
        if let Some(laid) = &body.layers {
            models.extend(printed(body, laid, surface, view.position.into(), seen_mm)?);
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
    let stage = scene::stage(photo.scene, &bounds, photo.looking());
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

    let camera = osp::camera("perspective")?;
    camera
        .float("aspect", photo.width as f32 / photo.height as f32)
        .float("fovy", view.fovy_deg)
        .vec3("position", view.position.into())
        .vec3("direction", view.direction.into())
        .vec3("up", Vec3::Z)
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

    // OSPRay's own denoiser is handed the smooth normals under a print's lines, and takes the lines for noise.
    let channels = osp::FB_COLOR | osp::FB_ACCUM | osp::FB_DEPTH | osp::FB_ALBEDO | osp::FB_NORMAL;
    let fb = osp::frame_buffer(photo.width, photo.height, osp::FB_RGBA32F, channels)?;
    let setup_ms = started.elapsed().as_secs_f64() * 1000.0;

    let frame = Instant::now();
    osp::render(&fb, &renderer, &camera, &world)?;
    let layers = noisy(&fb, photo, &view, seen_mm, &surfaces)?;
    let (w, h) = (photo.width as usize, photo.height as usize);
    // Fast looked the same on a smooth part at 4 samples, and left crumbs along a print's lines.
    let printed = photo.bodies.iter().any(|b| b.layers.is_some());
    let quality = if printed || photo.samples >= FINAL_SAMPLES { Quality::High } else { Quality::Fast };
    let clean = Denoiser::load(On::Cpu)?.clean(&layers, quality, w, h)?;
    let frame_ms = frame.elapsed().as_secs_f64() * 1000.0;

    let rgb = clean.iter().enumerate().flat_map(|(k, q)| scene::srgb_pixel(scene::pbr_neutral(Vec3::new(q[0], q[1], q[2])), k)).collect();
    Ok((Picture { width: photo.width, height: photo.height, rgb }, Timings { setup_ms, frame_ms, on: String::new() }))
}

/// The traced picture, its albedo and its normals, rows from the top. The normals are OSPRay's with the
/// lines of a wall drawn in, so the denoiser knows them from noise.
fn noisy(fb: &Object, photo: &Photo, view: &Eye, seen_mm: f32, surfaces: &[Principled]) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (photo.width as usize, photo.height as usize);
    let read = |channel, each| osp::pixels(fb, channel, each, photo.width, photo.height);
    let (colour, albedo, normal, depth) = (read(osp::FB_COLOR, 4)?, read(osp::FB_ALBEDO, 3)?, read(osp::FB_NORMAL, 3)?, read(osp::FB_DEPTH, 1)?);
    let walls: Vec<_> = photo
        .bodies
        .iter()
        .zip(surfaces)
        .filter_map(|(body, surface)| Some((Bounds::of(std::slice::from_ref(body))?, body.layers?, surface)))
        .map(|(bounds, laid, surface)| (bounds, laid, Beads::of_slopes(&laid, surface, seen_mm)))
        .collect();

    let (eye, ahead) = (Vec3::from(view.position), Vec3::from(view.direction).normalize());
    let right = ahead.cross(Vec3::Z).normalize();
    let half = (view.fovy_deg.to_radians() / 2.0).tan();
    let (right, up) = (right * half * w as f32 / h as f32, right.cross(ahead) * half);
    let from_top = |k: usize| (h - 1 - k / w) * w + k % w;
    let three = |of: &[f32], k: usize| Vec3::from_slice(&of[3 * from_top(k)..][..3]);
    let ray = |k: usize, (x, y): (f32, f32)| {
        let across = 2.0 * ((k % w) as f32 + x) / w as f32 - 1.0;
        let down = 2.0 * ((k / w) as f32 + y) / h as f32 - 1.0;
        (ahead + right * across - up * down).normalize()
    };
    // OSPRay's depth is of the nearest of a pixel's samples, anywhere in it: with its neighbours' it settles.
    let far = |k: usize| {
        let here = depth[from_top(k)];
        let (x, y) = (k % w, k / w);
        let near = (y.max(1) - 1..=(y + 1).min(h - 1)).flat_map(|y| (x.max(1) - 1..=(x + 1).min(w - 1)).map(move |x| y * w + x));
        let (sum, many) = near.map(|k| depth[from_top(k)]).filter(|d| (d - here).abs() < 3.0 * seen_mm).fold((0.0, 0), |(sum, many), d| (sum + d, many + 1));
        sum / many.max(1) as f32
    };
    let drawn = |k: usize| {
        let n = three(&normal, k);
        if n.length_squared() < 0.5 || !depth[from_top(k)].is_finite() {
            return n;
        }
        let (n, at) = (n.normalize(), eye + ray(k, (0.5, 0.5)) * far(k));
        let within = |b: &Bounds| at.cmpge(b.lo - seen_mm).all() && at.cmple(b.hi + seen_mm).all();
        let Some((_, laid, slopes)) = walls.iter().find(|(bounds, ..)| within(bounds)) else { return n };
        let way = Vec3::from(laid.up);
        let leans = n.dot(way);
        if leans.abs() > layers::LIES_FLAT {
            return n;
        }
        let (beads, flat) = laid.slope(leans);
        let rows = &slopes[(flat * SLOPES as f32).round() as usize].rows;
        let over = (way - n * leans).normalize_or_zero();
        let tilted = |inside| {
            let ray = ray(k, inside);
            let at = eye + ray * ((at - eye).dot(n) / ray.dot(n).min(-0.05));
            let lines = beads * (at.dot(way) - laid.bed_mm) / laid.height_mm;
            (n + over * layers::row(rows, lines).x).normalize()
        };
        [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)].map(tilted).iter().sum::<Vec3>() / 4.0
    };
    let mut out = Vec::with_capacity(3 * w * h);
    out.extend((0..w * h).map(|k| Vec3::from_slice(&colour[4 * from_top(k)..][..3]).extend(0.0).to_array()));
    out.extend((0..w * h).map(|k| three(&albedo, k).extend(0.0).to_array()));
    out.extend((0..w * h).map(|k| drawn(k).extend(0.0).to_array()));
    Ok(out)
}

/// Steps between a wall's look and a flat face's, one picture each.
const SLOPES: usize = 4;

fn model(geometry: &Object, material: &Object) -> Result<Object, String> {
    let m = osp::geometric_model(geometry)?;
    m.object("material", osp::MATERIAL, material).commit();
    Ok(m)
}

/// The body as a printer leaves it: its walls under one picture of the layers' edges, and each flat
/// face under a picture of its own lines.
fn printed(body: &Body, laid: &Layers, surface: &Principled, eye: Vec3, seen_mm: f32) -> Result<Vec<Object>, String> {
    let (flats, belongs) = flats::of(body, laid);
    let (body, from) = edges::rounded(body);
    let mut slopes: Vec<Triangles> = (0..=SLOPES).map(|_| Triangles::default()).collect();
    let changes = laid.slope_changes(SLOPES);
    let up = Vec3::from(laid.up);
    let mut lying: Vec<(Side, Triangles)> = flats.iter().map(|_| (Side::Top, Triangles::default())).collect();
    let (x, y) = laid.plane();
    for (t, designed) in body.indices.chunks_exact(3).zip(from) {
        let at = |values: &[f32], i: u32| Vec3::from_slice(&values[3 * i as usize..][..3]);
        let corners = [t[0], t[1], t[2]].map(|i| at(&body.positions, i));
        let facing = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero();
        let normals = [0, 1, 2].map(|k| seen_from(eye, corners[k], facing, at(&body.normals, t[k])));
        match belongs[designed] {
            Some(flat) => {
                let (least, size) = (flats[flat].least, flats[flat].most() - flats[flat].least);
                let place = |c: Vec3| ((Vec2::new(c.dot(x), c.dot(y)) - least) / size).to_array();
                lying[flat].0 = Side::of(facing, laid.up.into());
                lying[flat].1.add(corners, normals, corners.map(place));
            }
            None => {
                let along = up.cross(facing).normalize_or_zero();
                let whole = (0..3).map(|k| Corner { at: corners[k], normal: normals[k] }).collect();
                for piece in changes.iter().fold(vec![whole], |pieces, lean| pieces.into_iter().flat_map(|p| cut_at(p, up, *lean)).collect()) {
                    let middle = piece.iter().map(|c| c.normal.dot(up)).sum::<f32>() / piece.len() as f32;
                    let (beads, flat) = laid.slope(middle);
                    let lines = |c: Vec3| beads * (c.dot(up) - laid.bed_mm) / laid.height_mm / layers::LINES as f32;
                    let part = &mut slopes[(flat * SLOPES as f32).round() as usize];
                    for k in 1..piece.len() - 1 {
                        let three = [piece[0], piece[k], piece[k + 1]];
                        part.add(three.map(|c| c.at), three.map(|c| c.normal), three.map(|c| [c.at.dot(along), lines(c.at)]));
                    }
                }
            }
        }
    }

    let mut models = Vec::new();
    for (part, beads) in slopes.iter().zip(Beads::of_slopes(laid, surface, seen_mm)) {
        if part.positions.is_empty() {
            continue;
        }
        let tilts: Vec<_> = beads.rows.iter().map(|bead| (Vec2::new(0.0, bead.x), bead.y)).collect();
        models.push(part.model(&beads, surface, &tilts, 1)?);
    }
    let [top, under] = [Side::Top, Side::Under].map(|side| Beads::of(side, laid, surface, seen_mm));
    for (flat, (side, triangles)) in flats.iter().zip(&lying) {
        let (across, _) = laid.across_at(*side, triangles.positions[0]);
        let across = Vec2::new(across.dot(x), across.dot(y));
        let beads = if *side == Side::Top { &top } else { &under };
        let size = flat.most() - flat.least;
        let texels = (size / seen_mm.max(size.max_element() / 2048.0)).ceil().max(Vec2::ONE);
        let (width, height) = (texels.x as usize, texels.y as usize);
        let tilts: Vec<_> = (0..width * height)
            .map(|k| {
                let texel = Vec2::new((k % width) as f32, (k / width) as f32) + 0.5;
                flat.bead_at(flat.least + texel * size / texels, across, &beads.rows)
            })
            .collect();
        models.push(triangles.model(beads, surface, &tilts, width)?);
    }
    Ok(models)
}

/// The piece in two where its normals come to lean this much.
fn cut_at(piece: Vec<Corner>, up: Vec3, lean: f32) -> Vec<Vec<Corner>> {
    let past: Vec<f32> = piece.iter().map(|c| c.normal.dot(up) - lean).collect();
    if past.iter().all(|p| *p > -1e-4) || past.iter().all(|p| *p < 1e-4) {
        return vec![piece];
    }
    divide(&piece, &past).into_iter().filter(|part| part.len() >= 3).collect()
}

/// The normal, no further round than the eye sees: past that OSPRay draws a face in view black.
fn seen_from(eye: Vec3, at: Vec3, facing: Vec3, normal: Vec3) -> Vec3 {
    const LEAST: f32 = 0.15;
    let back = (eye - at).normalize_or_zero();
    let short = LEAST - normal.dot(back);
    if short <= 0.0 || facing.dot(back) <= 0.0 {
        return normal;
    }
    (normal + back * short).normalize()
}

/// One side's beads as fine as this photo can draw them, and the gloss that stands for the rest.
struct Beads {
    rows: Vec<Vec2>,
    roughness: f32,
}

impl Beads {
    fn of(side: Side, laid: &Layers, surface: &Principled, seen_mm: f32) -> Beads {
        Beads::at(&layers::table(side), laid.line_mm(side), surface, seen_mm)
    }

    /// From a wall's to a flat face's, `SLOPES` + 1 of them.
    fn of_slopes(laid: &Layers, surface: &Principled, seen_mm: f32) -> Vec<Beads> {
        let (wall, top) = (layers::table(Side::Wall), layers::table(Side::Top));
        (0..=SLOPES)
            .map(|k| {
                let flat = k as f32 / SLOPES as f32;
                let table: Vec<Vec<Vec2>> = wall.iter().zip(&top).map(|(w, t)| w.iter().zip(t).map(|(w, t)| w.lerp(*t, flat)).collect()).collect();
                let line_mm = laid.height_mm + (layers::LINE_WIDE_MM - laid.height_mm) * flat;
                Beads::at(&table, line_mm, surface, seen_mm)
            })
            .collect()
    }

    fn at(table: &[Vec<Vec2>], line_mm: f32, surface: &Principled, seen_mm: f32) -> Beads {
        let level = layers::level(seen_mm, line_mm).min((layers::LEVELS - 1) as f32 - 0.001);
        let (fine, share) = (level as usize, level.fract());
        let undrawn = layers::undrawn(table);
        let rows = (0..table[fine].len()).map(|row| table[fine][row].lerp(table[fine + 1][row / 2], share)).collect();
        Beads { rows, roughness: layers::duller(surface.roughness, undrawn[fine] * (1.0 - share) + undrawn[fine + 1] * share) }
    }
}

/// Triangles with corners of their own, so each can say where its picture lies on it.
#[derive(Default)]
struct Triangles {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    places: Vec<[f32; 2]>,
}

impl Triangles {
    fn add(&mut self, corners: [Vec3; 3], normals: [Vec3; 3], places: [[f32; 2]; 3]) {
        self.positions.extend(corners);
        self.normals.extend(normals);
        self.places.extend(places);
    }

    /// In `surface`, under a picture `width` texels wide of each point's tilt and how much of its gloss shows.
    fn model(&self, beads: &Beads, surface: &Principled, laid: &[(Vec2, f32)], width: usize) -> Result<Object, String> {
        let many = self.positions.len();
        let indices: Vec<u32> = (0..many as u32).collect();
        let mesh = osp::geometry("mesh")?;
        mesh.object("vertex.position", osp::DATA, &osp::data(&self.positions, osp::VEC3F, many, 1)?)
            .object("vertex.normal", osp::DATA, &osp::data(&self.normals, osp::VEC3F, many, 1)?)
            .object("vertex.texcoord", osp::DATA, &osp::data(&self.places, osp::VEC2F, many, 1)?)
            .object("index", osp::DATA, &osp::data(&indices, osp::VEC3UI, many / 3, 1)?)
            .commit();
        let normals: Vec<Vec3> = laid.iter().map(|(tilt, _)| tilt.extend(1.0).normalize() * 0.5 + 0.5).collect();
        let shine: Vec<f32> = laid.iter().map(|(_, shine)| surface.shine(*shine)).collect();
        let shine = shades_of(&shine, width, shine.len() / width)?;
        let material = material(&Principled { roughness: beads.roughness, ..*surface })?;
        material
            .object("map_normal", osp::TEXTURE, &picture_of(&normals, width, normals.len() / width)?)
            .object("map_specular", osp::TEXTURE, &shine)
            .object("map_sheen", osp::TEXTURE, &shine)
            .commit();
        model(&mesh, &material)
    }
}

fn picture_of(texels: &[Vec3], width: usize, height: usize) -> Result<Object, String> {
    let map = osp::texture("texture2d")?;
    map.uint("format", osp::TEXTURE_RGB32F).object("data", osp::DATA, &osp::data(texels, osp::VEC3F, width, height)?).commit();
    Ok(map)
}

fn shades_of(texels: &[f32], width: usize, height: usize) -> Result<Object, String> {
    let map = osp::texture("texture2d")?;
    map.uint("format", osp::TEXTURE_R32F).object("data", osp::DATA, &osp::data(texels, osp::FLOAT, width, height)?).commit();
    Ok(map)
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
    let map = shades_of(&opacity, TEXELS, TEXELS)?;
    let surface = material(surface)?;
    surface.object("map_opacity", osp::TEXTURE, &map).commit();
    model(&floor, &surface)
}

/// The backdrop as OSPRay's screen-filling image, a texel a row, row 0 the bottom.
fn backplate(backdrop: &Backdrop, height: u32) -> Result<Object, String> {
    let rows: Vec<Vec3> = (0..height).rev().map(|row| backdrop.tone((row as f32 + 0.5) / height as f32)).collect();
    picture_of(&rows, 1, rows.len())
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
    if s.seeps > 0.0 {
        // OSPRay's share is out of two: 2 sends all of it through.
        m.boolean("thin", true).float("backlight", 2.0 * s.seeps);
    }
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

