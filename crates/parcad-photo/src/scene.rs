//! What a photo looks like, as numbers: the surfaces, the stage each scene
//! puts a part on, and the camera. Every value here was tuned by eye on parts
//! from the corpus; docs/notes on the server render record which.

use crate::{Body, Finish, Material, Scene, View};
use glam::Vec3;

/// OSPRay's principled material, the parameters this crate sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Principled {
    pub base_colour: Vec3,
    pub metallic: f32,
    pub roughness: f32,
    pub specular: f32,
    /// The principled default is 1, which gives a dielectric no reflection at all.
    pub ior: f32,
    /// Scaled by `specular` too: a clear body at the plastic's 0.5 lost half its light.
    pub transmission: f32,
    pub transmission_colour: Vec3,
    pub transmission_depth: f32,
    pub sheen: f32,
    pub sheen_roughness: f32,
    pub coat: f32,
    pub emissive: Vec3,
    /// The share of its diffuse light that goes through the surface.
    pub seeps: f32,
}

impl Principled {
    /// How much of the gloss a bead that shows this much of its own leaves. A metal's gloss is its colour,
    /// so without it the foot of every line would go black.
    pub fn shine(&self, bead: f32) -> f32 {
        self.metallic + bead * (1.0 - self.metallic)
    }

    pub(crate) fn plastic(colour: Vec3, roughness: f32) -> Self {
        Principled {
            base_colour: colour,
            metallic: 0.0,
            roughness,
            specular: 0.5,
            ior: 1.5,
            transmission: 0.0,
            transmission_colour: Vec3::ONE,
            transmission_depth: 1.0,
            sheen: 0.0,
            sheen_roughness: 0.2,
            coat: 0.0,
            emissive: Vec3::ZERO,
            seeps: 0.0,
        }
    }

    /// `specular` weighs the metal's reflection too: at the plastic's 0.5 every metal came out grey.
    fn metal(colour: Vec3, roughness: f32) -> Self {
        Principled { metallic: 1.0, specular: 1.0, ..Self::plastic(colour, roughness) }
    }

    pub fn transmissive(&self) -> bool {
        self.transmission > 0.0
    }
}

/// What a body is made of, as the renderer sets it. `radius` is half the
/// part's diagonal: a clear body tints by how much of it light crosses.
pub fn surface(finish: &Finish, scene: Scene, radius: f32) -> Principled {
    if scene == Scene::Clay {
        return Principled { specular: 0.3, ..Principled::plastic(Vec3::splat(0.65), 0.7) };
    }
    match *finish {
        Finish::Preset { material, colour } => preset(material, Vec3::from(colour), radius),
        Finish::Drawn { colour, roughness, metalness, opacity, emissive, clearcoat } => {
            // glTF has no specular weight: its dielectric is ior 1.5 at full strength.
            let mut s = Principled { specular: 1.0, ..Principled::plastic(Vec3::from(colour), roughness.clamp(0.0, 1.0)) };
            s.metallic = metalness.clamp(0.0, 1.0);
            s.coat = clearcoat.clamp(0.0, 1.0);
            s.emissive = emissive.map(Vec3::from).unwrap_or(Vec3::ZERO);
            if opacity < 1.0 {
                // A see-through body is a window or a lens, not a cut-out: it refracts.
                s.transmission = (1.0 - opacity).clamp(0.0, 1.0);
                s.transmission_colour = tint(s.base_colour);
                s.transmission_depth = radius;
                s.specular = 1.0;
                s.base_colour = Vec3::ONE;
            }
            s
        }
    }
}

/// How much of the light under a printed plastic's gloss goes on into it, wanders inside and comes out in
/// its colour elsewhere: enough to warm the shade, short of wax. Tuned by eye.
const SEEPS: f32 = 0.2;

/// A line of a glossy filament, such as silk or PETG, shines more than the whole print, whose lines spread
/// the light. A line of a matt one comes out of the nozzle duller still. Tuned by eye beside a print.
fn bead_roughness(whole: f32) -> f32 {
    (whole * (0.6 + 0.6 * matt(whole))).min(1.0)
}

/// From a filament that shines, 0, to a matt one, 1.
fn matt(roughness: f32) -> f32 {
    ((roughness - 0.25) / 0.2).clamp(0.0, 1.0)
}

/// Light grazing a print catches the roughness of its lines and comes back white, whatever the plastic's
/// colour: the pale rim of every rib. Tuned by eye beside a print.
const BEAD_RIM: f32 = 0.2;
const BEAD_RIM_ROUGHNESS: f32 = 0.5;

/// More than this and a matt colour goes pale under a window.
const MATT_SPECULAR: f32 = 0.3;

/// What a body of the photo wears, with its lines drawn or without.
pub fn worn(body: &Body, scene: Scene, radius: f32) -> Principled {
    let whole = surface(&body.finish, scene, radius);
    if body.layers.is_none() || scene == Scene::Clay {
        return whole;
    }
    Principled {
        roughness: bead_roughness(whole.roughness),
        specular: whole.specular - (whole.specular - MATT_SPECULAR).max(0.0) * matt(whole.roughness),
        seeps: SEEPS,
        sheen: whole.sheen.max(BEAD_RIM),
        sheen_roughness: BEAD_RIM_ROUGHNESS,
        ..whole
    }
}

/// Whether this is a plastic a printer lays down in lines: a metal or a resin has none to show.
pub fn laid_in_lines(finish: &Finish) -> bool {
    match finish {
        Finish::Preset { material, .. } => material.printed_in_lines(),
        Finish::Drawn { metalness, .. } => *metalness < 0.5,
    }
}

/// A clear body's colour is what a thick piece of it looks like; light that
/// crosses a thin wall is tinted far less (the square root, tuned by eye: the
/// colour itself turned a blue planter black).
fn tint(colour: Vec3) -> Vec3 {
    colour.clamp(Vec3::ZERO, Vec3::ONE).powf(0.5)
}

fn preset(material: Material, colour: Vec3, radius: f32) -> Principled {
    match material {
        Material::Pla => Principled { specular: 0.6, ..Principled::plastic(colour, 0.45) },
        Material::SilkPla => Principled { metallic: 0.55, ..Principled::plastic(colour, 0.25) },
        Material::Petg => Principled { ior: 1.57, ..Principled::plastic(colour, 0.10) },
        Material::ClearPetg => Principled {
            base_colour: Vec3::ONE,
            transmission: 1.0,
            transmission_colour: tint(colour),
            transmission_depth: radius,
            ior: 1.57,
            specular: 1.0,
            ..Principled::plastic(Vec3::ONE, 0.04)
        },
        Material::Tpu => Principled { specular: 0.4, sheen: 0.4, sheen_roughness: 0.5, ..Principled::plastic(colour, 0.75) },
        Material::Resin => Principled { ior: 1.52, ..Principled::plastic(colour, 0.22) },
        Material::AnodisedAluminium => Principled::metal(colour, 0.32),
        Material::MatteAnodised => Principled::metal(colour, 0.42),
        Material::BlackAnodised => Principled::metal(Vec3::new(0.09, 0.09, 0.095), 0.38),
        Material::BlastedAluminium => Principled::metal(Vec3::new(0.80, 0.81, 0.82), 0.62),
        Material::SatinSteel => Principled::metal(Vec3::new(0.55, 0.56, 0.57), 0.36),
        Material::Steel => Principled::metal(Vec3::new(0.56, 0.57, 0.58), 0.18),
        Material::Brass => Principled::metal(Vec3::new(0.91, 0.72, 0.38), 0.22),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl Bounds {
    pub fn of(bodies: &[Body]) -> Option<Bounds> {
        let mut points = bodies.iter().flat_map(|b| b.positions.chunks_exact(3)).map(|p| Vec3::new(p[0], p[1], p[2]));
        let first = points.next()?;
        Some(points.fold(Bounds { lo: first, hi: first }, |b, p| Bounds { lo: b.lo.min(p), hi: b.hi.max(p) }))
    }

    pub fn centre(&self) -> Vec3 {
        (self.lo + self.hi) * 0.5
    }

    /// Half the diagonal, never zero: a flat part still has a size to light.
    pub fn radius(&self) -> f32 {
        ((self.hi - self.lo).length() * 0.5).max(1e-3)
    }

    fn corners(&self) -> impl Iterator<Item = Vec3> + '_ {
        (0..8).map(move |k| {
            Vec3::new(
                if k & 1 == 0 { self.lo.x } else { self.hi.x },
                if k & 2 == 0 { self.lo.y } else { self.hi.y },
                if k & 4 == 0 { self.lo.z } else { self.hi.z },
            )
        })
    }
}

/// A direction from the part, `azimuth` round from its front (−Y) towards +X,
/// `elevation` up from the bed.
pub fn from(azimuth_deg: f32, elevation_deg: f32) -> Vec3 {
    let (a, e) = (azimuth_deg.to_radians(), elevation_deg.to_radians());
    Vec3::new(a.sin() * e.cos(), -a.cos() * e.cos(), e.sin())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    /// A one-sided rectangle, lit towards `edge1 × edge2`, unseen by the camera.
    Quad { position: Vec3, edge1: Vec3, edge2: Vec3, radiance: f32 },
    Ambient { intensity: f32 },
    SunSky { towards_sun: Vec3, turbidity: f32, intensity: f32 },
    /// [`environment`], seen only in reflections, turned so its azimuth 0 is
    /// `facing`: the way from the part to the camera, level.
    Environment { kind: Surroundings, strength: f32, facing: Vec3 },
}

/// A `w × h` soft box `dist` from `target` along `dir`, facing it.
pub fn softbox(target: Vec3, dir: Vec3, dist: f32, w: f32, h: f32, radiance: f32) -> Light {
    let toward = -dir.normalize();
    let u = Vec3::Z.cross(toward).normalize();
    let v = toward.cross(u);
    let centre = target + dir.normalize() * dist;
    Light::Quad { position: centre - u * (w / 2.0) - v * (h / 2.0), edge1: u * w, edge2: v * h, radiance }
}

pub struct Stage {
    pub floor: Principled,
    /// What the floor thins into behind the part. Without one the floor is
    /// endless and meets the sky at a horizon.
    pub backdrop: Option<Backdrop>,
    pub lights: Vec<Light>,
}

/// The curve of a photographer's paper sweep, as the frame sees it: the lit
/// floor's tone, darkening towards the top edge. Fixed to the frame, so a
/// photo from any height has the falloff the default view's floor has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    pub top: Vec3,
    pub floor: Vec3,
    /// The share of the frame, from its top, over which it darkens.
    pub reach: f32,
    /// How far from the part, in its radii, the floor begins to thin into this,
    /// and where it is gone. The soft boxes stand 6 radii off and light nothing
    /// behind themselves: a floor that ran on past them went dark.
    pub floor_thins: f32,
    pub floor_gone: f32,
}

impl Backdrop {
    /// How much of the floor is there `radii` of the part away from it.
    pub fn floor_opacity(&self, radii: f32) -> f32 {
        let t = ((radii - self.floor_thins) / (self.floor_gone - self.floor_thins)).clamp(0.0, 1.0);
        1.0 - t * t * t * (t * (6.0 * t - 15.0) + 10.0)
    }

    /// Its colour `down` the frame: 0 at the top edge, 1 at the bottom.
    pub fn tone(&self, down: f32) -> Vec3 {
        let s = (down / self.reach).clamp(0.0, 1.0);
        self.top.lerp(self.floor, s * (3.0 - s * s) / 2.0)
    }
}

const STUDIO_BACKDROP: Backdrop = Backdrop {
    top: Vec3::new(0.49, 0.49, 0.496),
    floor: Vec3::new(1.0, 1.0, 1.012),
    reach: 0.47,
    floor_thins: 3.0,
    floor_gone: 7.5,
};
const WINDOW_BACKDROP: Backdrop = Backdrop {
    top: Vec3::new(0.52, 0.475, 0.44),
    floor: Vec3::new(0.60, 0.55, 0.51),
    reach: 0.8,
    floor_thins: 3.0,
    floor_gone: 7.5,
};
/// How strongly the studio's [`environment`] shines.
const STUDIO_SURROUNDINGS: f32 = 0.25;
/// How far below the horizon a part can look over the end of the studio's floor.
const PAST_THE_FLOOR_DEG: f32 = 20.0;

pub fn stage(scene: Scene, bounds: &Bounds, view: View) -> Stage {
    let facing = from(view.azimuth_deg, 0.0);
    let c = bounds.centre();
    let r = bounds.radius();
    let d = r * 6.0;
    let floor = |grey: Vec3, roughness: f32| Principled {
        specular: if roughness < 0.5 { 0.5 } else { 0.2 },
        ..Principled::plastic(grey, roughness)
    };
    match scene {
        Scene::Studio => Stage {
            floor: floor(Vec3::new(0.80, 0.80, 0.81), 0.9),
            backdrop: Some(STUDIO_BACKDROP),
            lights: vec![
                softbox(c, from(-45.0, 50.0), d, r * 5.0, r * 5.0, 5.5),
                softbox(c, from(70.0, 20.0), d, r * 6.0, r * 6.0, 1.4),
                softbox(c, from(165.0, 35.0), d, r * 4.0, r * 2.0, 4.0),
                Light::Environment { kind: Surroundings::Studio, strength: STUDIO_SURROUNDINGS, facing },
            ],
        },
        Scene::Window => Stage {
            floor: floor(Vec3::new(0.46, 0.42, 0.39), 0.95),
            backdrop: Some(WINDOW_BACKDROP),
            // Far off, so the floor is lit evenly.
            lights: vec![softbox(c, from(-80.0, 35.0), d * 2.5, r * 12.5, r * 12.5, 11.0), Light::Ambient { intensity: 0.3 }],
        },
        Scene::Clay => Stage {
            floor: floor(Vec3::splat(0.62), 1.0),
            backdrop: Some(Backdrop {
                top: Vec3::splat(0.28),
                floor: Vec3::splat(0.70),
                reach: 0.58,
                floor_thins: 1.5,
                floor_gone: 6.0,
            }),
            lights: vec![
                softbox(c, from(-40.0, 55.0), d, r * 7.0, r * 7.0, 3.6),
                softbox(c, from(80.0, 15.0), d, r * 7.0, r * 7.0, 0.6),
                Light::Ambient { intensity: 0.18 },
            ],
        },
        Scene::Dark => Stage {
            floor: floor(Vec3::new(0.03, 0.03, 0.035), 0.6),
            backdrop: Some(Backdrop {
                top: Vec3::new(0.010, 0.010, 0.012),
                floor: Vec3::new(0.010, 0.010, 0.012),
                reach: 1.0,
                floor_thins: 3.0,
                floor_gone: 7.5,
            }),
            lights: vec![
                softbox(c, from(-125.0, 32.0), r * 4.0, r * 0.5, r * 4.0, 40.0),
                softbox(c, from(140.0, 32.0), r * 4.0, r * 0.5, r * 4.0, 40.0),
                softbox(c, from(-35.0, 60.0), d, r * 4.0, r * 4.0, 4.5),
                Light::Environment { kind: Surroundings::Dark, strength: 0.3, facing },
            ],
        },
        Scene::Outdoor => Stage {
            floor: floor(Vec3::new(0.58, 0.55, 0.50), 0.95),
            backdrop: None,
            lights: vec![Light::SunSky { towards_sun: from(-60.0, 45.0), turbidity: 4.0, intensity: 0.045 }],
        },
    }
}

/// How many bounces a path may take: a clear body needs light to cross it.
pub fn max_path_length(surfaces: &[Principled]) -> i32 {
    if surfaces.iter().any(Principled::transmissive) {
        10
    } else if surfaces.iter().any(|s| s.seeps > 0.0) {
        7
    } else {
        4
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: Vec3,
    pub direction: Vec3,
    pub up: Vec3,
    pub fovy_deg: f32,
    /// From the camera to the box's centre.
    pub distance: f32,
}

/// The height of a full-frame sensor, which a focal length is quoted against.
const SENSOR_HEIGHT_MM: f32 = 24.0;

pub fn fovy_deg(focal_length_mm: f32) -> f32 {
    2.0 * (SENSOR_HEIGHT_MM / 2.0 / focal_length_mm).atan().to_degrees()
}
/// The share of the frame the part's box may fill, each way.
const FILL: f32 = 0.80;

/// Looks at the part's box from `view`, as close as keeps every corner inside
/// [`FILL`] of the frame, and aimed so the box's picture is centred: in
/// perspective its near corners loom, so its centre is not the picture's.
pub fn camera(view: View, bounds: &Bounds, aspect: f32) -> Camera {
    let back = from(view.azimuth_deg, view.elevation_deg);
    let right = (-back).cross(Vec3::Z).normalize();
    let up = right.cross(-back);
    let fovy = fovy_deg(view.focal_length_mm);
    let tv = (fovy.to_radians() / 2.0).tan();
    let th = tv * aspect;
    let mut aim = bounds.centre();
    let mut dist = 0.0;
    for _ in 0..4 {
        dist = bounds
            .corners()
            .map(|p| {
                let r = p - aim;
                let depth = r.dot(back);
                (depth + r.dot(right).abs() / (th * FILL)).max(depth + r.dot(up).abs() / (tv * FILL))
            })
            .fold(0.0, f32::max);
        let eye = aim + back * dist;
        let (mut lo, mut hi) = (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN));
        for p in bounds.corners() {
            let r = p - eye;
            let z = r.dot(-back);
            let at = glam::Vec2::new(r.dot(right) / (z * th), r.dot(up) / (z * tv));
            lo = lo.min(at);
            hi = hi.max(at);
        }
        let off = (lo + hi) * 0.5;
        aim += (right * off.x * th + up * off.y * tv) * dist;
    }
    Camera { position: aim + back * dist, direction: -back, up: Vec3::Z, fovy_deg: fovy, distance: dist }
}

/// What a shiny surface reflects. In a studio a flat top seen from 22° up
/// mirrors the room at 22° behind the part, so a big lit panel stands there,
/// as a product photographer's scrim does; the dark set is black but for its
/// strips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surroundings {
    Studio,
    Dark,
}

/// The surroundings as a lat/long map, azimuth 0 towards the camera. Row 0 is
/// the nadir: that is where OSPRay puts it (measured, flipped it put the
/// overhead box under the floor).
pub fn environment(kind: Surroundings) -> (usize, usize, Vec<f32>) {
    const W: usize = 512;
    const H: usize = 256;
    let mut texels = vec![0.0; W * H * 3];
    for j in 0..H {
        let elevation = (j as f32 + 0.5) * 180.0 / H as f32 - 90.0;
        for i in 0..W {
            let azimuth = (i as f32 + 0.5) * 360.0 / W as f32 - 180.0;
            let near = |centre: f32, half: f32| ((azimuth - centre + 540.0).rem_euclid(360.0) - 180.0).abs() < half;
            let between = |lo: f32, hi: f32| elevation > lo && elevation < hi;
            let e = match kind {
                Surroundings::Studio => {
                    if between(62.0, 91.0) {
                        4.0
                    } else if between(6.0, 45.0) && near(180.0, 70.0) {
                        2.6
                    } else if between(20.0, 55.0) && near(-40.0, 18.0) {
                        2.5
                    } else if between(5.0, 55.0) && (near(110.0, 5.0) || near(-110.0, 5.0)) {
                        3.0
                    } else if elevation > 0.0 {
                        0.30 + 0.40 * elevation.to_radians().sin()
                    } else if elevation > -PAST_THE_FLOOR_DEG {
                        // The camera sees the backdrop there; a steel or clear part must too,
                        // or its walls went black where the floor had been.
                        let tone = STUDIO_BACKDROP.top.lerp(STUDIO_BACKDROP.floor, -elevation / PAST_THE_FLOOR_DEG);
                        tone.x / STUDIO_SURROUNDINGS
                    } else {
                        0.12
                    }
                }
                Surroundings::Dark => {
                    if between(10.0, 50.0) && (near(125.0, 4.0) || near(-125.0, 4.0)) {
                        6.0
                    } else if between(15.0, 35.0) && near(180.0, 45.0) {
                        1.5
                    } else if between(70.0, 91.0) {
                        1.0
                    } else {
                        0.0
                    }
                }
            };
            texels[3 * (j * W + i)..3 * (j * W + i) + 3].fill(e);
        }
    }
    (W, H, texels)
}

/// `eye`, lifted to just over the floor where it was under it: down there is only the floor's back.
pub fn above_floor(eye: crate::Eye, bounds: &Bounds) -> crate::Eye {
    let [x, y, z] = eye.position;
    crate::Eye { position: [x, y, z.max(bounds.lo.z + bounds.radius() * 0.03)], ..eye }
}

/// A clear day's sky round `towards_sun` as a map like [`environment`]'s, azimuth 0 at +Y, without the
/// sun itself: Preetham's model, black below the horizon. Radiance in the units of [`SUN`].
pub fn daylight(towards_sun: Vec3, turbidity: f32) -> Vec<f32> {
    const W: usize = 512;
    const H: usize = 256;
    let sun_down = towards_sun.z.clamp(0.0, 1.0).acos();
    let t = turbidity;
    let perez = |c: [f32; 5], cos_down: f32, gamma: f32| {
        (1.0 + c[0] * (c[1] / cos_down.max(0.01)).exp()) * (1.0 + c[2] * (c[3] * gamma).exp() + c[4] * gamma.cos().powi(2))
    };
    let luminance = [0.1787 * t - 1.4630, -0.3554 * t + 0.4275, -0.0227 * t + 5.3251, 0.1206 * t - 2.5771, -0.0670 * t + 0.3703];
    let x = [-0.0193 * t - 0.2592, -0.0665 * t + 0.0008, -0.0004 * t + 0.2125, -0.0641 * t - 0.8989, -0.0033 * t + 0.0452];
    let y = [-0.0167 * t - 0.2608, -0.0950 * t + 0.0092, -0.0079 * t + 0.2102, -0.0441 * t - 1.6537, -0.0109 * t + 0.0529];
    let s = sun_down;
    let powers = Vec3::new(s * s * s, s * s, s);
    let zenith = |a: [Vec3; 3], b: [f32; 3]| {
        t * t * (a[0].dot(powers) + b[0]) + t * (a[1].dot(powers) + b[1]) + a[2].dot(powers) + b[2]
    };
    let chi = (4.0 / 9.0 - t / 120.0) * (std::f32::consts::PI - 2.0 * s);
    let zenith_luminance = (4.0453 * t - 4.9710) * chi.tan() - 0.2155 * t + 2.4192;
    let zenith_x = zenith(
        [Vec3::new(0.00166, -0.00375, 0.00209), Vec3::new(-0.02903, 0.06377, -0.03202), Vec3::new(0.11693, -0.21196, 0.06052)],
        [0.0, 0.00394, 0.25886],
    );
    let zenith_y = zenith(
        [Vec3::new(0.00275, -0.00610, 0.00317), Vec3::new(-0.04214, 0.08970, -0.04153), Vec3::new(0.15346, -0.26756, 0.06670)],
        [0.0, 0.00516, 0.26688],
    );
    let mut texels = vec![0.0; W * H * 3];
    for j in H / 2..H {
        let elevation = ((j as f32 + 0.5) / H as f32 - 0.5) * std::f32::consts::PI;
        for i in 0..W {
            let azimuth = ((i as f32 + 0.5) / W as f32 - 0.5) * std::f32::consts::TAU;
            let way = Vec3::new(-azimuth.sin() * elevation.cos(), azimuth.cos() * elevation.cos(), elevation.sin());
            let gamma = way.dot(towards_sun).clamp(-1.0, 1.0).acos();
            let at = |c: [f32; 5]| perez(c, way.z, gamma) / perez(c, 1.0, s);
            let (big_y, cx, cy) = (zenith_luminance * at(luminance), zenith_x * at(x), zenith_y * at(y));
            let (big_x, big_z) = (cx / cy * big_y, (1.0 - cx - cy) / cy * big_y);
            let rgb = [
                3.2406 * big_x - 1.5372 * big_y - 0.4986 * big_z,
                -0.9689 * big_x + 1.8758 * big_y + 0.0415 * big_z,
                0.0557 * big_x - 0.2040 * big_y + 1.0570 * big_z,
            ];
            for (to, v) in texels[3 * (j * W + i)..].iter_mut().zip(rgb) {
                *to = v.max(0.0) * SKY_SCALE;
            }
        }
    }
    texels
}

/// OSPRay's sky is watts and Preetham's candelas: one number brings them together, set against its picture.
const SKY_SCALE: f32 = 0.89;

/// The sun's face as OSPRay's sky draws it at this scene's height and haze, read off the floor it lights.
pub const SUN: Vec3 = Vec3::new(735_000.0, 486_000.0, 260_000.0);

/// Khronos PBR Neutral: a base colour keeps its hue and saturation; only what
/// nears white is compressed.
pub fn pbr_neutral(c: Vec3) -> Vec3 {
    const START: f32 = 0.8 - 0.04;
    const DESATURATION: f32 = 0.15;
    let x = c.min_element();
    let offset = if x < 0.08 { x - 6.25 * x * x } else { 0.04 };
    let c = c - Vec3::splat(offset);
    let peak = c.max_element();
    if peak < START {
        return c;
    }
    let d = 1.0 - START;
    let new_peak = 1.0 - d * d / (peak + d - START);
    let c = c * (new_peak / peak);
    let g = 1.0 - 1.0 / (DESATURATION * (peak - new_peak) + 1.0);
    c.lerp(Vec3::splat(new_peak), g)
}

/// A pixel in sRGB, nudged by less than one step before it is rounded: a backdrop's slow fade would
/// otherwise come out as bands, each channel stepping on a row of its own.
pub fn srgb_pixel(c: Vec3, number: usize) -> [u8; 3] {
    let mut noise = (number as u32).wrapping_mul(0x9e37_79b9);
    c.to_array().map(|v| {
        noise = (noise ^ (noise >> 15)).wrapping_mul(0x2c1b_3c6d);
        noise ^= noise >> 13;
        srgb8(v, (noise >> 16) as f32 / 65_536.0 - 0.5)
    })
}

fn srgb8(v: f32, nudge: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0 + nudge).round() as u8
}

/// `#rrggbb` (sRGB) as linear RGB.
pub fn linear_from_hex(hex: &str) -> Option<[f32; 3]> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let lin = |b: u8| {
        let v = b as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Some([lin(byte(0)?), lin(byte(2)?), lin(byte(4)?)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Bounds {
        Bounds { lo: Vec3::new(-22.0, -15.0, -4.0), hi: Vec3::new(82.0, 15.0, 4.0) }
    }

    #[test]
    fn every_corner_of_the_box_is_inside_the_frame() {
        let b = bounds();
        let lens = |azimuth_deg, elevation_deg, focal_length_mm| View { azimuth_deg, elevation_deg, focal_length_mm };
        for view in [View::default(), lens(-120.0, 60.0, 35.0), lens(0.0, 0.0, 200.0)] {
            let cam = camera(view, &b, 16.0 / 9.0);
            let fwd = cam.direction.normalize();
            let right = fwd.cross(Vec3::Z).normalize();
            let up = right.cross(fwd);
            let tv = (cam.fovy_deg.to_radians() / 2.0).tan();
            let mut widest: f32 = 0.0;
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for p in b.corners() {
                let r = p - cam.position;
                let z = r.dot(fwd);
                assert!(z > 0.0, "a corner is behind the camera");
                let x = r.dot(right) / z / (tv * 16.0 / 9.0);
                let y = r.dot(up) / z / tv;
                assert!(x.abs() <= FILL + 1e-3 && y.abs() <= FILL + 1e-3, "{view:?}: corner at ({x}, {y})");
                widest = widest.max(x.abs()).max(y.abs());
                lo = lo.min(x);
                hi = hi.max(x);
            }
            assert!(widest > FILL - 0.05, "{view:?}: the part fills only {widest} of the frame");
            assert!((lo + hi).abs() < 0.02, "{view:?}: the picture is off centre, {lo} to {hi}");
        }
    }

    #[test]
    fn a_focal_length_is_its_full_frame_angle() {
        assert!((fovy_deg(50.0) - 26.99).abs() < 0.01);
        assert!((fovy_deg(75.0) - 18.18).abs() < 0.01);
        let wide = camera(View { focal_length_mm: 24.0, ..View::default() }, &bounds(), 1.5);
        let long = camera(View { focal_length_mm: 200.0, ..View::default() }, &bounds(), 1.5);
        assert!(long.distance > 6.0 * wide.distance, "a long lens stands back to frame the same part");
    }

    #[test]
    fn the_studio_is_lit_overhead_and_behind_the_part() {
        let (w, h, t) = environment(Surroundings::Studio);
        let at = |row: usize, col: usize| t[3 * (row * w + col)];
        assert_eq!(at(h - 1, w / 2), 4.0, "the zenith is the soft box");
        assert!(at(0, w / 2) < 0.2, "the nadir is dark");
        let twenty_up = h / 2 + h * 20 / 180;
        assert_eq!(at(twenty_up, 0), 2.6, "behind the part, opposite the camera, is the scrim");
        assert!(at(twenty_up, w / 2) < 1.0, "behind the camera is not");
    }

    /// A floor that runs to the horizon meets the backdrop there in a line, which a
    /// camera under about 9° has in frame.
    #[test]
    fn no_horizon_is_drawn_behind_the_part() {
        const ROWS: usize = 1000;
        let b = bounds();
        for scene in [Scene::Studio, Scene::Window, Scene::Clay, Scene::Dark] {
            let backdrop = stage(scene, &b, View::default()).backdrop.expect("a sweep behind the part");
            assert_eq!(backdrop.floor_opacity(1.0), 1.0, "{scene:?}: the floor is whole under the part");
            for elevation_deg in [crate::MIN_ELEVATION_DEG, 9.0, 22.0] {
                let cam = camera(View { elevation_deg, ..View::default() }, &b, 1.6);
                let height = cam.position.z - b.lo.z;
                let level = glam::Vec2::new(b.centre().x - cam.position.x, b.centre().y - cam.position.y).length();
                let half = (cam.fovy_deg.to_radians() / 2.0).tan();
                // Down the middle of the frame: how much floor a row shows, and the backdrop behind it.
                let row = |y: usize| {
                    let down_frame = (y as f32 + 0.5) / ROWS as f32;
                    let below = elevation_deg.to_radians() - ((1.0 - 2.0 * down_frame) * half).atan();
                    let radii = if below > 0.0 { (height / below.tan() - level).abs() / b.radius() } else { f32::INFINITY };
                    (backdrop.floor_opacity(radii), backdrop.tone(down_frame))
                };
                for y in 1..ROWS {
                    let ((floor, tone), (floor_above, tone_above)) = (row(y), row(y - 1));
                    assert!((floor - floor_above).abs() < 0.1, "{scene:?} from {elevation_deg}°: the floor ends in a line at row {y}");
                    assert!((tone - tone_above).abs().max_element() < 0.005, "{scene:?}: the backdrop has a line at row {y}");
                }
            }
        }
        assert!(stage(Scene::Outdoor, &b, View::default()).backdrop.is_none(), "outdoors the horizon is real");
    }

    #[test]
    fn a_mirror_sees_the_sweep_where_the_floor_has_thinned_away() {
        let (w, h, t) = environment(Surroundings::Studio);
        let seen = |below_deg: usize| t[3 * ((h / 2 - 1 - h * below_deg / 180) * w)] * STUDIO_SURROUNDINGS;
        assert!((seen(0) - STUDIO_BACKDROP.top.x).abs() < 0.03);
        assert!((seen(18) - STUDIO_BACKDROP.floor.x).abs() < 0.06);
    }

    #[test]
    fn the_tone_map_keeps_a_mid_colour_and_never_clips() {
        let orange = Vec3::new(0.6, 0.2, 0.05);
        assert!((pbr_neutral(orange) - orange).abs().max_element() < 0.05);
        let bright = pbr_neutral(Vec3::splat(8.0));
        assert!(bright.max_element() < 1.0 && bright.max_element() > 0.95);
    }

    #[test]
    fn clay_greys_every_body_whatever_it_is_made_of() {
        let brass = Finish::Preset { material: Material::Brass, colour: [1.0, 0.0, 0.0] };
        assert_eq!(surface(&brass, Scene::Clay, 10.0).base_colour, Vec3::splat(0.65));
        assert_eq!(surface(&brass, Scene::Studio, 10.0).metallic, 1.0);
    }

    #[test]
    fn a_line_of_matt_plastic_is_matt_and_one_of_silk_shines() {
        assert!(bead_roughness(0.45) > 0.5);
        assert!(bead_roughness(0.25) < 0.2);
        assert!((0..100).all(|r| bead_roughness(r as f32 / 100.0) <= bead_roughness((r + 1) as f32 / 100.0)));
    }

    #[test]
    fn a_see_through_drawn_body_refracts() {
        let glass = Finish::Drawn { colour: [0.2, 0.4, 0.9], roughness: 0.05, metalness: 0.0, opacity: 0.3, emissive: None, clearcoat: 0.0 };
        let s = surface(&glass, Scene::Studio, 10.0);
        assert!(s.transmissive());
        assert_eq!(max_path_length(&[s]), 10);
    }

    #[test]
    fn hex_reads_as_linear() {
        let [r, g, b] = linear_from_hex("#ff8000").unwrap();
        assert_eq!(r, 1.0);
        assert!((g - 0.2159).abs() < 1e-3);
        assert_eq!(b, 0.0);
        assert!(linear_from_hex("ff8000").is_none());
    }
}
