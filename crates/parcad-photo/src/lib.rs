//! A built part, path traced in a studio for a person to look at.
//!
//! Two renderers take the same photo: `parcad-photo-gpu`, ours, on a graphics
//! card, and `parcad-photo`, OSPRay, on the processor. Each runs in a child
//! process for the reason the kernel does: a native library or a driver that can
//! crash or spin must cost one process, never the host serving every account.
//! The host half here describes the photo ([`Photo`]), hands it over stdin to
//! the one chosen and reads the PNG back from a file the host named; where that
//! one fails, [`render`] asks the other.
//!
//! What a photo looks like is decided in [`scene`], as plain numbers, so it is
//! tested without either and the same everywhere a renderer runs.

mod bvh;
#[cfg(any(feature = "renderer", feature = "gpu-renderer"))]
pub mod denoise;
mod gloss;
#[cfg(feature = "gpu-renderer")]
pub mod gpu;
pub mod edges;
pub mod flats;
pub mod layers;
#[cfg(feature = "gpu")]
pub mod live;
pub mod scene;
#[cfg(feature = "renderer")]
pub mod trace;
#[cfg(feature = "renderer")]
mod ospray;
pub mod wire;
pub mod world;

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MAX_SIDE_PX: u32 = 2560;
pub const MAX_SAMPLES: u32 = 64;
pub const DEFAULT_SAMPLES: u32 = 4;
/// Lower, the camera stands under the floor and photographs its underside.
pub const MIN_ELEVATION_DEG: f32 = 2.0;

/// Where the part stands and how it is lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Scene {
    /// A white sweep and three soft boxes: the presentation shot.
    #[default]
    Studio,
    /// One big window to the left on a cloudy day: ribs and layers read by their light and dark sides.
    Window,
    /// Every body one matte grey: for judging the form.
    Clay,
    /// Near black, with strip lights tracing the outline.
    Dark,
    /// Sun and sky over a warm grey ground.
    Outdoor,
}

impl Scene {
    pub const ALL: [Scene; 5] = [Scene::Studio, Scene::Window, Scene::Clay, Scene::Dark, Scene::Outdoor];
}

/// What a body is made of. Plastics and anodised metal take the body's
/// colour; the bare metals have their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    #[default]
    Pla,
    SilkPla,
    Petg,
    ClearPetg,
    Tpu,
    Resin,
    AnodisedAluminium,
    MatteAnodised,
    BlackAnodised,
    BlastedAluminium,
    SatinSteel,
    Steel,
    Brass,
}

impl Material {
    pub const ALL: [Material; 13] = [
        Material::Pla,
        Material::SilkPla,
        Material::Petg,
        Material::ClearPetg,
        Material::Tpu,
        Material::Resin,
        Material::AnodisedAluminium,
        Material::MatteAnodised,
        Material::BlackAnodised,
        Material::BlastedAluminium,
        Material::SatinSteel,
        Material::Steel,
        Material::Brass,
    ];

    pub fn printed_in_lines(self) -> bool {
        matches!(self, Material::Pla | Material::SilkPla | Material::Petg | Material::ClearPetg | Material::Tpu)
    }

    pub fn takes_colour(self) -> bool {
        !matches!(
            self,
            Material::BlackAnodised | Material::BlastedAluminium | Material::SatinSteel | Material::Steel | Material::Brass
        )
    }
}

/// Where the camera looks from — degrees round from the part's front (−Y,
/// positive towards +X) and up from the bed — and the focal length of its lens
/// on a full-frame sensor. Everything is sharp: depth of field at a desk
/// part's real size blurred all of it below f/11.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub focal_length_mm: f32,
}

/// A product lens: long enough not to distort, short enough to frame a desk part.
pub const DEFAULT_FOCAL_LENGTH_MM: f32 = 75.0;

impl Default for View {
    fn default() -> Self {
        View { azimuth_deg: 35.0, elevation_deg: 22.0, focal_length_mm: DEFAULT_FOCAL_LENGTH_MM }
    }
}

/// Exactly where a camera stands, for a photo of what a window shows. Degrees
/// from the top of the frame to its bottom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Eye {
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub fovy_deg: f32,
}

impl Eye {
    /// The way round the part this eye looks from, which is what a studio turns with.
    pub fn view(&self) -> View {
        let back = -glam::Vec3::from(self.direction).normalize_or(-glam::Vec3::Y);
        View {
            azimuth_deg: back.x.atan2(-back.y).to_degrees(),
            elevation_deg: back.z.asin().to_degrees(),
            focal_length_mm: DEFAULT_FOCAL_LENGTH_MM,
        }
    }
}

/// How one body looks. Colours are linear RGB, each in [0, 1].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Finish {
    /// One of the materials this crate knows, in `colour` where it takes one.
    Preset { material: Material, colour: [f32; 3] },
    /// What the script's `.material()` says: glTF's metallic-roughness core.
    Drawn { colour: [f32; 3], roughness: f32, metalness: f32, opacity: f32, emissive: Option<[f32; 3]>, clearcoat: f32 },
}

impl Default for Finish {
    fn default() -> Self {
        Finish::Preset { material: Material::Pla, colour: [0.8, 0.33, 0.16] }
    }
}

/// One body's triangles, in millimetres, and how it looks.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub name: String,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
    pub finish: Finish,
    /// Shows the lines a printer leaves; absent for a surface as designed.
    pub layers: Option<Layers>,
}

/// How a body was laid down by a printer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layers {
    /// The unit direction it was printed up, in the part's own coordinates.
    pub up: [f32; 3],
    /// Where the bed is along `up`.
    pub bed_mm: f32,
    pub height_mm: f32,
}

#[derive(Clone, Debug)]
pub struct Photo {
    pub scene: Scene,
    pub view: View,
    /// Stands here instead of where `view` would frame the part from.
    pub eye: Option<Eye>,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub bodies: Vec<Body>,
}

/// What a finished photo cost, measured in the renderer.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Timings {
    pub setup_ms: f64,
    pub frame_ms: f64,
    /// The graphics card it was traced on; empty for the processor.
    #[serde(default)]
    pub on: String,
}

#[derive(Debug)]
pub enum PhotoError {
    /// The request itself cannot be photographed. Actionable.
    Refused(String),
    /// No renderer is installed beside this host.
    Missing(String),
    /// The renderer died or said something unintelligible.
    Crashed(String),
    TimedOut { seconds: u64 },
    /// Nobody waits for it any more.
    Stopped,
}

impl std::fmt::Display for PhotoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PhotoError::Refused(why) => write!(f, "{why}"),
            PhotoError::Missing(why) => write!(f, "{why}"),
            PhotoError::Crashed(why) => write!(f, "the photo renderer failed: {why}"),
            PhotoError::TimedOut { seconds } => write!(
                f,
                "the photo took longer than {seconds} s; ask for fewer samples or a smaller picture"
            ),
            PhotoError::Stopped => write!(f, "another photo was asked for before this one was done"),
        }
    }
}

impl std::error::Error for PhotoError {}

impl Photo {
    /// Where its camera stands: `eye`, else as far back as frames the whole part.
    pub fn camera(&self, bounds: &scene::Bounds) -> Eye {
        self.eye.map(|eye| scene::above_floor(eye, bounds)).unwrap_or_else(|| {
            let c = scene::camera(self.view, bounds, self.width as f32 / self.height as f32);
            Eye { position: c.position.into(), direction: c.direction.into(), fovy_deg: c.fovy_deg }
        })
    }

    /// The way round the part it is taken from.
    pub fn looking(&self) -> View {
        self.eye.map_or(self.view, |e| e.view())
    }

    /// Refuses what the renderer must not be asked for, naming the limit.
    pub fn check(&self) -> Result<(), PhotoError> {
        if self.width == 0 || self.height == 0 || self.width > MAX_SIDE_PX || self.height > MAX_SIDE_PX {
            return Err(PhotoError::Refused(format!(
                "a photo is 1 to {MAX_SIDE_PX} px on each side; {}×{} was asked for",
                self.width, self.height
            )));
        }
        if self.samples == 0 || self.samples > MAX_SAMPLES {
            return Err(PhotoError::Refused(format!(
                "samples are 1 to {MAX_SAMPLES} per pixel; {} was asked for",
                self.samples
            )));
        }
        if !(MIN_ELEVATION_DEG..=89.0).contains(&self.view.elevation_deg) {
            return Err(PhotoError::Refused(format!(
                "the camera's elevation is {MIN_ELEVATION_DEG}° to 89° above the bed, which is an opaque floor; {}° was asked for",
                self.view.elevation_deg
            )));
        }
        if !(12.0..=400.0).contains(&self.view.focal_length_mm) {
            return Err(PhotoError::Refused(format!(
                "the focal length is 12 to 400 mm on a full-frame sensor; {} mm was asked for",
                self.view.focal_length_mm
            )));
        }
        if self.bodies.iter().all(|b| b.indices.is_empty()) {
            return Err(PhotoError::Refused("the part has no triangles to photograph".into()));
        }
        for body in &self.bodies {
            let vertices = body.positions.len() / 3;
            if body.positions.len() % 3 != 0
                || body.normals.len() != body.positions.len()
                || body.indices.len() % 3 != 0
                || body.indices.iter().any(|&i| i as usize >= vertices)
            {
                return Err(PhotoError::Refused(format!("body '{}' has a malformed mesh", body.name)));
            }
        }
        Ok(())
    }
}

// --- the wire: a JSON header line, then each body's arrays, little-endian ---

const MAGIC: &[u8] = b"parcad-photo 1\n";

#[derive(Serialize, Deserialize)]
struct Header {
    scene: Scene,
    view: View,
    #[serde(default)]
    eye: Option<Eye>,
    width: u32,
    height: u32,
    samples: u32,
    bodies: Vec<BodyHeader>,
}

#[derive(Serialize, Deserialize)]
struct BodyHeader {
    name: String,
    vertices: usize,
    triangles: usize,
    finish: Finish,
    #[serde(default)]
    layers: Option<Layers>,
}

pub fn encode(photo: &Photo) -> Vec<u8> {
    let header = Header {
        scene: photo.scene,
        view: photo.view,
        eye: photo.eye,
        width: photo.width,
        height: photo.height,
        samples: photo.samples,
        bodies: photo
            .bodies
            .iter()
            .map(|b| BodyHeader {
                name: b.name.clone(),
                vertices: b.positions.len() / 3,
                triangles: b.indices.len() / 3,
                finish: b.finish,
                layers: b.layers,
            })
            .collect(),
    };
    let mut out = MAGIC.to_vec();
    out.extend(serde_json::to_vec(&header).expect("a header always serialises"));
    out.push(b'\n');
    for body in &photo.bodies {
        body.positions.iter().for_each(|v| out.extend(v.to_le_bytes()));
        body.normals.iter().for_each(|v| out.extend(v.to_le_bytes()));
        body.indices.iter().for_each(|v| out.extend(v.to_le_bytes()));
    }
    out
}

pub fn decode(bytes: &[u8]) -> Result<Photo, String> {
    let rest = bytes.strip_prefix(MAGIC).ok_or("not a parcad-photo request (or another version of one)")?;
    let end = rest.iter().position(|&b| b == b'\n').ok_or("the request has no header line")?;
    let header: Header = serde_json::from_slice(&rest[..end]).map_err(|e| format!("unreadable header: {e}"))?;
    let mut data = &rest[end + 1..];
    let mut take = |words: usize| -> Result<Vec<[u8; 4]>, String> {
        let bytes = words.checked_mul(4).filter(|&n| n <= data.len()).ok_or("the request ends early")?;
        let (now, later) = data.split_at(bytes);
        data = later;
        Ok(now.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect())
    };
    let mut bodies = Vec::with_capacity(header.bodies.len());
    for b in header.bodies {
        let positions = take(b.vertices * 3)?.into_iter().map(f32::from_le_bytes).collect();
        let normals = take(b.vertices * 3)?.into_iter().map(f32::from_le_bytes).collect();
        let indices = take(b.triangles * 3)?.into_iter().map(u32::from_le_bytes).collect();
        bodies.push(Body { name: b.name, positions, normals, indices, finish: b.finish, layers: b.layers });
    }
    if !data.is_empty() {
        return Err(format!("{} bytes follow the last body", data.len()));
    }
    Ok(Photo {
        scene: header.scene,
        view: header.view,
        eye: header.eye,
        width: header.width,
        height: header.height,
        samples: header.samples,
        bodies,
    })
}

// --- the host half ---

/// Set for `parcad-photo-gpu`, it takes the graphics card the system draws in software.
pub const SOFTWARE_CARD: &str = "PARCAD_PHOTO_SOFTWARE_CARD";

/// What traces a photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Processor {
    #[default]
    Gpu,
    Cpu,
}

impl Processor {
    /// The ones this build knows, the faster first: everything past here goes by this list.
    const BUILT_IN: &[Processor] = if cfg!(feature = "gpu") { &[Processor::Gpu, Processor::Cpu] } else { &[Processor::Cpu] };

    /// The ones whose renderer is on this machine.
    pub fn here() -> impl Iterator<Item = Processor> {
        Self::BUILT_IN.iter().copied().filter(|p| p.renderer().is_ok())
    }

    /// Its renderer, ready to be told what to do.
    pub fn command(self) -> Result<Command, PhotoError> {
        let mut command = parcad_child::unseen(self.renderer()?);
        if self == Processor::Cpu && Self::ONE_RENDERER {
            command.env(SOFTWARE_CARD, "1");
        }
        Ok(command)
    }

    /// Windows draws on the processor through its own graphics API, so one program is both there.
    const ONE_RENDERER: bool = cfg!(all(windows, feature = "gpu"));

    /// Its program: the file its variable names, else the one beside the running binary.
    fn renderer(self) -> Result<PathBuf, PhotoError> {
        let (variable, name) = match self {
            Processor::Cpu if !Self::ONE_RENDERER => ("PARCAD_PHOTO", "parcad-photo"),
            _ => ("PARCAD_PHOTO_GPU", "parcad-photo-gpu"),
        };
        if let Some(path) = std::env::var_os(variable) {
            let path = PathBuf::from(path);
            return if path.is_file() {
                Ok(path)
            } else {
                Err(PhotoError::Missing(format!("{variable}={} is not a file", path.display())))
            };
        }
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))));
        beside.filter(|path| path.is_file()).ok_or_else(|| {
            PhotoError::Missing(format!(
                "this ParCAD has no {name} beside it. To build one, run tools/build-photo.sh and \
                 point {variable} at the binary it names"
            ))
        })
    }
}

pub fn available() -> bool {
    Processor::here().next().is_some()
}

/// A photo taken: its PNG, what it cost and where, and what failed before that.
pub struct Taken {
    pub png: Vec<u8>,
    pub timings: Timings,
    pub on: Processor,
    /// Why the processor asked for did not take it.
    pub fell_back: Option<String>,
}

/// How long a photo may take and what it may use.
#[derive(Clone, Copy)]
pub struct Within<'a> {
    pub timeout: Duration,
    /// Caps the threads of a CPU; `None` lets it take every core.
    pub threads: Option<usize>,
    /// Set from another thread, it ends the photo as [`PhotoError::Stopped`].
    pub stop: Option<&'a AtomicBool>,
}

/// Renders `photo` in a child process: on `wanted`, else on whichever other is here.
pub fn render(photo: &Photo, wanted: Processor, within: Within) -> Result<Taken, PhotoError> {
    photo.check()?;
    let (first, rest): (Vec<_>, Vec<_>) = Processor::here().partition(|p| *p == wanted);
    let mut failed: Option<PhotoError> = None;
    let started = Instant::now();
    let mut order = first.into_iter().chain(rest).peekable();
    while let Some(on) = order.next() {
        let left = within.timeout.saturating_sub(started.elapsed());
        if failed.is_some() && left.is_zero() {
            break;
        }
        // A card that hangs leaves the processor time for the photo.
        let timeout = if on == Processor::Gpu && order.peek().is_some() { left / 2 } else { left };
        match run(on.command()?, photo, Within { timeout, ..within }) {
            Ok((png, timings)) => return Ok(Taken { png, timings, on, fell_back: failed.map(|e| e.to_string()) }),
            Err(e @ (PhotoError::Refused(_) | PhotoError::Stopped)) => return Err(e),
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    Err(match failed {
        Some(e) => e,
        None => Processor::Cpu.renderer().err().unwrap_or_else(|| PhotoError::Missing("no photo renderer is here".into())),
    })
}

fn run(mut command: Command, photo: &Photo, within: Within) -> Result<(Vec<u8>, Timings), PhotoError> {
    let out = std::env::temp_dir().join(format!("parcad-photo-{}-{}.png", std::process::id(), unique()));
    command.arg("--out").arg(&out).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    if let Some(n) = within.threads {
        for library in ["OSPRAY_NUM_THREADS", "OIDN_NUM_THREADS"] {
            command.env(library, n.max(1).to_string());
        }
    }
    let mut child = command
        .spawn()
        .map_err(|e| PhotoError::Missing(format!("could not start {}: {e}", command.get_program().display())))?;
    let request = encode(photo);
    let mut stdin = child.stdin.take().expect("stdin was piped");
    let writer = std::thread::spawn(move || stdin.write_all(&request));
    let mut stderr = child.stderr.take().expect("stderr was piped");
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => return Err(PhotoError::Crashed(format!("lost the renderer: {e}"))),
        }
        let given_up = if within.stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            Some(PhotoError::Stopped)
        } else if started.elapsed() > within.timeout {
            Some(PhotoError::TimedOut { seconds: within.timeout.as_secs() })
        } else {
            None
        };
        if let Some(why) = given_up {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&out);
            return Err(why);
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let _ = writer.join();
    let said = reader.join().unwrap_or_default();
    let result = if status.success() {
        let timings = said
            .lines()
            .rev()
            .find_map(|l| l.strip_prefix("@timings ").and_then(|j| serde_json::from_str(j).ok()))
            .unwrap_or_default();
        std::fs::read(&out)
            .map(|png| (png, timings))
            .map_err(|e| PhotoError::Crashed(format!("it wrote no picture ({e})")))
    } else {
        let last = said.lines().filter(|l| !l.starts_with('@')).last().unwrap_or("").trim();
        match last.strip_prefix("refused: ") {
            Some(why) => Err(PhotoError::Refused(why.to_string())),
            None => Err(PhotoError::Crashed(format!("{status}{}", if last.is_empty() { String::new() } else { format!(": {last}") }))),
        }
    };
    let _ = std::fs::remove_file(&out);
    result
}

fn unique() -> u64 {
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Body {
        let positions = vec![0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.];
        Body {
            name: "a".into(),
            normals: positions.iter().map(|_| 0.5).collect(),
            positions,
            indices: vec![0, 1, 2, 0, 1, 3],
            finish: Finish::Preset { material: Material::Brass, colour: [0.1, 0.2, 0.3] },
            layers: Some(Layers { up: [0.0, 0.0, -1.0], bed_mm: 4.0, height_mm: 0.2 }),
        }
    }

    fn photo() -> Photo {
        Photo { scene: Scene::Dark, view: View::default(), eye: None, width: 64, height: 32, samples: 2, bodies: vec![cube(), cube()] }
    }

    #[test]
    fn a_photo_survives_the_wire() {
        let back = decode(&encode(&photo())).unwrap();
        assert_eq!(back.scene, Scene::Dark);
        assert_eq!(back.bodies.len(), 2);
        assert_eq!(back.bodies[1].positions, cube().positions);
        assert_eq!(back.bodies[1].indices, cube().indices);
        assert_eq!(back.bodies[0].finish, Finish::Preset { material: Material::Brass, colour: [0.1, 0.2, 0.3] });
    }

    #[test]
    fn a_short_request_is_refused_not_read_past() {
        let bytes = encode(&photo());
        assert!(decode(&bytes[..bytes.len() - 1]).unwrap_err().contains("ends early"));
    }

    #[test]
    fn an_index_past_the_vertices_is_refused() {
        let mut p = photo();
        p.bodies[0].indices[2] = 99;
        assert!(p.check().unwrap_err().to_string().contains("malformed"));
    }

    #[test]
    fn a_camera_under_the_floor_is_refused() {
        let mut p = photo();
        p.view.elevation_deg = -5.0;
        assert!(p.check().unwrap_err().to_string().contains("floor"));
    }

    #[test]
    fn a_huge_picture_is_refused_with_the_limit() {
        let mut p = photo();
        p.width = 10_000;
        assert!(p.check().unwrap_err().to_string().contains("2560"));
    }

    #[cfg(unix)]
    #[test]
    fn a_photo_nobody_waits_for_ends_at_once() {
        use std::os::unix::fs::PermissionsExt;
        let slow = std::env::temp_dir().join(format!("parcad-photo-slow-{}", std::process::id()));
        std::fs::write(&slow, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
        let photo = Photo { scene: Scene::Dark, view: View::default(), eye: None, width: 64, height: 32, samples: 2, bodies: vec![cube()] };
        let stop = AtomicBool::new(false);
        let started = Instant::now();
        let ended = std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(Duration::from_millis(50));
                stop.store(true, Ordering::Relaxed);
            });
            run(Command::new(&slow), &photo, Within { timeout: Duration::from_secs(20), threads: None, stop: Some(&stop) })
        });
        let _ = std::fs::remove_file(&slow);
        assert!(matches!(ended, Err(PhotoError::Stopped)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
