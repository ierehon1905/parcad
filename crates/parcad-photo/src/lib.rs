//! A built part, path traced in a studio for a person to look at.
//!
//! The renderer is OSPRay, and it runs in a child process for the reason the
//! kernel does: a native library that can crash or spin must cost one process,
//! never the host serving every account. The host half here describes the
//! photo ([`Photo`]), hands it to `parcad-photo` over stdin and reads the PNG
//! back from a file the host chose; the `renderer` feature is the other half.
//!
//! What a photo looks like is decided in [`scene`], as plain numbers, so it is
//! tested without OSPRay and the same everywhere the renderer runs.

pub mod scene;
#[cfg(feature = "renderer")]
pub mod trace;
#[cfg(feature = "renderer")]
mod ospray;

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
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
    /// Every body one matte grey: for judging the form.
    Clay,
    /// Near black, with strip lights tracing the outline.
    Dark,
    /// Sun and sky over a warm grey ground.
    Outdoor,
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

    pub fn takes_colour(self) -> bool {
        !matches!(
            self,
            Material::BlackAnodised | Material::BlastedAluminium | Material::SatinSteel | Material::Steel | Material::Brass
        )
    }
}

/// Where the camera looks from — degrees round from the part's front (−Y,
/// positive towards +X) and up from the bed — and the lens: a focal length on
/// a full-frame sensor, and an f-number for depth of field, which the part
/// being real size in millimetres makes the real lens's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub focal_length_mm: f32,
    /// Absent: everything sharp.
    pub f_number: Option<f32>,
}

/// A product lens: long enough not to distort, short enough to frame a desk part.
pub const DEFAULT_FOCAL_LENGTH_MM: f32 = 75.0;

impl Default for View {
    fn default() -> Self {
        View { azimuth_deg: 35.0, elevation_deg: 22.0, focal_length_mm: DEFAULT_FOCAL_LENGTH_MM, f_number: None }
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
}

#[derive(Clone, Debug)]
pub struct Photo {
    pub scene: Scene,
    pub view: View,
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
        }
    }
}

impl std::error::Error for PhotoError {}

impl Photo {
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
        if self.view.f_number.is_some_and(|n| !(1.0..=64.0).contains(&n)) {
            return Err(PhotoError::Refused(format!(
                "the f-number is 1 to 64, or none for everything sharp; f/{} was asked for",
                self.view.f_number.unwrap_or_default()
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
}

pub fn encode(photo: &Photo) -> Vec<u8> {
    let header = Header {
        scene: photo.scene,
        view: photo.view,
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
        bodies.push(Body { name: b.name, positions, normals, indices, finish: b.finish });
    }
    if !data.is_empty() {
        return Err(format!("{} bytes follow the last body", data.len()));
    }
    Ok(Photo {
        scene: header.scene,
        view: header.view,
        width: header.width,
        height: header.height,
        samples: header.samples,
        bodies,
    })
}

// --- the host half ---

/// The renderer this host starts: `PARCAD_PHOTO`, else `parcad-photo` beside
/// the running binary.
pub fn renderer_path() -> Result<PathBuf, PhotoError> {
    if let Some(path) = std::env::var_os("PARCAD_PHOTO") {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(PhotoError::Missing(format!("PARCAD_PHOTO={} is not a file", path.display())))
        };
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(format!("parcad-photo{}", std::env::consts::EXE_SUFFIX))));
    match beside {
        Some(path) if path.is_file() => Ok(path),
        _ => Err(PhotoError::Missing(
            "this ParCAD has no photo renderer; it ships with the hosted server. To build one, \
             run tools/build-photo.sh and point PARCAD_PHOTO at the binary it names"
                .into(),
        )),
    }
}

pub fn available() -> bool {
    renderer_path().is_ok()
}

/// Renders `photo` in a child process and returns the PNG and what it cost.
/// `threads` caps the renderer's threads; `None` lets it take every core.
pub fn render(photo: &Photo, timeout: Duration, threads: Option<usize>) -> Result<(Vec<u8>, Timings), PhotoError> {
    photo.check()?;
    let renderer = renderer_path()?;
    let out = std::env::temp_dir().join(format!("parcad-photo-{}-{}.png", std::process::id(), unique()));
    let mut command = Command::new(&renderer);
    command.arg("--out").arg(&out).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    if let Some(n) = threads {
        command.env("OSPRAY_NUM_THREADS", n.max(1).to_string());
    }
    let mut child = command
        .spawn()
        .map_err(|e| PhotoError::Missing(format!("could not start {}: {e}", renderer.display())))?;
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
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&out);
                return Err(PhotoError::TimedOut { seconds: timeout.as_secs() });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(PhotoError::Crashed(format!("lost the renderer: {e}"))),
        }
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
    use std::sync::atomic::{AtomicU64, Ordering};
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
        }
    }

    fn photo() -> Photo {
        Photo { scene: Scene::Dark, view: View::default(), width: 64, height: 32, samples: 2, bodies: vec![cube(), cube()] }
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
}
