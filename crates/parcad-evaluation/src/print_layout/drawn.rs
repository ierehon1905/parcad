//! A piece as the build has it: its points off the mesh, its flat faces off
//! the exact solid, and which of those faces it can stand on.

use parcad_occt::protocol::{FaceRun, FaceSummary};
use parcad_occt::Success;

use super::outline::{hull, inside};
use super::Way;

/// A vertex this near the bed is on it: overhang.rs's own.
const ON_BED_MM: f64 = 0.01;
/// Less than this on the bed is a line or a point: one short stroke of a nozzle.
const FLAT_MM2: f64 = 1.0;
/// Two flat faces this alike in direction are one way up.
const ONE_WAY: f64 = 1.0 - 1e-8;

pub(super) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Faces the mesh gives one normal to this closely are flat: a float's own noise.
const ONE_NORMAL: f64 = 1.0 - 1e-6;

fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = dot(v, v).sqrt();
    v.map(|c| c / length)
}

/// A flat face of the solid: which way it faces out, and where.
struct FlatFace<'a> {
    out: [f64; 3],
    face: &'a FaceSummary,
    run: &'a FaceRun,
}

/// The bodies of one piece in the build; none named is the part in one solid.
pub(super) struct Drawn<'a> {
    s: &'a Success,
    bodies: &'a [String],
    flat: Vec<FlatFace<'a>>,
}

impl<'a> Drawn<'a> {
    pub fn of(s: &'a Success, bodies: &'a [String]) -> Self {
        let normal = |i: u32| {
            let at = 3 * i as usize;
            s.normals.get(at..at + 3).map(|n| [n[0], n[1], n[2]].map(f64::from))
        };
        let flat = |run: &'a FaceRun| {
            let face = s.faces.get(run.face as usize)?;
            if !bodies.is_empty() && !face.body.as_ref().is_some_and(|b| bodies.contains(b)) {
                return None;
            }
            let corners = s.indices.get(3 * run.start as usize..3 * (run.start + run.count) as usize)?;
            let first = normal(*corners.first()?)?;
            let out = match (face.surface.kind.as_str(), face.surface.direction) {
                // A revolved solid's planes can give their direction inwards; the mesh's normals never do.
                ("plane", Some(along)) if dot(along, first) < 0.0 => along.map(|c| 0.0 - c),
                ("plane", Some(along)) => along,
                ("cylinder" | "cone" | "sphere" | "torus", _) => return None,
                // A loft's straight side is a spline surface that happens to be flat.
                _ if corners.iter().all(|i| normal(*i).is_some_and(|n| dot(n, first) > ONE_NORMAL)) => unit(first),
                _ => return None,
            };
            Some(FlatFace { out, face, run })
        };
        Self { s, bodies, flat: s.face_runs.iter().filter_map(flat).collect() }
    }

    fn vertex(&self, i: usize) -> [f64; 3] {
        std::array::from_fn(|k| f64::from(self.s.positions[3 * i + k]))
    }

    /// The points a run of the mesh's triangles uses, each once.
    fn used(&self, start: usize, count: usize) -> Vec<[f64; 3]> {
        let all = &self.s.indices;
        let run = &all[(3 * start).min(all.len())..(3 * (start + count)).min(all.len())];
        let (Some(first), Some(last)) = (run.iter().min(), run.iter().max()) else { return Vec::new() };
        let mut seen = vec![false; (last - first) as usize + 1];
        run.iter().for_each(|i| seen[(i - first) as usize] = true);
        seen.iter().enumerate().filter(|(_, seen)| **seen).map(|(i, _)| self.vertex(*first as usize + i)).collect()
    }

    fn corners(&self, face: &FlatFace) -> Vec<[f64; 3]> {
        self.used(face.run.start as usize, face.run.count as usize)
    }

    pub fn points(&self) -> Vec<[f64; 3]> {
        if self.s.bodies.is_empty() {
            return self.used(0, self.s.indices.len() / 3);
        }
        let mine = self.s.bodies.iter().filter(|span| !span.reference && (self.bodies.is_empty() || self.bodies.contains(&span.name)));
        mine.flat_map(|span| self.used(span.triangle_start, span.triangle_count)).collect()
    }

    /// The flat faces that stand upright with `up` pointing up: where each faces, and its area.
    pub fn sides(&self, up: [f64; 3]) -> impl Iterator<Item = ([f64; 3], f64)> + '_ {
        const UPRIGHT: f64 = 1e-4;
        self.flat.iter().filter(move |flat| dot(flat.out, up).abs() < UPRIGHT).map(|flat| (flat.out, flat.face.area_mm2))
    }

    /// Whether a flat face lies on the bed, `bed` along `up`.
    pub fn lies_flat(&self, up: [f64; 3], bed: f64) -> bool {
        let on_bed = |p: [f64; 3]| dot(p, up) - bed <= ON_BED_MM;
        let lies = |flat: &&FlatFace| dot(flat.out, up) < -0.99 && on_bed(flat.face.centroid) && self.corners(flat).into_iter().all(on_bed);
        self.flat.iter().filter(lies).map(|flat| flat.face.area_mm2).sum::<f64>() >= FLAT_MM2
    }

    /// Every way up that rests it on a flat face, the largest first, but those
    /// it would topple from last. `points` are its own, `middle` its centre of mass.
    pub fn ways_up(&self, points: &[[f64; 3]], middle: [f64; 3]) -> Vec<Way> {
        // Most faces have material past them that one of these already shows; a sample of a fine mesh finds them.
        let step = points.len() / 1000 + 1;
        let far: Vec<[f64; 3]> = (0..27)
            .map(|i| [f64::from(i % 3 - 1), f64::from(i / 3 % 3 - 1), f64::from(i / 9 - 1)])
            .filter_map(|way| points.iter().step_by(step).copied().max_by(|a, b| dot(*a, way).total_cmp(&dot(*b, way))))
            .collect();
        let mut found: Vec<(Way, Vec<[f64; 3]>)> = Vec::new();
        for flat in &self.flat {
            let level = dot(flat.face.centroid, flat.out);
            let within = |p: &[f64; 3]| dot(*p, flat.out) <= level + ON_BED_MM;
            if !far.iter().all(within) || !points.iter().all(within) {
                continue;
            }
            let up = flat.out.map(|c| 0.0 - c);
            match found.iter_mut().find(|(way, _)| dot(way.up, up) > ONE_WAY) {
                Some((way, rests)) => {
                    way.area_mm2 += flat.face.area_mm2;
                    rests.extend(self.corners(flat));
                }
                None => {
                    let top = points.iter().map(|p| dot(*p, up)).fold(f64::NEG_INFINITY, f64::max);
                    found.push((Way { up, area_mm2: flat.face.area_mm2, tall_mm: top + level }, self.corners(flat)));
                }
            }
        }
        found.retain(|(way, _)| way.area_mm2 >= FLAT_MM2);
        let topples = |(way, rests): &(Way, Vec<[f64; 3]>)| {
            let turn = super::standing(way.up);
            let from_above = |p: [f64; 3]| {
                let [x, y, _] = super::times(&turn, p);
                [x, y]
            };
            !inside(&hull(rests.iter().map(|p| from_above(*p))), from_above(middle))
        };
        found.sort_by_cached_key(|one| (topples(one), std::cmp::Reverse((one.0.area_mm2 * 1e3) as u64)));
        found.into_iter().map(|(way, _)| way).collect()
    }
}
