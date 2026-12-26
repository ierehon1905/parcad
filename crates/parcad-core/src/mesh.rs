//! The triangle mesh the kernel hands back, and what is measured off it.

use anyhow::Result;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use serde::{Deserialize, Serialize};
use std::io::Write;

/// A triangle mesh in document space (millimetres).
pub struct Tessellation {
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<[usize; 3]>,
    /// The furthest any triangle sits from the true surface, in mm. This is
    /// the scale of the mesher's error, and the reason measurements taken
    /// from this mesh are approximate.
    pub resolution_mm: f64,
}

/// Summary of a tessellation, cheap enough to hand to an agent on every call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshStats {
    pub vertices: usize,
    pub triangles: usize,
    pub resolution_mm: f64,
    /// Whether every edge is shared by exactly two triangles. A watertight mesh
    /// is a printable mesh; a false here is a real defect, not a nicety.
    pub watertight: bool,
    /// Edges shared by some number of triangles other than two.
    pub non_manifold_edges: usize,
    /// Free-standing pieces of surface. A part is one; five is five bars that
    /// happen to be drawn together, which every other number here is blind
    /// to — `examples/extrusion-2020.js` shipped that way.
    #[serde(default = "one")]
    pub bodies: usize,
    /// Closed surfaces lying inside an odd number of others: a `shell()`'s
    /// cavity, or a void a cut sealed. Counted apart from bodies so a hollow
    /// part is still one; a ball caged in that cavity is a body again.
    #[serde(default)]
    pub voids: usize,
}

/// One free-standing piece of a mesh: a closed outer surface, with the
/// cavities directly inside it, which belong to it and are not pieces.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Every vertex on its outer surface, as indices into the mesh.
    pub vertices: Vec<usize>,
    /// What it encloses, its cavities taken out. Meaningful on a watertight
    /// mesh, whose triangles wind as the solid's faces do.
    pub volume_mm3: f64,
}

/// Shells times triangles from which asking each shell what it lies in is spread over threads: about a millisecond of it.
const WORTH_THREADS: usize = 1 << 20;

fn one() -> usize {
    1
}

/// The cube of side `tolerance` a point falls in, which is what a weld merges.
fn cell(v: &[f32; 3], tolerance: f64) -> [i64; 3] {
    let inv = 1.0 / tolerance;
    v.map(|c| (c as f64 * inv).round() as i64)
}

/// A closed shell of a mesh that faces the wrong way; see
/// [`Tessellation::inward_shells`].
#[derive(Debug, Clone, PartialEq)]
pub struct InwardShell {
    /// The volume it encloses, signed by the way its triangles wind.
    pub volume_mm3: f64,
    /// How many other shells it lies inside: 0 for a body, 1 for its void.
    pub depth: usize,
    pub triangles: usize,
}

/// What the part stands on: the surface lying in its lowest plane.
///
/// A printed part rests on this face, and no other number describes it. The
/// plate stand whose pegs were placed on the underside plane measured a
/// plausible 45 mm tall, was watertight, and stood on eighteen stubs of
/// 130 mm² each where one 26 000 mm² slab was meant; this is the line that
/// says so without a picture. See docs/PERCEPTION.md §6.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BedContact {
    /// Height of the lowest plane, in mm.
    pub z_mm: f64,
    /// Surface lying flat in that plane, in mm².
    pub area_mm2: f64,
    /// Separate connected regions of it: one for a slab, one per foot for a
    /// stool, eighteen for the stubs above.
    pub patches: usize,
    /// `area_mm2` over the footprint the bounding box suggests, so the number
    /// reads without knowing the part's size: a slab is near 1, stubs are near 0.
    pub footprint_fraction: f64,
    /// How far above the plane a vertex may sit and still count, in mm: the
    /// mesh's own resolution, because a dual-contoured plane is only that flat.
    pub tolerance_mm: f64,
}

impl Tessellation {
    /// Measure what the part stands on. `None` only for an empty mesh.
    ///
    /// A triangle counts when all three corners lie within the mesh's
    /// resolution of the lowest vertex. Patches are joined through vertices
    /// at the same position, so an unwelded mesh is fine.
    pub fn bed_contact(&self) -> Option<BedContact> {
        let z_min = self
            .vertices
            .iter()
            .map(|v| v[2])
            .fold(f32::INFINITY, f32::min);
        if !z_min.is_finite() {
            return None;
        }
        let tolerance = (self.resolution_mm as f32).max(1e-3);
        let flat = |i: usize| self.vertices[i][2] - z_min <= tolerance;

        let mut area = 0.0f64;
        let mut floor: Vec<[usize; 3]> = Vec::new();
        for t in &self.triangles {
            if !(flat(t[0]) && flat(t[1]) && flat(t[2])) {
                continue;
            }
            let (a, b, c) = (self.vertices[t[0]], self.vertices[t[1]], self.vertices[t[2]]);
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            area += 0.5 * ((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]) as f64).sqrt();
            floor.push(*t);
        }
        let patches = self.shells(floor.iter()).len();

        let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for v in &self.vertices {
            for k in 0..2 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        let footprint = ((hi[0] - lo[0]) as f64) * ((hi[1] - lo[1]) as f64);
        Some(BedContact {
            z_mm: z_min as f64,
            area_mm2: area,
            patches,
            footprint_fraction: if footprint > 0.0 { area / footprint } else { 0.0 },
            tolerance_mm: tolerance as f64,
        })
    }

    /// Merge vertices that occupy the same point.
    ///
    /// Needed before the watertightness check on anything meshed face-by-face,
    /// which is how every B-rep mesher works: each face is triangulated on its
    /// own, so two faces meeting at an edge each emit their own copy of the
    /// vertices along it. The surface has no gap, but the *index* graph does,
    /// and an unwelded check reports a solid part as riddled with holes.
    ///
    /// `tolerance` should sit below anything the modelling cares about and well
    /// above float noise; [`Self::welded`] picks it.
    pub fn weld(&self, tolerance: f64) -> Tessellation {
        self.weld_and_note(tolerance).0
    }

    /// [`Self::weld`] at a micron, or finer where a micron merges points of one surface that are only close:
    /// docs/DEV_GOTCHAS.md, "A mesh refused on a sound solid".
    pub fn welded(&self) -> Tessellation {
        const WELD_MM: f64 = 1e-3;
        // The mesher's two copies of a corner on an edge are the same floats, or a last bit apart.
        const SAME_POINT_MM: f64 = 1e-5;
        let (coarse, merged_apart) = self.weld_and_note(WELD_MM);
        if !merged_apart || coarse.edge_check().0 {
            return coarse;
        }
        let fine = self.weld(SAME_POINT_MM);
        if fine.edge_check().0 && fine.crowds_only_along_itself(WELD_MM) { fine } else { coarse }
    }

    /// The mesh welded, and whether any two points it merged were not the very same point.
    fn weld_and_note(&self, tolerance: f64) -> (Tessellation, bool) {
        let mut map: HashMap<[i64; 3], usize> = HashMap::default();
        let mut vertices: Vec<[f32; 3]> = Vec::new();
        let mut remap = Vec::with_capacity(self.vertices.len());
        let mut merged_apart = false;

        for v in &self.vertices {
            let slot = *map.entry(cell(v, tolerance)).or_insert_with(|| {
                vertices.push(*v);
                vertices.len() - 1
            });
            merged_apart |= vertices[slot] != *v;
            remap.push(slot);
        }

        let triangles = self
            .triangles
            .iter()
            .map(|t| [remap[t[0]], remap[t[1]], remap[t[2]]])
            // A triangle whose corners collapse onto each other had zero area
            // to begin with; keeping it would only fail the edge check.
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0])
            .collect();

        let welded = Tessellation {
            vertices,
            triangles,
            resolution_mm: self.resolution_mm,
        };
        (welded, merged_apart)
    }

    /// Whether points sharing a `tolerance` cell are always joined by a path along the mesh's own edges that stays
    /// beside them: small triangles, and never two walls or two pieces that near each other across a gap.
    fn crowds_only_along_itself(&self, tolerance: f64) -> bool {
        let beside = 100.0 * tolerance;
        let near = |a: usize, b: usize| (0..3).all(|k| (self.vertices[a][k] as f64 - self.vertices[b][k] as f64).abs() <= beside);
        let mut crowds: HashMap<[i64; 3], Vec<usize>> = HashMap::default();
        for (i, v) in self.vertices.iter().enumerate() {
            crowds.entry(cell(v, tolerance)).or_default().push(i);
        }
        crowds.retain(|_, crowd| crowd.len() > 1);
        let mut short: HashMap<usize, Vec<usize>> = HashMap::default();
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                if near(a, b) {
                    short.entry(a).or_default().push(b);
                    short.entry(b).or_default().push(a);
                }
            }
        }
        crowds.values().all(|crowd| {
            let from = crowd[0];
            let mut reached = HashSet::from_iter([from]);
            let mut ahead = vec![from];
            while let Some(at) = ahead.pop() {
                ahead.extend(short.get(&at).into_iter().flatten().copied().filter(|next| near(from, *next) && reached.insert(*next)));
            }
            crowd.iter().all(|point| reached.contains(point))
        })
    }

    /// The edges that keep the mesh from being closed: how many border an odd number of triangles, a hole's rim, and
    /// the ends of each that borders four or more, where the surface meets itself along a line.
    pub fn open_and_touching(&self) -> (usize, Vec<[[f32; 3]; 2]>) {
        let uses = self.edge_uses();
        let open = uses.values().filter(|n| **n % 2 == 1).count();
        let mut touching: Vec<[[f32; 3]; 2]> =
            uses.iter().filter(|(_, n)| **n > 2 && **n % 2 == 0).map(|((a, b), _)| [self.vertices[*a], self.vertices[*b]]).collect();
        let length = |[p, q]: &[[f32; 3]; 2]| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>();
        touching.sort_by(|a, b| length(b).total_cmp(&length(a)).then_with(|| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)));
        (open, touching)
    }

    /// The triangles in `range` as a mesh of their own, carrying only the
    /// vertices they use — so its bounds, its bed contact and its footprint are
    /// this piece's and not the whole part's.
    ///
    /// Taken before welding: `weld` drops degenerate triangles, which would
    /// shift every range a caller had recorded on the unwelded buffer.
    pub fn restricted_to(&self, range: std::ops::Range<usize>) -> Tessellation {
        let mut remap: Vec<Option<usize>> = vec![None; self.vertices.len()];
        let mut vertices = Vec::new();
        let triangles = self.triangles[range]
            .iter()
            .map(|t| {
                t.map(|i| {
                    *remap[i].get_or_insert_with(|| {
                        vertices.push(self.vertices[i]);
                        vertices.len() - 1
                    })
                })
            })
            .collect();
        Tessellation {
            vertices,
            triangles,
            resolution_mm: self.resolution_mm,
        }
    }

    pub fn stats(&self) -> MeshStats {
        self.stats_and_inward_shells().0
    }

    /// [`Self::stats`] and [`Self::inward_shells`] from one pass over the
    /// shells.
    pub fn stats_and_inward_shells(&self) -> (MeshStats, Vec<InwardShell>) {
        let (watertight, non_manifold_edges) = self.edge_check();
        let shells = self.shells(self.triangles.iter());
        let depths = self.depths(&shells);
        let voids = depths.iter().filter(|&&d| d % 2 == 1).count();
        let bodies = shells.len() - voids;
        let inward = self.wrong_way(&shells, &depths);
        let stats = MeshStats {
            vertices: self.vertices.len(),
            triangles: self.triangles.len(),
            resolution_mm: self.resolution_mm,
            watertight,
            non_manifold_edges,
            bodies,
            voids,
        };
        (stats, inward)
    }

    /// The free-standing pieces, largest first: what `stats().bodies` counts,
    /// each with the vertices that bound it and the volume it holds.
    pub fn pieces(&self) -> Vec<Piece> {
        let shells = self.shells(self.triangles.iter());
        let containers = self.containers(&shells);
        let depth = |i: usize| containers[i].len();
        let mut piece_of: Vec<Option<usize>> = vec![None; shells.len()];
        let mut pieces: Vec<Piece> = Vec::new();
        for (i, shell) in shells.iter().enumerate().filter(|(i, _)| depth(*i) % 2 == 0) {
            let mut vertices: Vec<usize> = shell.iter().flatten().copied().collect();
            vertices.sort_unstable();
            vertices.dedup();
            piece_of[i] = Some(pieces.len());
            pieces.push(Piece { vertices, volume_mm3: self.enclosed(shell) });
        }
        // A cavity belongs to the innermost shell around it: the one a
        // level shallower.
        for (i, shell) in shells.iter().enumerate().filter(|(i, _)| depth(*i) % 2 == 1) {
            let owner = containers[i].iter().find(|&&j| depth(j) + 1 == depth(i)).and_then(|&j| piece_of[j]);
            if let Some(owner) = owner {
                pieces[owner].volume_mm3 += self.enclosed(shell);
            }
        }
        pieces.sort_by(|a, b| b.volume_mm3.total_cmp(&a.volume_mm3));
        pieces
    }

    /// How many other shells each shell lies inside.
    fn depths(&self, shells: &[Vec<[usize; 3]>]) -> Vec<usize> {
        self.containers(shells).iter().map(Vec::len).collect()
    }

    /// The other shells each shell lies inside.
    ///
    /// Decided by ray parity against each other shell's triangles from a
    /// point of this one. The ray runs in a direction off every axis, so a
    /// mesh of axis-aligned faces cannot have it graze an edge.
    fn containers(&self, shells: &[Vec<[usize; 3]>]) -> Vec<Vec<usize>> {
        if shells.len() <= 1 {
            return vec![Vec::new(); shells.len()];
        }
        let boxes: Vec<[[f64; 3]; 2]> = shells.iter().map(|shell| self.box_of(shell)).collect();
        let around = |i: &usize| (0..shells.len()).filter(|j| j != i && self.lies_inside(&shells[*i], &shells[*j], &boxes[*j])).collect();
        let each: Vec<usize> = (0..shells.len()).collect();
        if shells.len() * self.triangles.len() < WORTH_THREADS {
            return each.iter().map(around).collect();
        }
        crate::par::map_with(&each, || (), |_, i| around(i))
    }

    fn box_of(&self, shell: &[[usize; 3]]) -> [[f64; 3]; 2] {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &vertex in shell.iter().flatten() {
            for axis in 0..3 {
                let at = self.vertices[vertex][axis] as f64;
                lo[axis] = lo[axis].min(at);
                hi[axis] = hi[axis].max(at);
            }
        }
        [lo, hi]
    }

    /// Whether `shell` lies inside `other`, by ray parity from the first of its points that is off `other`'s surface.
    /// A point outside `other`'s box is outside `other`: a 146-body assembly spent 7 s asking its triangles that.
    fn lies_inside(&self, shell: &[[usize; 3]], other: &[[usize; 3]], [lo, hi]: &[[f64; 3]; 2]) -> bool {
        // A piece standing on another has points in the face they share, where a ray starts neither in nor out.
        const ON_SURFACE_MM: f64 = 1e-4;
        let dir = [0.3163_f64, 0.5203, 0.7933];
        let mut tried = HashSet::default();
        for vertex in shell.iter().flatten().copied().filter(|v| tried.insert(*v)) {
            let p = self.vertices[vertex];
            let origin = [p[0] as f64, p[1] as f64, p[2] as f64];
            if (0..3).any(|axis| origin[axis] < lo[axis] - ON_SURFACE_MM || origin[axis] > hi[axis] + ON_SURFACE_MM) {
                return false;
            }
            let crossings: Vec<f64> = other.iter().filter_map(|t| self.ray_meets(origin, dir, t)).collect();
            if crossings.iter().all(|at| at.abs() > ON_SURFACE_MM) {
                return crossings.iter().filter(|at| **at > 0.0).count() % 2 == 1;
            }
        }
        false
    }

    /// The volume a closed shell encloses, signed by the way its triangles
    /// wind: positive facing out.
    fn enclosed(&self, shell: &[[usize; 3]]) -> f64 {
        shell
            .iter()
            .map(|t| {
                let v = |i: usize| {
                    let p = self.vertices[t[i]];
                    [p[0] as f64, p[1] as f64, p[2] as f64]
                };
                let (a, b, c) = (v(0), v(1), v(2));
                (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
            })
            .sum()
    }

    /// The closed shells that face the wrong way, as the volume each encloses
    /// with its sign and how deep it lies: a shell inside an even number of
    /// others must enclose a positive volume, one inside an odd number (a
    /// void) a negative one. Meaningful only on a watertight mesh, whose
    /// triangles wind as the solid's faces do.
    pub fn inward_shells(&self) -> Vec<InwardShell> {
        let shells = self.shells(self.triangles.iter());
        let depths = self.depths(&shells);
        self.wrong_way(&shells, &depths)
    }

    fn wrong_way(&self, shells: &[Vec<[usize; 3]>], depths: &[usize]) -> Vec<InwardShell> {
        shells
            .iter()
            .zip(depths.iter().copied())
            .filter_map(|(shell, depth)| {
                let volume = self.enclosed(shell);
                let wrong = if depth % 2 == 0 { volume <= 0.0 } else { volume >= 0.0 };
                wrong.then_some(InwardShell { volume_mm3: volume, depth, triangles: shell.len() })
            })
            .collect()
    }

    /// Möller–Trumbore on the whole line: how far along `dir` from `origin` it meets the triangle, behind it as a negative.
    fn ray_meets(&self, origin: [f64; 3], dir: [f64; 3], t: &[usize; 3]) -> Option<f64> {
        let v = |i: usize| {
            let p = self.vertices[i];
            [p[0] as f64, p[1] as f64, p[2] as f64]
        };
        let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cross = |u: [f64; 3], w: [f64; 3]| {
            [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]]
        };
        let dot = |u: [f64; 3], w: [f64; 3]| u[0] * w[0] + u[1] * w[1] + u[2] * w[2];
        let h = cross(dir, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-12 {
            return None;
        }
        let inv = 1.0 / det;
        let s = [origin[0] - a[0], origin[1] - a[1], origin[2] - a[2]];
        let u = inv * dot(s, h);
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = cross(s, e1);
        let w = inv * dot(dir, q);
        if w < 0.0 || u + w > 1.0 {
            return None;
        }
        Some(inv * dot(e2, q))
    }

    /// Connected shells among these triangles, each as its triangles, joined
    /// through vertices at the same *position*, to a micron. Not through
    /// indices: a mesh straight from the tessellator carries duplicate
    /// vertices, and one straight from the kernel carries a copy per face, so
    /// an index-joined count splits a single floor along every seam it did
    /// not weld.
    fn shells<'a>(&self, triangles: impl Iterator<Item = &'a [usize; 3]>) -> Vec<Vec<[usize; 3]>> {
        fn root(parent: &mut Vec<usize>, mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        let mut ids: HashMap<[i64; 3], usize> = HashMap::default();
        let mut parent: Vec<usize> = Vec::new();
        let mut id_of = |v: [f32; 3], parent: &mut Vec<usize>| {
            let key = [
                (v[0] * 1000.0).round() as i64,
                (v[1] * 1000.0).round() as i64,
                (v[2] * 1000.0).round() as i64,
            ];
            *ids.entry(key).or_insert_with(|| {
                parent.push(parent.len());
                parent.len() - 1
            })
        };
        let mut owned: Vec<([usize; 3], usize)> = Vec::new();
        for t in triangles {
            let a = id_of(self.vertices[t[0]], &mut parent);
            let b = id_of(self.vertices[t[1]], &mut parent);
            let c = id_of(self.vertices[t[2]], &mut parent);
            for (x, y) in [(a, b), (b, c)] {
                let (rx, ry) = (root(&mut parent, x), root(&mut parent, y));
                parent[rx] = ry;
            }
            owned.push((*t, a));
        }
        // In the order the mesh reaches them, so that shells of one size —
        // two feet, four pegs — come out the same way round on every run.
        let mut shell_of: HashMap<usize, usize> = HashMap::default();
        let mut shells: Vec<Vec<[usize; 3]>> = Vec::new();
        for (t, a) in owned {
            let r = root(&mut parent, a);
            let shell = *shell_of.entry(r).or_insert_with(|| {
                shells.push(Vec::new());
                shells.len() - 1
            });
            shells[shell].push(t);
        }
        shells.sort_by_key(|s| std::cmp::Reverse(s.len()));
        shells
    }

    /// Count edges that are not shared by exactly two triangles.
    fn edge_check(&self) -> (bool, usize) {
        let bad = self.edge_uses().values().filter(|&&n| n != 2).count();
        (bad == 0, bad)
    }

    /// How many triangles border each edge, by its two vertices, the lower first.
    fn edge_uses(&self) -> HashMap<(usize, usize), u32> {
        let mut uses = HashMap::default();
        for t in &self.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *uses.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        uses
    }

    /// Write a binary STL. This is the format a slicer wants.
    pub fn write_stl<W: Write>(&self, w: &mut W) -> Result<()> {
        w.write_all(&[0u8; 80])?;
        w.write_all(&(self.triangles.len() as u32).to_le_bytes())?;

        for t in &self.triangles {
            let a = self.vertices[t[0]];
            let b = self.vertices[t[1]];
            let c = self.vertices[t[2]];

            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let mut n = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len > 0.0 {
                n = [n[0] / len, n[1] / len, n[2] / len];
            }

            for v in [n, a, b, c] {
                for component in v {
                    w.write_all(&component.to_le_bytes())?;
                }
            }
            w.write_all(&[0u8; 2])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube from `lo` to `hi`, its triangles wound outward, or inward.
    fn cube(lo: f32, hi: f32, outward: bool, into: &mut Tessellation) {
        block([lo; 3], [hi; 3], outward, into);
    }

    /// A block from corner `lo` to corner `hi`, listed from `lo`; wound outward, or inward, when `lo` is under `hi` on every axis.
    fn block(lo: [f32; 3], hi: [f32; 3], outward: bool, into: &mut Tessellation) {
        let base = into.vertices.len();
        for i in 0..8 {
            into.vertices.push([
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ]);
        }
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        for [a, b, c, d] in quads {
            for mut t in [[a, b, c], [a, c, d]] {
                if !outward {
                    t.swap(1, 2);
                }
                into.triangles.push(t.map(|k| base + k));
            }
        }
    }

    fn mesh(parts: &[(f32, f32, bool)]) -> Tessellation {
        let mut t = Tessellation { vertices: Vec::new(), triangles: Vec::new(), resolution_mm: 0.01 };
        for &(lo, hi, outward) in parts {
            cube(lo, hi, outward, &mut t);
        }
        t
    }

    /// Two blocks meeting along the vertical line at the origin, `apart` mm short of it.
    fn corner_to_corner(apart: f32) -> Tessellation {
        let mut t = Tessellation { vertices: Vec::new(), triangles: Vec::new(), resolution_mm: 0.01 };
        block([-10.0, -10.0, 0.0], [0.0, 0.0, 10.0], true, &mut t);
        block([apart, apart, 0.0], [10.0, 10.0, 10.0], true, &mut t);
        t
    }

    #[test]
    fn pieces_that_meet_along_a_line_never_weld_closed() {
        // Under a micron apart, a finer weld would close each block and call the touch a gap.
        for apart in [0.0, 1e-4] {
            let welded = corner_to_corner(apart).welded();
            assert!(!welded.stats().watertight, "{apart} mm apart");
            let (open, touching) = welded.open_and_touching();
            assert_eq!((open, touching.len()), (0, 1));
            assert!(touching[0].iter().all(|p| p[0].abs() < 1e-3 && p[1].abs() < 1e-3), "{touching:?}");
        }
        assert!(corner_to_corner(0.1).welded().stats().watertight);
    }

    /// A closed cone ending in six points a few microns apart, two of them, not neighbours, 0.6 µm from each other.
    #[test]
    fn points_of_one_surface_closer_than_a_micron_stay_apart_where_merging_them_opens_it() {
        let crowd = [[2e-3, 0.0], [0.0, 3e-4], [-2e-3, 2e-3], [-4e-3, 0.0], [-2e-3, -2e-3], [0.0, -3e-4]];
        let rim = (0..6).map(|k| (k as f32 * std::f32::consts::TAU / 6.0).sin_cos()).map(|(s, c)| [10.0 * c, 10.0 * s, 0.0]);
        let vertices = rim.chain(crowd.map(|[x, y]| [x, y, 5.0])).chain([[0.0, 0.0, -5.0]]).collect();
        let mut cone = Tessellation { vertices, triangles: Vec::new(), resolution_mm: 0.01 };
        for k in 0..6 {
            let next = (k + 1) % 6;
            cone.triangles.extend([[k, next, 6 + next], [k, 6 + next, 6 + k], [next, k, 12]]);
        }
        cone.triangles.extend((1..5).map(|k| [6, 6 + k, 7 + k]));
        assert!(cone.stats().watertight, "closed as drawn");
        assert!(!cone.weld(1e-3).stats().watertight, "and opened by a micron's weld");
        assert!(cone.welded().stats().watertight);
    }

    #[test]
    fn a_shell_faces_out_unless_it_is_a_void_and_a_void_faces_in() {
        assert!(mesh(&[(0.0, 10.0, true)]).inward_shells().is_empty());
        assert!(mesh(&[(0.0, 10.0, true), (3.0, 6.0, false)]).inward_shells().is_empty());
        // A body standing in another body's cavity faces out again.
        assert!(mesh(&[(0.0, 10.0, true), (2.0, 8.0, false), (4.0, 6.0, true)]).inward_shells().is_empty());

        let inside_out = mesh(&[(0.0, 10.0, false)]).inward_shells();
        assert_eq!(inside_out.len(), 1);
        assert!((inside_out[0].volume_mm3 + 1000.0).abs() < 1e-6 && inside_out[0].depth == 0, "{inside_out:?}");

        let void_turned = mesh(&[(0.0, 10.0, true), (3.0, 6.0, true)]).inward_shells();
        assert_eq!(void_turned.len(), 1);
        assert!((void_turned[0].volume_mm3 - 27.0).abs() < 1e-6 && void_turned[0].depth == 1, "{void_turned:?}");
    }

    /// A block standing on a post, as a split leaves them: the post's first
    /// point lies in the block's underside, and a ray from there leaves the
    /// block once. They are two bodies and no void.
    #[test]
    fn a_piece_standing_on_another_is_not_a_void_in_it() {
        let mut stacked = Tessellation { vertices: Vec::new(), triangles: Vec::new(), resolution_mm: 0.01 };
        block([0.0, 0.0, 0.0], [10.0, 10.0, 10.0], true, &mut stacked);
        // Listed from its top, so wound with the flag turned.
        block([3.0, 3.0, 0.0], [5.0, 5.0, -4.0], false, &mut stacked);
        let stats = stacked.stats();
        assert_eq!((stats.bodies, stats.voids), (2, 0));
        assert!(stacked.inward_shells().is_empty());
        assert_eq!(stacked.pieces().len(), 2);
    }

    /// Pieces of one size are listed in the order the mesh holds them. They
    /// came out of a hash map, so two builds of one part listed its feet
    /// either way round.
    #[test]
    fn equal_pieces_are_listed_in_mesh_order() {
        // Multiples of 6, so every volume is 216 to the last bit.
        let feet: Vec<(f32, f32, bool)> = (0..12).map(|i| (60.0 * i as f32, 60.0 * i as f32 + 6.0, true)).collect();
        let first: Vec<usize> = mesh(&feet).pieces().iter().map(|p| p.vertices[0]).collect();
        assert_eq!(first, (0..12).map(|i| 8 * i).collect::<Vec<_>>());
    }

    /// A hollow cube is one piece holding 1000 − 216 mm³; a ball caged in
    /// its cavity is a second piece, not a second void; a cube beside it is
    /// a third.
    #[test]
    fn a_cavity_belongs_to_its_piece_and_what_it_cages_is_a_piece() {
        let hollow = mesh(&[(0.0, 10.0, true), (2.0, 8.0, false)]);
        let pieces = hollow.pieces();
        assert_eq!(pieces.len(), 1);
        assert!((pieces[0].volume_mm3 - 784.0).abs() < 1e-6, "{pieces:?}");
        assert_eq!(pieces[0].vertices.len(), 8);
        assert_eq!((hollow.stats().bodies, hollow.stats().voids), (1, 1));

        let mut caged = mesh(&[(0.0, 10.0, true), (2.0, 8.0, false), (4.0, 6.0, true)]);
        cube(20.0, 23.0, true, &mut caged);
        let volumes: Vec<f64> = caged.pieces().iter().map(|p| p.volume_mm3).collect();
        assert_eq!(volumes.len(), 3, "{volumes:?}");
        for (got, want) in volumes.iter().zip([784.0, 27.0, 8.0]) {
            assert!((got - want).abs() < 1e-6, "{volumes:?}");
        }
        assert_eq!((caged.stats().bodies, caged.stats().voids), (3, 1));
    }
}
