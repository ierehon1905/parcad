//! Which pieces of one body could be nearest a piece of another at a pose,
//! read off their meshes, so that the kernel is asked about those alone.
//!
//! A mesh lies within its stray of the face it draws, so a distance between
//! two meshes is within both strays of the exact one: every piece further
//! than the nearest by twice that is ruled out, and what is left is measured
//! exactly. A ring's face against a holder of 600 took 41 ms on the kernel at
//! each pose, and nearly all of it was faces that could not be the nearest.

use super::triangles::triangle_distance;
use super::Box3;
use glam::{DAffine3, DVec3};

/// How far a curved face's mesh is taken to lie from the face, mm: several
/// times the worst measured on a mesh asked for 0.01 mm (0.0166, see
/// docs/DEV_GOTCHAS.md), because too much costs a few more faces and too little
/// would leave out the nearest.
pub(super) const STRAY_MM: f64 = 0.05;

/// What two readings of one distance, posed two ways, may differ by, mm.
const ROUNDING_MM: f64 = 1e-6;

/// Triangles in a leaf.
const LEAF: usize = 4;

/// Triangles in a tree of boxes, each with the piece it belongs to.
pub(super) struct Skin {
    triangles: Vec<([DVec3; 3], usize)>,
    /// The root first; empty for no triangles.
    nodes: Vec<Node>,
}

struct Node {
    around: Box3,
    holds: Holds,
    /// The piece all its triangles belong to, when it is one.
    piece: Option<usize>,
}

#[derive(Clone, Copy)]
enum Holds {
    Triangles { from: usize, to: usize },
    Nodes([usize; 2]),
}

/// What the meshes say about a piece against its targets at one pose.
pub(super) struct Nearby {
    /// No target is nearer than this.
    pub at_least_mm: f64,
    /// The targets that could be the nearest, in order.
    pub pieces: Vec<usize>,
    /// Every target left out is further than this.
    pub others_beyond_mm: f64,
}

impl Skin {
    pub fn of(triangles: impl Iterator<Item = ([DVec3; 3], usize)>) -> Self {
        let mut triangles: Vec<_> = triangles.collect();
        let mut nodes = Vec::with_capacity(triangles.len());
        if !triangles.is_empty() {
            let all = triangles.len();
            build(&mut triangles, 0, all, &mut nodes);
        }
        Self { triangles, nodes }
    }

    /// The pieces of this skin, among `targets` in order, that could be the
    /// nearest to `moving` once `pose` has put it in this skin's own frame,
    /// each distance read within `stray` of the exact one. `None` when nothing
    /// here belongs to a target.
    pub fn nearby(&self, moving: &Skin, pose: DAffine3, targets: &[usize], stray: f64) -> Option<Nearby> {
        if self.nodes.is_empty() || moving.nodes.is_empty() {
            return None;
        }
        let mut search = Search {
            fixed: self,
            moving,
            pose,
            targets,
            posed: vec![None; moving.nodes.len()],
            least: f64::INFINITY,
        };
        search.nearest(0, 0);
        let least = search.least;
        if !least.is_finite() {
            return None;
        }
        let stray = stray + ROUNDING_MM;
        let mut within = vec![false; targets.len()];
        search.collect(0, 0, least + 2.0 * stray, &mut within);
        let pieces = targets.iter().zip(&within).filter(|(_, within)| **within).map(|(piece, _)| *piece).collect();
        Some(Nearby { at_least_mm: least - stray, pieces, others_beyond_mm: least + stray })
    }
}

/// The node over `triangles[from..to]`, and everything under it, pushed onto `nodes`.
fn build(triangles: &mut [([DVec3; 3], usize)], from: usize, to: usize, nodes: &mut Vec<Node>) -> usize {
    let own = &mut triangles[from..to];
    let around = Box3::of(own.iter().flat_map(|(points, _)| *points));
    let first = own[0].1;
    let piece = own.iter().all(|(_, piece)| *piece == first).then_some(first);
    let at = nodes.len();
    nodes.push(Node { around, holds: Holds::Triangles { from, to }, piece });
    if own.len() > LEAF {
        let size = around.hi - around.lo;
        let axis = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b])).expect("three axes");
        let middle = own.len() / 2;
        let along = |([a, b, c], _): &([DVec3; 3], usize)| a[axis] + b[axis] + c[axis];
        own.select_nth_unstable_by(middle, |a, b| along(a).total_cmp(&along(b)));
        let left = build(triangles, from, from + middle, nodes);
        let right = build(triangles, from + middle, to, nodes);
        nodes[at].holds = Holds::Nodes([left, right]);
    }
    at
}

struct Search<'a> {
    fixed: &'a Skin,
    moving: &'a Skin,
    pose: DAffine3,
    targets: &'a [usize],
    /// The moving skin's boxes at the pose, as they are come to.
    posed: Vec<Option<Box3>>,
    least: f64,
}

impl Search<'_> {
    /// How near two nodes' boxes come: never more than their triangles do.
    fn apart(&mut self, moving: usize, fixed: usize) -> f64 {
        let posed = *self.posed[moving].get_or_insert_with(|| self.moving.nodes[moving].around.posed(self.pose));
        posed.distance(&self.fixed.nodes[fixed].around)
    }

    /// The pairs of nodes under a pair, the larger of the two opened;
    /// `None` when both are leaves.
    fn opened(&self, moving: usize, fixed: usize) -> Option<[(usize, usize); 2]> {
        let (a, b) = (&self.moving.nodes[moving], &self.fixed.nodes[fixed]);
        let larger = |a: &Node, b: &Node| (a.around.hi - a.around.lo).length_squared() >= (b.around.hi - b.around.lo).length_squared();
        match (a.holds, b.holds) {
            (Holds::Triangles { .. }, Holds::Triangles { .. }) => None,
            (Holds::Nodes([left, right]), Holds::Nodes(_)) if larger(a, b) => Some([(left, fixed), (right, fixed)]),
            (_, Holds::Nodes([left, right])) => Some([(moving, left), (moving, right)]),
            (Holds::Nodes([left, right]), _) => Some([(left, fixed), (right, fixed)]),
        }
    }

    /// The pairs of triangles two leaves hold, the moving ones at the pose,
    /// with where the fixed one's piece stands among the targets.
    fn pairs(&self, moving: usize, fixed: usize, mut read: impl FnMut([DVec3; 3], [DVec3; 3], usize)) {
        let (Holds::Triangles { from, to }, Holds::Triangles { from: from_b, to: to_b }) =
            (self.moving.nodes[moving].holds, self.fixed.nodes[fixed].holds)
        else {
            unreachable!("only leaves hold triangles")
        };
        for (points, piece) in &self.fixed.triangles[from_b..to_b] {
            let Ok(target) = self.targets.binary_search(piece) else {
                continue;
            };
            for (own, _) in &self.moving.triangles[from..to] {
                read(own.map(|p| self.pose.transform_point3(p)), *points, target);
            }
        }
    }

    fn nearest(&mut self, moving: usize, fixed: usize) {
        let Some(mut under) = self.opened(moving, fixed) else {
            let mut least = self.least;
            self.pairs(moving, fixed, |a, b, _| least = least.min(triangle_distance(a, b).0));
            self.least = least;
            return;
        };
        let mut apart = under.map(|(a, b)| self.apart(a, b));
        if apart[1] < apart[0] {
            under.swap(0, 1);
            apart.swap(0, 1);
        }
        for ((a, b), apart) in under.into_iter().zip(apart) {
            if apart < self.least {
                self.nearest(a, b);
            }
        }
    }

    /// Marks in `within` every target with a triangle no further than `reach`.
    fn collect(&mut self, moving: usize, fixed: usize, reach: f64, within: &mut [bool]) {
        let already = |piece: usize| self.targets.binary_search(&piece).map_or(true, |target| within[target]);
        if self.fixed.nodes[fixed].piece.is_some_and(already) {
            return;
        }
        let Some(under) = self.opened(moving, fixed) else {
            self.pairs(moving, fixed, |a, b, target| {
                if !within[target] && triangle_distance(a, b).0 <= reach {
                    within[target] = true;
                }
            });
            return;
        };
        for (a, b) in under {
            if self.apart(a, b) <= reach {
                self.collect(a, b, reach, within);
            }
        }
    }
}
