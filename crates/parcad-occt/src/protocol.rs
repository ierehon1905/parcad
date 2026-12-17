//! The wire format between the host and the isolated kernel worker.
//!
//! Deliberately plain JSON over pipes. The worker is expected to die
//! occasionally — that is the whole point of it being a separate process — so
//! the protocol has to survive the connection simply stopping mid-sentence.

use parcad_core::graph::Doc;
use parcad_core::measure::MassProperties;
use parcad_core::mechanism::Linkage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    /// The intent graph to evaluate. Absent only for a [`Request::probe_step`]
    /// request, which measures a foreign file instead of building a part.
    pub doc: Option<Doc>,
    /// If present, read this STEP file and reply with its measured geometry
    /// instead of evaluating a document. Runs in the worker for the same
    /// reason evaluation does: a foreign export exercises OCCT's reader on
    /// input nobody vetted, and it must be allowed to die without taking the
    /// application with it.
    #[serde(default)]
    pub probe_step: Option<PathBuf>,
    /// Lay this second document against `doc` and measure the fit instead of
    /// evaluating: interference volume, and the clearance when there is none.
    #[serde(default)]
    pub fit_against: Option<Doc>,
    /// If present, resolve this selected-edge treatment instead of building the
    /// finished part. Used by the editor's source-to-viewport target preview.
    #[serde(default)]
    pub inspect_target: Option<usize>,
    /// If present, build the part and answer these questions of the exact
    /// solid instead of replying with its mesh: points, rays, a thickness
    /// sweep. Measured on the finished solid, treatments included.
    #[serde(default)]
    pub perceive: Option<Perceive>,
    /// The deflection of a mesh that is drawn or written to a file, in mm,
    /// [`SHOWN_DEFLECTION_MM`] to 1; the worker refuses any other. What each
    /// body was meshed at is reported as [`Success::deflection_mm`].
    pub deflection: f64,
    /// Whether the reply's mesh is zoomed into or written to a file
    /// ([`MeshFor::Showing`], at `deflection`), or seen whole and measured
    /// ([`MeshFor::Overview`]).
    #[serde(default, skip_serializing_if = "MeshFor::is_showing")]
    pub mesh_for: MeshFor,
    pub step_path: Option<PathBuf>,
    pub stl_path: Option<PathBuf>,
    /// Build in a cache of its own, leaving the worker's alone: a background
    /// build of another part must not age out the one being edited.
    #[serde(default)]
    pub uncached: bool,
    /// Which body pairs an evaluate measures before it replies.
    #[serde(default, skip_serializing_if = "Pairs::is_every")]
    pub pairs: Pairs,
    /// Which of them it measures exactly, bounding the rest; absent, every one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exactly: Option<Exactly>,
    /// Reply as soon as the part can be drawn: each body meshed and its faces
    /// and edges described, with the exact volume and area, the overhang, the
    /// tag extents and the pairs not held left for a later evaluate of the same
    /// build, which finishes the bodies this one meshed rather than meshing
    /// them again. The reply says so in [`Success::drawing`].
    #[serde(default, skip_serializing_if = "is_false")]
    pub drawing: bool,
    /// If present, build the part and measure its body pairs instead of
    /// replying with its mesh, for as long as this allows: the second half of
    /// an evaluate that held its pairs back ([`Pairs::Held`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_pairs: Option<FitPairs>,
}

/// The finest deflection asked of the mesher, in mm: a shown mesh's.
pub const SHOWN_DEFLECTION_MM: f64 = 0.01;

/// The coarsest an overview mesh gets, in mm. Past it the volume backstop's
/// allowance, `2 · area · deflection`, is a fifth of a thin wall's volume.
pub const MEASURING_DEFLECTION_MAX_MM: f64 = 0.05;

/// What a reply's mesh is for, which sets how fine it is made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshFor {
    /// Drawn in a window, where it is zoomed into, or written to STL or 3MF:
    /// at the request's `deflection`.
    #[default]
    Showing,
    /// Seen whole at a known size, or only measured: a reply's numbers and
    /// views, the chat viewer, a STEP export's figures. [`MeshFor::deflection`]
    /// for a body with a free-form face, the shown deflection for one of
    /// planes, cylinders, cones, spheres and tori. docs/GOTCHAS.md, "A part
    /// seen whole is meshed to its size".
    Overview,
}

impl MeshFor {
    pub fn is_showing(&self) -> bool {
        *self == MeshFor::Showing
    }

    /// The deflection a free-form body of this diagonal is meshed at, in
    /// mm, no finer than `shown`. An overview mesh is a five-thousandth of
    /// the diagonal, to the micron below, up to [`MEASURING_DEFLECTION_MAX_MM`].
    pub fn deflection(self, shown: f64, diagonal_mm: Option<f64>) -> f64 {
        match (self, diagonal_mm) {
            (MeshFor::Overview, Some(diagonal)) if diagonal.is_finite() => {
                ((diagonal / 5.0).floor() / 1000.0).clamp(shown, MEASURING_DEFLECTION_MAX_MM.max(shown))
            }
            _ => shown,
        }
    }
}

/// Why `deflection` is not one a worker meshes at, if it is not.
pub fn deflection_refused(deflection: f64) -> Option<String> {
    (!(SHOWN_DEFLECTION_MM..=1.0).contains(&deflection)).then(|| {
        format!(
            "deflection {deflection} mm is outside what the worker meshes at, {SHOWN_DEFLECTION_MM} to 1 mm; \
             the host sends {SHOWN_DEFLECTION_MM} unless it names a coarser one"
        )
    })
}

/// Which body pairs an evaluate measures before it replies. Each pair is an
/// exact distance and, where their boxes meet, a boolean: 300 of them were
/// half of opening a 25-body assembly, after its mesh was ready.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pairs {
    /// Every pair: the reply is the whole evaluation.
    #[default]
    Every,
    /// Only the pairs already measured on these very shapes; the rest are
    /// counted in [`Success::pairs_left`] for a [`Request::fit_pairs`] to
    /// measure while the mesh is on screen.
    Held,
    /// The held pairs and every other one started within this many ms of the
    /// request arriving, none after; the rest are left as [`Pairs::Held`]
    /// leaves them. A host with a deadline replies inside it, and the worker
    /// keeps what it measured for the [`Request::fit_pairs`] that follows.
    Within(u64),
}

impl Pairs {
    pub fn is_every(&self) -> bool {
        *self == Pairs::Every
    }
}

/// How long a [`Request::fit_pairs`] may measure before it replies with
/// what it has, and which pairs it need not measure at all.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FitPairs {
    /// Start no pair but the first this long after the request arrived, in
    /// ms; absent, measure them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within_ms: Option<u64>,
    /// Pairs the host already holds, measured or bounded: neither measured
    /// again, listed nor counted, so a worker that never built the part
    /// carries on from them rather than from the first pair. A bound that
    /// `exactly` now wants measured is the exception.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known: Vec<BodyFit>,
    /// See [`Request::exactly`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exactly: Option<Exactly>,
}

/// A part's body pairs, as far as a [`Request::fit_pairs`] got.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PairsFitted {
    /// Every pair settled on these shapes so far but the `known` ones, and
    /// any known bound measured here, in the order an evaluate lists them:
    /// whole only when `left` is 0 and nothing was known.
    pub between: Vec<BodyFit>,
    /// The pairs not settled yet.
    pub left: usize,
}

/// Which body pairs an evaluate measures exactly. Every other pair is
/// bounded instead, [`BodyFit::clearance_at_least_mm`]: clear by at least
/// the gap between boxes that hold each face, with neither body holding the
/// other. A pair that could touch or interfere is always measured.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Exactly {
    /// How many of the nearest clear pairs are measured, in each group a
    /// reader ranks: the pairs with a body of the part in them, the pairs of
    /// two references, and the pairs of each body in `bodies`.
    pub nearest: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<String>,
    /// Pairs measured however far apart: the ones a check reads. A pair of
    /// two bodies in `bodies` is measured too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<[String; 2]>,
}

/// How far past the figure a bound must lie to settle that its pair ranks
/// after it. A reader ranks clearances rounded to the micrometre, so two
/// under one apart can rank either way; and a bound this close to zero
/// could still be a touch.
pub const SETTLED_BY_MM: f64 = 2e-3;

impl Exactly {
    /// Every pair, measured: what [`Request::exactly`] absent asks for.
    pub fn every() -> Self {
        Self { nearest: usize::MAX, ..Self::default() }
    }

    /// For each of `fits`, whether it is a bound this wants measured: one
    /// near enough to touch, a pair it names, or one that could still be
    /// among the `nearest` clear pairs of a group it is in. A bound is never
    /// wanted for being far, so measuring more pairs only settles others.
    pub fn wanted(&self, fits: &[BodyFit], reference: &dyn Fn(&str) -> bool) -> Vec<bool> {
        let groups = |fit: &BodyFit| -> Vec<usize> {
            let references = reference(&fit.a) && reference(&fit.b);
            let bodies = self.bodies.iter().enumerate().filter(|(_, body)| **body == fit.a || **body == fit.b);
            std::iter::once(references as usize).chain(bodies.map(|(i, _)| i + 2)).collect()
        };
        let mut measured: Vec<Vec<f64>> = vec![Vec::new(); self.bodies.len() + 2];
        for fit in fits.iter().filter(|fit| fit.clearance_at_least_mm.is_none() && fit.verdict == "clear") {
            for group in groups(fit) {
                measured[group].push(fit.clearance_mm.unwrap_or(0.0));
            }
        }
        // The `nearest`-th clearance measured in each group, once there are that many.
        let last: Vec<Option<f64>> = measured
            .into_iter()
            .map(|mut clearances| match self.nearest {
                0 => Some(f64::NEG_INFINITY),
                n if clearances.len() < n => None,
                n => Some(*clearances.select_nth_unstable_by(n - 1, f64::total_cmp).1),
            })
            .collect();
        fits.iter()
            .map(|fit| {
                let Some(bound) = fit.clearance_at_least_mm else { return false };
                bound <= SETTLED_BY_MM
                    || self.names(fit)
                    || groups(fit).into_iter().any(|group| !last[group].is_some_and(|last| last < bound - SETTLED_BY_MM))
            })
            .collect()
    }

    /// The pair of `fits` to measure next: of those [`Exactly::wanted`], the
    /// nearest bound, and the first listed of equal ones.
    pub fn next(&self, fits: &[BodyFit], reference: &dyn Fn(&str) -> bool) -> Option<usize> {
        let bound = |i: usize| fits[i].clearance_at_least_mm.unwrap_or(0.0);
        let wanted = self.wanted(fits, reference);
        (0..fits.len()).filter(|&i| wanted[i]).min_by(|&i, &j| bound(i).total_cmp(&bound(j)).then(i.cmp(&j)))
    }

    fn names(&self, fit: &BodyFit) -> bool {
        self.pairs.iter().any(|[x, y]| (*x == fit.a && *y == fit.b) || (*x == fit.b && *y == fit.a))
            || (self.bodies.contains(&fit.a) && self.bodies.contains(&fit.b))
    }
}

/// What to ask of the built solid. Every answer is measured on the exact
/// B-rep — a point against its classifier, a line against its surfaces — so
/// there is no field to fall short at a corner and no treatment left out.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Perceive {
    /// Points to classify and measure the distance to the boundary from.
    #[serde(default)]
    pub points: Vec<[f64; 3]>,
    /// Lines to find every boundary crossing along.
    #[serde(default)]
    pub rays: Vec<RayLine>,
    /// Sweep the whole surface for the thinnest material.
    #[serde(default)]
    pub thickness: Option<ThicknessSpec>,
    /// Find every round hole: what a `holes` check reads.
    #[serde(default)]
    pub holes: bool,
    /// Move a body through a range and measure its clearance to the others
    /// at every pose, or how deep it reaches into one: what a `turns` or
    /// `slides` check reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motions: Vec<MotionSpec>,
    /// Move every body of a mechanism along its drive at once and measure
    /// what its `moves` and `pushes` checks read, pair by pair over the
    /// whole drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mechanism: Option<MechanismSpec>,
    /// How long the motions' pairs may take; absent, until every one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motions_within: Option<MotionsWithin>,
}

/// When a request's motion pairs stop, counted from when it reaches the
/// worker: a pair not in by `soft_ms` is left for the next request, except
/// the first one not yet in, which goes on to `hard_ms`, so every request
/// that can finish a pair finishes one. Both stop the sweep at its next
/// measurement, which is how a worker answers before its host stops it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionsWithin {
    pub soft_ms: u64,
    pub hard_ms: u64,
}

/// The motion pairs a request's time left unswept: no motion or mechanism
/// answer comes back until every pair they read is in, and the next request
/// sweeps the rest, keeping what this one swept.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionsLeft {
    /// The pairs the checks read that are in, of `of`.
    pub swept: usize,
    pub of: usize,
    /// True when this request finished no pair at all: the next one finishes
    /// one only with more time.
    pub stalled: bool,
}

/// A mechanism and the checks to measure over it: the linkage already
/// resolved, the pairs already chosen, so the kernel decides nothing about
/// what a check means.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MechanismSpec {
    pub linkage: Linkage,
    pub checks: Vec<MechanismCheck>,
}

/// One check over the drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MechanismCheck {
    /// Every pair keeps at least this far apart at every drive value.
    Moves { pairs: Vec<[String; 2]>, at_least_mm: f64 },
    /// The pair never opens wider than this, nor bites deeper, at any
    /// drive value.
    Pushes { pair: [String; 2], within_mm: f64 },
}

/// What one mechanism check measured, pass or fail: the worst pair and the
/// drive value it is worst at, every number taken at a pose the kernel put
/// the bodies in.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MechanismMeasure {
    /// For `moves`: the least clearance of any pair at any drive value;
    /// absent when a pair interferes or nothing was measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least: Option<PairClearance>,
    /// For `moves`: a clearance proven for every pair at every drive value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_above_mm: Option<f64>,
    /// The deepest any measured pose has one body reaching into the other:
    /// for `moves` the pair that hit, for `pushes` the deepest bite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest: Option<PairInterference>,
    /// For `pushes`: the widest the gap was measured at any drive value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widest_gap: Option<PairClearance>,
    /// For `pushes`: a gap proven never exceeded, and a depth proven never
    /// exceeded, over the whole drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_gap_below_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_depth_below_mm: Option<f64>,
    /// Why the sweep could not finish within its budget, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertified: Option<String>,
    /// How many exact measurements the sweep took.
    pub measurements: usize,
}

/// A clearance between two bodies at one drive value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairClearance {
    pub a: String,
    pub b: String,
    pub clearance_mm: f64,
    pub at_drive: f64,
    /// A point on `a` at that pose, then one on `b`, in the part's frame.
    pub closest_mm: [[f64; 3]; 2],
}

/// An interference between two bodies at one drive value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairInterference {
    pub a: String,
    pub b: String,
    pub depth_mm: f64,
    pub at_drive: f64,
    /// Where the bite is deepest, in the part's frame at that pose.
    pub deepest_mm: [f64; 3],
}

/// One body's motion, and what to measure along it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionSpec {
    /// The named body that moves.
    pub body: String,
    pub motion: Motion,
    /// The bodies it is measured against, by name.
    pub against: Vec<String>,
    pub reading: MotionReading,
}

/// A rigid motion with one parameter: the angle of a turn in degrees, or the
/// distance of a slide in mm. Parameter 0 is the body as drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Motion {
    /// Right-handed about the unit `axis` through `at`.
    Turn { axis: [f64; 3], at: [f64; 3], degrees: [f64; 2] },
    /// Along the unit `direction`.
    Slide { direction: [f64; 3], mm: [f64; 2] },
}

/// What a motion is measured for.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MotionReading {
    /// The body stays at least this far from every body in `against`, at
    /// every pose of the range.
    Clear { at_least_mm: f64 },
    /// The body reaches at least this far into the one body in `against`,
    /// somewhere in the range.
    Catches { deeper_than_mm: f64 },
}

impl Motion {
    /// From and to, in the motion's own unit.
    pub fn range(&self) -> [f64; 2] {
        match self {
            Motion::Turn { degrees, .. } => *degrees,
            Motion::Slide { mm, .. } => *mm,
        }
    }

    /// `°` or ` mm`, as a sentence writes the parameter.
    pub fn unit(&self) -> &'static str {
        match self {
            Motion::Turn { .. } => "°",
            Motion::Slide { .. } => " mm",
        }
    }

    /// The rigid transform at parameter `t`, row-major 4×4, taking a point of
    /// the body as drawn to where the motion puts it.
    pub fn transform(&self, t: f64) -> [f64; 16] {
        match self {
            Motion::Turn { axis: [ux, uy, uz], at: [px, py, pz], .. } => {
                let (s, c) = t.to_radians().sin_cos();
                let k = 1.0 - c;
                let r = [
                    [c + ux * ux * k, ux * uy * k - uz * s, ux * uz * k + uy * s],
                    [uy * ux * k + uz * s, c + uy * uy * k, uy * uz * k - ux * s],
                    [uz * ux * k - uy * s, uz * uy * k + ux * s, c + uz * uz * k],
                ];
                // A turn about a line through `p` is a turn about the origin
                // followed by the shift that puts `p` back where it was.
                let shift = |row: [f64; 3], p: f64| p - (row[0] * px + row[1] * py + row[2] * pz);
                [
                    r[0][0], r[0][1], r[0][2], shift(r[0], *px),
                    r[1][0], r[1][1], r[1][2], shift(r[1], *py),
                    r[2][0], r[2][1], r[2][2], shift(r[2], *pz),
                    0.0, 0.0, 0.0, 1.0,
                ]
            }
            Motion::Slide { direction: [dx, dy, dz], .. } => [
                1.0, 0.0, 0.0, dx * t,
                0.0, 1.0, 0.0, dy * t,
                0.0, 0.0, 1.0, dz * t,
                0.0, 0.0, 0.0, 1.0,
            ],
        }
    }
}

/// What a motion measured, pass or fail: enough for a reader to judge it and
/// for a viewer to draw it, with every number taken at a pose the kernel
/// actually posed the body in.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionMeasure {
    pub body: String,
    pub motion: Motion,
    /// The least clearance measured at any pose, with the pose and the pair
    /// of closest points; absent when the body interferes at every pose
    /// measured, or when nothing was measured against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least: Option<MotionClearance>,
    /// A clearance proven at every pose of the whole range, from the sweep's
    /// bounds; absent when the sweep did not finish or a pose interferes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_above_mm: Option<f64>,
    /// The deepest the body was measured reaching into another, with the
    /// pose and the point; absent when no measured pose interferes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest: Option<MotionInterference>,
    /// For a `catches` reading that never reached its depth: a depth proven
    /// not exceeded at any pose of the range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_below_mm: Option<f64>,
    /// Why the sweep could not finish within its budget, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertified: Option<String>,
    /// How many exact measurements the sweep took.
    pub measurements: usize,
}

/// A clearance at one pose of a motion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionClearance {
    pub clearance_mm: f64,
    /// The pose, in the motion's unit.
    pub at: f64,
    pub against: String,
    /// A point on the moving body at that pose, then one on `against`.
    pub closest_mm: [[f64; 3]; 2],
}

/// An interference at one pose of a motion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionInterference {
    pub depth_mm: f64,
    /// The pose, in the motion's unit.
    pub at: f64,
    pub against: String,
    pub deepest_mm: [f64; 3],
    /// The pose at which the two first meet, coming from the range's start;
    /// absent for a `catches` reading, which asks where the bite is deepest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches_from: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RayLine {
    pub origin: [f64; 3],
    /// Need not be a unit vector.
    pub direction: [f64; 3],
    /// How far to follow it, mm. Absent means the whole part from this origin.
    #[serde(default)]
    pub max_distance: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessSpec {
    /// Cap on the surface points the sweep measures from: the tessellation's
    /// nodes and a lattice over every triangle, at the finest spacing that
    /// fits, one per cell of that spacing on each face.
    pub max_samples: usize,
    /// Samples at or below this are counted and listed individually.
    #[serde(default)]
    pub threshold_mm: Option<f64>,
}

/// The answers, in the order the questions were asked.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Perceived {
    pub points: Vec<PointResult>,
    pub rays: Vec<RayResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<ThicknessResult>,
    /// Every round hole, when asked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<HoleMeasure>,
    /// One answer per motion asked, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motions: Vec<MotionMeasure>,
    /// One answer per mechanism check asked, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mechanism: Vec<MechanismMeasure>,
    /// Set when the time ran out before every motion pair was in, and then
    /// `motions` and `mechanism` are empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motions_left: Option<MotionsLeft>,
}

/// One round hole of the finished part, found by its circular rims: the
/// closed circles where its wall, facing its axis, meets the faces around
/// it — what `role: "hole"` selects. Rims of one diameter on one axis line
/// are one hole, however many features cross it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HoleMeasure {
    pub diameter_mm: f64,
    /// Unit, along the hole, its largest component positive.
    pub axis: [f64; 3],
    /// On the axis, midway between the outermost rims.
    pub center: [f64; 3],
    /// Between the outermost rims, mm: 0 for a hole with one circular rim.
    pub length_mm: f64,
    /// Open past both outermost rims; `None` for a hole with one circular
    /// rim, whose other end leaves through a slanted or curved face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// Which side of the boundary a point is on, from `BRepClass3d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointWhere {
    Inside,
    Outside,
    /// Within the classification tolerance of a face.
    OnBoundary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointResult {
    pub point: [f64; 3],
    pub state: PointWhere,
    /// Signed distance to the nearest boundary, mm: negative inside, zero on
    /// it. Exact — `BRepExtrema` against the surfaces, not a field.
    pub distance_mm: f64,
    /// The boundary point that distance is measured to.
    pub nearest: [f64; 3],
    /// For a part in several bodies: the body the point is inside, or the
    /// nearest one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RayResult {
    pub origin: [f64; 3],
    /// Normalised.
    pub direction: [f64; 3],
    pub max_distance: f64,
    pub starts_inside: bool,
    pub ends_inside: bool,
    pub hits: Vec<RayHitResult>,
    /// Material along the ray, mm; summed over bodies where there are several.
    pub solid_mm: f64,
    /// The first complete run of material, absent when the ray began inside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_solid_mm: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RayHitResult {
    pub distance: f64,
    pub point: [f64; 3],
    /// The ray passes into material here; otherwise out of it. False for a
    /// surface, which has no material: see `surface`.
    pub entering: bool,
    /// The ray crosses a surface body here, which has no inside to enter.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub surface: bool,
    /// Tags of the face crossed, nearest first. Empty where no tagged node
    /// owns it.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessResult {
    /// Surface points that produced a measurement.
    pub samples: usize,
    /// Surface points that did not: one the exact surface could not be
    /// projected back onto, or where no ball could be sized.
    pub discarded: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<ThicknessSample>,
    /// Samples at or below the threshold that are not [`ThinKind::Edge`].
    pub below_threshold: usize,
    /// Samples at or below the threshold that only read thin because they sit
    /// beside a sharp edge.
    #[serde(default)]
    pub below_threshold_at_edges: usize,
    /// Places, worst first: every sample below the threshold grouped with its
    /// neighbours of the same kind, feathers and walls before edges. Without a
    /// threshold, the worst samples spread across the part.
    pub thin_spots: Vec<ThicknessSample>,
    /// The sweep's sample spacing, mm: every point of every face is within
    /// this of a sample on the same face, to the mesher's deflection.
    #[serde(default)]
    pub spacing_mm: f64,
    /// Edges whose angle was read along their whole length, and pairs of
    /// faces not sharing an edge whose least distance was computed exactly.
    #[serde(default)]
    pub edges_checked: usize,
    #[serde(default)]
    pub face_pairs_checked: usize,
    /// Surface bodies left out: a surface has no material to be thick.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces_skipped: Vec<String>,
}

/// What a thin reading is, from the two faces it lies between. Ordered by how
/// much it matters to a part that has to be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThinKind {
    /// Two faces that meet at a shallow angle: material tapering to nothing
    /// over a band as wide as the threshold divided by the angle's tangent.
    /// The shape of a cut that grazed another feature. The edge itself is
    /// reported at zero, from the angle read along it.
    Feather,
    /// Two faces nearly parallel where the ball touches them, or two that do
    /// not meet: a wall, a floor, a web between holes.
    #[default]
    Wall,
    /// A ball wedged into a corner of 60° or more. Every sharp edge reads thin
    /// right beside itself, and a round reads its own diameter.
    Edge,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessSample {
    /// The diameter of the largest ball inside the material that touches the
    /// surface at `at`, mm.
    pub thickness_mm: f64,
    pub at: [f64; 3],
    /// Where that ball touches the boundary again.
    pub opposite: [f64; 3],
    /// Unit vector into the material at `at`, the surface's own normal; the
    /// ball's centre is half the thickness along it.
    pub inward: [f64; 3],
    /// Tags of the face `at` is on, then of the face `opposite` is on.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub opposite_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default)]
    pub kind: ThinKind,
    /// The angle the two surfaces enclose where the ball touches them, in
    /// degrees: 180 less the angle between the two contacts seen from its centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wedge_deg: Option<f64>,
    /// What each face is where it has no tag to name it, e.g. `cylinder r 1.5
    /// along z near (-46, 26, 14)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opposite_surface: Option<String>,
    /// The two faces' traversal indices in their body; worker-side only.
    #[serde(skip)]
    pub faces: (usize, usize),
    /// For a place: how many samples it groups, and the size of the box they
    /// span. 1 and absent for a single sample.
    #[serde(default = "one")]
    pub samples: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent_mm: Option<[f64; 3]>,
    /// The box a reading already covers before grouping — a feather's run
    /// along its edge; worker-side only.
    #[serde(skip)]
    pub span: Option<([f64; 3], [f64; 3])>,
    /// A feather whose two faces one node drew, along a straight edge: a
    /// sharp corner of an outline rather than a cut that grazed a feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<DrawnCorner>,
    /// Where the reading is a screw thread's own shape, what of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadReading>,
}

/// What a thin reading on a screw thread's flank is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadReading {
    /// Across one tooth, between its two flanks, `depth_mm` from crest to
    /// root. The flanks enclose 60° less the lead angle, and the largest ball
    /// between them under the crest is √3 times the crest's width.
    Tooth { depth_mm: f64 },
    /// Between a flank and the flat a squared-off end leaves.
    End,
}

/// The width at which a drawn corner's point is measured: the print check's
/// floor, under which a 0.4 mm nozzle lays nothing (`print::FLOOR_MM`).
pub const CORNER_TIP_WIDTH_MM: f64 = 0.3;

/// A sharp corner one outline drew: both faces made by the same node, meeting
/// along a straight edge. Whether it is in the plane the part prints in is
/// the print check's to say, from `along` and the way up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DrawnCorner {
    /// The edge's direction, a unit vector.
    pub along: [f64; 3],
    /// How far from the point the corner stays narrower than
    /// [`CORNER_TIP_WIDTH_MM`], measured across it square to its edge: what a
    /// slicer stops short of. Absent past [`CORNER_TIP_SEARCH_MM`].
    pub tip_mm: f64,
}

/// How far from a drawn corner's point its width is looked for.
pub const CORNER_TIP_SEARCH_MM: f64 = 2.0;

fn one() -> usize {
    1
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Where one tag's surface is on the finished part: the exact bounds of the
/// faces the kernel's lineage says it owns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagBounds {
    pub tag: String,
    pub min: [f64; 3],
    pub max: [f64; 3],
    /// How many faces of the finished part carry this name.
    pub faces: usize,
}

/// What one cut took from a named feature it was not for: the grille that
/// nicked a screw boss (docs/NEXT.md, item 1). Measured as the cut is made,
/// on the exact solids: the material the tool removed, intersected with the
/// solid each tagged node of the base built. The feature that lost the most
/// is the cut's `target`; every other feature that lost anything is one of
/// these. Only the innermost tags count, so a tag on the whole body does not
/// repeat what its features already say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collision {
    /// The cut, by its tool's tag, its own, or its tool's kind and node.
    pub cut: String,
    /// The feature the cut took the most from: what it was for.
    pub target: String,
    /// The feature it also took material from.
    pub feature: String,
    /// How much, mm³. Any amount counts; there is no threshold.
    pub removed_mm3: f64,
    /// The centre and size of the box the removed material spans.
    pub at: [f64; 3],
    pub extent_mm: [f64; 3],
    /// The named body the cut is in; absent for a one-solid part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// One body's overhang as it prints: which faces face down under the
/// threshold, how much of it is unsupported, and what would hold it up.
/// Measured on the mesh laid on the exact solid, face by face; a plane's
/// angle is exact, a curved face's is sampled on its triangles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overhang {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The unit direction that points up on the printer.
    pub up: [f64; 3],
    /// Whether the script declared it (`.printedUp()`), or it is as drawn.
    pub declared: bool,
    /// Faces under this angle to the bed count, degrees; one on it does not.
    pub threshold_deg: f64,
    /// What rests on the bed in this orientation, mm², and that over the
    /// footprint the bounds suggest.
    pub bed_mm2: f64,
    pub footprint_fraction: f64,
    /// The bed's height along `up`, mm: the body's lowest point.
    #[serde(default)]
    pub bed_level_mm: f64,
    /// Area facing down under the threshold angle, not on the bed, mm².
    pub unsupported_mm2: f64,
    /// How many faces carry any of it; `faces` lists the largest.
    pub face_count: usize,
    pub faces: Vec<OverhangFace>,
    /// Every one of those faces, largest first, by its number among the
    /// part's faces: what a window lights.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub down_faces: Vec<u32>,
    /// Ceilings a straight line through their middle crosses from one wall
    /// going down to another, with walls on every side of that middle. Three
    /// posts round the middle hold a ceiling that no such line crosses.
    pub bridges: Vec<Bridge>,
    /// What a support prism under every overhanging face down to the bed
    /// would hold, mm³, exact; absent when there are none, too many, or a
    /// curved face is among them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_mm3: Option<f64>,
    /// Some face here is curved, so its angle and area are read off the
    /// mesh, to its deflection.
    pub sampled: bool,
    /// The one of ±x, ±y, ±z that leaves the least facing down, when that is
    /// less than this orientation leaves and the body rests on a tenth of
    /// its footprint that way up. Absent with something overhanging says no
    /// axis it can stand on does better.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least: Option<Turned>,
    /// The body cut at the plane of its largest overhanging face, when that is
    /// a flat ceiling no bridge carries whole, the cut makes six pieces or
    /// fewer, each rests on a tenth of its footprint, and together they leave
    /// half or less of what faces down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<Split>,
    /// The body with `.teardropHoles()` applied, when a face facing down is
    /// the roof of a round hole lying square to `up` and the op finds one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardrop: Option<Teardrop>,
}

/// A body with the roof of every round hole on its side pointed
/// (`Op::TeardropHoles`, pointed): what would face down then. Measured on
/// the solid that op builds, by the same rule as the body as drawn.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Teardrop {
    /// Holes pointed.
    pub holes: usize,
    /// What would face down under the threshold angle, mm²: the
    /// teardrops' sides lie on it and are not among it.
    pub unsupported_mm2: f64,
    /// The same with `{ on }` naming one tag, for each tag nearest a hole's
    /// faces, in the order the holes are found: at most four.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<TeardropOn>,
    /// Tags nearest a hole past the four measured.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more_tags: usize,
    /// Holes with no tag, which no `on` can point alone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub untagged: usize,
}

/// `.teardropHoles({ on: tag })` on a body: what would face down then.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeardropOn {
    pub tag: String,
    /// Holes it points: every hole with a face carrying the tag.
    pub holes: usize,
    pub unsupported_mm2: f64,
}

/// A body printed as several, cut at a ceiling's plane and each piece on its
/// own bed: the ceiling lies on a bed and nothing else turns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Split {
    /// What would face down on the pieces together, each on its own bed, mm².
    pub unsupported_mm2: f64,
    /// What the pieces over the cut would stand on, mm².
    pub bed_mm2: f64,
    /// Where the cut is along `up`, mm from the origin: `.splitAt()`'s height.
    pub level_mm: f64,
    /// The solids the cut leaves under it and over it.
    pub under: usize,
    pub over: usize,
    /// The material the cut passes through, mm²: what has to be joined again.
    pub joint_mm2: f64,
    /// The smallest piece's extents, largest first, mm.
    pub smallest_mm: [f64; 3],
    /// The sharpest edge the cut leaves along its plane, where its face meets another over less than 60° of material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knife: Option<CutThin>,
    /// The thinnest skin the cut leaves between its plane and a face that lies along it, under a millimetre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<CutThin>,
}

/// Material a cut leaves thin on one of its pieces: how thick, 0 on an edge, the angle an edge encloses, and where.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CutThin {
    pub thickness_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wedge_deg: Option<f64>,
    pub at: [f64; 3],
}

/// A body turned to print up another axis: what would face down, and what
/// it would stand on. Read off the same mesh; no ceiling is looked under.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Turned {
    pub up: [f64; 3],
    pub unsupported_mm2: f64,
    pub bed_mm2: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverhangFace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Every tag the face carries, nearest first, as [`FaceSummary::tags`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// `plane`, `cylinder`, `cone`, `sphere`, `torus`, `nurbs`.
    pub surface: String,
    /// The face's angle to the bed: 0° a ceiling, 90° a wall; for a curved
    /// face its steepest overhanging part.
    pub angle_deg: f64,
    /// True for a plane, whose angle is one number.
    pub exact: bool,
    /// The overhanging area, mm².
    pub area_mm2: f64,
    /// Its area-weighted centre, in the part's frame.
    pub at: [f64; 3],
    /// Its widest extent across the bed plane, mm.
    pub span_mm: f64,
    /// How far its lowest point sits above the bed, mm.
    pub height_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bridge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The shortest line through its middle from one wall to another.
    pub span_mm: f64,
    /// How far down the nearest material, or the bed, lies under it.
    pub drop_mm: f64,
    pub at: [f64; 3],
    /// How many of its boundary edges have a wall going down beside them.
    pub sides: usize,
    /// Every tag the ceiling carries, nearest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// What of the ceiling no straight strand carries from one wall to
    /// another, mm², laid the way that leaves the least: a hole, a slot or
    /// a free edge stops it first. 0 is a ceiling that bridges whole.
    /// The best of the directions `planar_supports::least_hanging` tries.
    #[serde(default)]
    pub hanging_mm2: f64,
    /// The longest such strand laid that way, mm.
    #[serde(default)]
    pub hanging_reach_mm: f64,
    /// What would still hang, mm², with the roof stepped over every hole
    /// that runs straight up out of the ceiling (`Op::BridgeHoles`): the
    /// same measure with those holes filled in. Absent for a ceiling that
    /// hangs nothing or has no such hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepped_mm2: Option<f64>,
}

/// One treatment's resolved edges, keyed by its intent-graph node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreatmentEdges {
    pub node: usize,
    /// What `.expect({ count })` checks: the edges a person counts, or for a
    /// vertex target the selected corners.
    pub edges: usize,
    /// How many of the treated edges are outside corners and how many inside;
    /// for a vertex target, of the edges meeting at the selected corners.
    #[serde(default)]
    pub convex: usize,
    #[serde(default)]
    pub concave: usize,
    /// Cuts made after this treatment instead of before it: its stripe ran
    /// over a hole they cut, so it was built on the solid before them and
    /// they were made again through it, which keeps the hole through. Inner
    /// cut first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before_cuts: Vec<usize>,
}

/// A frame the script named on a body (`Doc::anchors`), and how far its
/// origin is from that body as built.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnchorMeasured {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub origin: [f64; 3],
    pub z: [f64; 3],
    /// From the origin to the body's surface: 0 on it, positive in air,
    /// negative inside the material; unsigned for a surface body.
    pub signed_mm: f64,
    /// For an origin on a solid's surface, whether z leaves the body (true)
    /// or enters it (false); absent off the surface, on an edge, or from a
    /// worker older than the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z_out: Option<bool>,
}

/// Two alike holes or posts of one body that stand where its own mirror
/// would not put them, read off its measured faces: what counts is in
/// `mirror.rs`; whether it was meant is the reader's to say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unmirrored {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The round faces at each of the two places, by diameter, mm, least
    /// first: a counterbored hole has two.
    pub diameters_mm: Vec<f64>,
    /// The axis the round faces turn about.
    pub axis: [f64; 3],
    /// How many round faces of the body are like these: one diameter, axis and area.
    pub alike: usize,
    /// The mirror the rest stand across: square to x (0), y (1) or z (2), at this coordinate, mm.
    pub about: usize,
    pub at_mm: f64,
    /// How many pairs of the body's alike round faces stand exactly across it.
    pub mirrored_pairs: usize,
    /// The two places, the one on the low side of the mirror first.
    pub places: [[f64; 3]; 2],
    /// Both places are round holes, by their rims; a post or a notched wall is not.
    #[serde(default)]
    pub holes: bool,
    /// The round faces there, in the part's face numbers.
    pub faces: Vec<u32>,
}

/// One place where a body's edge finish is not carried through, measured on
/// the built solid: like edges that are not finished alike, or a blend that
/// ends where its outline goes on. What counts is in `finish.rs`; whether it
/// was meant is the reader's to say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnevenFinish {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// What the finished edges wear: `fillet`, `smooth` or `chamfer` where
    /// that op made the face, `round` for a cylinder tangent to the two flats
    /// it joins, as a section's rounded corner extrudes.
    pub treatment: String,
    /// Its radius, or a chamfer's distance; a `round`'s is the cylinder's own.
    pub amount_mm: f64,
    /// For a chamfer with unequal legs, its options as the script writes
    /// them: `{ face: "-z", other: 0.4 }`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unequal: Option<String>,
    #[serde(flatten)]
    pub found: Uneven,
}

/// A part's corners by finish, over the bodies `uneven_finish` reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct EdgeFinish {
    /// Sharp edges that turn outward: the ones a hand and an eye meet.
    pub sharp_outside: usize,
    /// Faces a fillet or chamfer made, and rounds drawn in a section.
    pub finished: usize,
}

impl std::ops::AddAssign for EdgeFinish {
    fn add_assign(&mut self, other: Self) {
        self.sharp_outside += other.sharp_outside;
        self.finished += other.finished;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Uneven {
    /// Edges of one body that are alike, all but one or two of them wearing
    /// the same treatment and the rest sharp.
    SharpSibling {
        /// How many edges are alike, and how many of them are treated.
        alike: usize,
        treated: usize,
        /// `line`, `circle`, `arc` or `curve`, and the length they share.
        curve: String,
        length_mm: f64,
        /// An outside corner, or an inside one, and the turn between the two
        /// faces' normals there.
        convex: bool,
        angle_deg: f64,
        /// The first tag of each face the sharp edge lies between, when both have one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        between: Option<[String; 2]>,
        /// The middle of each sharp one; a circle's is its centre.
        sharp_at: Vec<[f64; 3]>,
    },
    /// A blend along a face's outline that stops where the outline goes on
    /// without a corner, sharp.
    BlendEnds {
        /// How long the blend runs, and its middle.
        blend_mm: f64,
        blend_at: [f64; 3],
        /// Where it stops.
        ends_at: [f64; 3],
        /// How far the outline runs on sharp from there before its first
        /// corner, and in how many edges.
        sharp_mm: f64,
        pieces: usize,
    },
}

/// Counts of the logical topology.
///
/// The number an implicit model cannot produce at all, and the foundation for
/// face selection, dimensioning, and drawing clean edges.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Topology {
    pub faces: usize,
    pub edges: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Timings {
    pub build_ms: u64,
    pub mesh_ms: u64,
    pub export_ms: u64,
}

/// One visible logical B-rep edge, with enough information to inspect it in a
/// viewport without ever presenting its array position as a durable reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeCurve {
    /// Ephemeral ID for this evaluated shape, such as `edge@12`.
    ///
    /// It is deliberately not accepted by the modelling DSL: boolean and
    /// fillet operations can change topology, and this ID is only meaningful
    /// until the next evaluation.
    pub id: String,
    /// The edge as drawn, in document-space millimetres: the nodes the part's
    /// mesh put on it, or the exact curve's samples where no mesh carries it.
    pub points: Vec<[f32; 3]>,
    /// Average position of the exact curve's samples, used for inspection and
    /// directional selectors.
    pub center: [f32; 3],
    /// Unit direction when this is a straight edge; absent for curves.
    pub direction: Option<[f32; 3]>,
    /// Length of the exact curve's samples in millimetres, for the hover inspector.
    pub length_mm: f32,
    /// Intent-graph node of the fillet or chamfer that generated this edge.
    ///
    /// This is inspection metadata for one evaluated result, never an authored
    /// edge reference. Absent for ordinary model edges and for preview targets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub treatment_node: Option<usize>,
    /// Which named body this edge belongs to, for a part that returns several.
    /// Absent for a one-solid part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Bordered by one face only: the edge of a surface.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free: bool,
    /// The two faces meet here without a crease: within a degree of one
    /// tangent plane all along it, as a fillet meets the faces it was rolled
    /// on. Measured on the exact faces, and false where it could not be.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tangent: bool,
}

/// One exact pre-treatment corner selected by a vertex-targeted treatment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetVertex {
    /// Ephemeral ID for this target-preview snapshot, such as `target-vertex@3.0`.
    ///
    /// Like `edge@…`, this is diagnostic data only. The modelling DSL keeps
    /// authored corner intent semantic, so a topology change cannot turn this
    /// display ID into a different corner silently.
    pub id: String,
    /// Exact B-rep position in document-space millimetres.
    pub point: [f32; 3],
}

/// Exact input edges resolved for one fillet or chamfer node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetPreview {
    /// Node that owns the selected-edge treatment in the intent graph.
    pub node: usize,
    /// Ephemeral curves for the feature's input edge set.
    pub edges: Vec<EdgeCurve>,
    /// Exact input corners for a vertex-targeted treatment. Empty for an
    /// edge-targeted treatment.
    #[serde(default)]
    pub vertices: Vec<TargetVertex>,
    /// What `.expect({ count })` checks, for one instance of the treatment:
    /// the edges a person counts for an `.edges()` selection, the corners
    /// for `.vertices()`. `edges` and `vertices` above are what is drawn — a
    /// curve per kernel piece, repeated for every place the treatment is used.
    #[serde(default)]
    pub edge_count: usize,
    #[serde(default)]
    pub vertex_count: usize,
    /// Tags whose live edge set is exactly this target.
    ///
    /// Unlike `edge@…`, these *are* authored references: swapping a directional
    /// selector for `{ generatedBy: tag }` is a source edit the editor can
    /// offer, because a provenance selector survives the dimension change that
    /// would move an extremum out from under `>Z`. Empty when no tag matches
    /// exactly — a tag selecting these edges and others would change the part.
    #[serde(default)]
    pub provenance: Vec<String>,
}

/// Turn sampled exact points into viewport metadata.
///
/// The caller assigns its own ephemeral ID because a final-shape `edge@…` and
/// a pre-treatment `target@…` belong to different topology snapshots.
pub fn edge_curve(points: Vec<[f32; 3]>) -> Option<EdgeCurve> {
    if points.len() < 2 {
        return None;
    }

    let mut center = [0.0; 3];
    let mut length_mm = 0.0;
    for (index, point) in points.iter().enumerate() {
        for axis in 0..3 {
            center[axis] += point[axis];
        }
        if index > 0 {
            let previous = points[index - 1];
            length_mm += ((point[0] - previous[0]).powi(2)
                + (point[1] - previous[1]).powi(2)
                + (point[2] - previous[2]).powi(2))
            .sqrt();
        }
    }
    for value in &mut center {
        *value /= points.len() as f32;
    }

    let direction = points.first().zip(points.last()).and_then(|(start, end)| {
        let delta = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let magnitude = (delta[0].powi(2) + delta[1].powi(2) + delta[2].powi(2)).sqrt();
        if magnitude <= f32::EPSILON || !is_straight(&points, *start, delta, magnitude) {
            None
        } else {
            Some([
                delta[0] / magnitude,
                delta[1] / magnitude,
                delta[2] / magnitude,
            ])
        }
    });

    Some(EdgeCurve {
        id: String::new(),
        points,
        center,
        direction,
        length_mm,
        treatment_node: None,
        body: None,
        free: false,
        tangent: false,
    })
}

fn is_straight(points: &[[f32; 3]], start: [f32; 3], delta: [f32; 3], magnitude: f32) -> bool {
    points.iter().all(|point| {
        let from_start = [
            point[0] - start[0],
            point[1] - start[1],
            point[2] - start[2],
        ];
        let cross = [
            from_start[1] * delta[2] - from_start[2] * delta[1],
            from_start[2] * delta[0] - from_start[0] * delta[2],
            from_start[0] * delta[1] - from_start[1] * delta[0],
        ];
        let distance = (cross[0].powi(2) + cross[1].powi(2) + cross[2].powi(2)).sqrt() / magnitude;
        distance <= 1e-4
    })
}

/// Whether a body encloses a volume or is a surface with none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BodyKind {
    #[default]
    Solid,
    Surface,
}

impl BodyKind {
    pub fn is_solid(&self) -> bool {
        *self == BodyKind::Solid
    }
}

/// What is true of a surface body, measured on its B-rep: how it is made
/// and where it is open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceMeasure {
    /// The named body this is, for a part in several; absent for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub faces: usize,
    /// Connected sheets of faces.
    pub shells: usize,
    /// Edges bordered by one face: the surface's own edges.
    pub free_edges: usize,
    /// Their total length along the exact curves, in mm.
    pub free_edge_length_mm: f64,
    /// Free edges joined into closed loops — a tube's two rims are two — and
    /// into chains that do not close.
    pub boundary_loops: usize,
    pub open_chains: usize,
}

/// A measured range, in mm.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WallRange {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Success {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
    /// Where each face's triangles sit in `indices`, body by body with
    /// references included; a face that carried no triangulation has no run.
    #[serde(default)]
    pub face_runs: Vec<FaceRun>,
    /// What each face is, indexed by the same face number `face_runs` uses.
    #[serde(default)]
    pub faces: Vec<FaceSummary>,
    /// The deflection the mesher was held to, in mm — the furthest any
    /// triangle can sit from the true surface: the coarsest over the bodies.
    ///
    /// Reported rather than echoed back from the request, because the two are
    /// not the same number: an overview mesh is set by each body's size, and
    /// a body meshed finer for an earlier request keeps that mesh.
    pub deflection_mm: f64,
    /// The furthest any point a `{ fit }` section entry was fitted through
    /// sits from the curve the part was built with, in mm, worst over every
    /// fit in the part, and likewise the check points of every curve drawn
    /// from a function. Measured on the built curves, never the tolerance
    /// asked for; absent when there are neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviation_mm: Option<f64>,
    /// The thinnest and thickest wall of any `loft(..., { wall })`, measured
    /// between its two skins square to the outside, in mm; absent when the
    /// part has no walled loft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loft_wall_mm: Option<WallRange>,
    /// The furthest any ruled loft's walls lie from the smooth loft through
    /// the same sections, measured both ways, in mm: how flat its facets are
    /// between sections. Absent when the part has no ruled loft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet_sag_mm: Option<f64>,
    /// The thinnest and thickest any `thicken` measured through its solid,
    /// square to the surface it thickened; absent when nothing was thickened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickened_mm: Option<WallRange>,
    /// The least and greatest distance any `offsetSurface` measured between
    /// a surface and its offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<WallRange>,
    /// The widest any filled patch's boundary strays from the edges it fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_gap_mm: Option<f64>,
    /// The largest step in normal curvature where any `smooth()` blend meets
    /// the faces it joins, per mm, measured along every such edge of the built
    /// solid: 0 is curvature continuous, where a `fillet()` of radius R steps
    /// by 1/R. Absent when the part has no `smooth()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curvature_jump_per_mm: Option<f64>,
    /// What a one-body part is: a solid, or a surface. For a part in named
    /// bodies each body says so in `bodies`.
    #[serde(default)]
    pub kind: BodyKind,
    /// One entry per surface body, what is measured of it; empty when every
    /// body is a solid.
    #[serde(default)]
    pub surfaces: Vec<SurfaceMeasure>,
    /// Logical edges, each a polyline sampled along the true curve.
    ///
    /// A mesh alone cannot produce this at any resolution: there a sharp edge
    /// exists only as a zigzag of vertices and has to be *inferred* in screen
    /// space; here the curve is a first-class object and gets sampled
    /// directly. A straight edge comes back as two points, and draws as a
    /// straight line, because it is one.
    pub edges: Vec<EdgeCurve>,
    pub topology: Topology,
    /// The named bodies of a part that returns several, in the script's
    /// order, each with its own topology and its span of the mesh. Empty for
    /// a one-solid part: the whole reply is then that body.
    #[serde(default)]
    pub bodies: Vec<BodySpan>,
    /// How every pair of named bodies sits against each other, measured on
    /// the exact solids the way `check_fit` measures a part against a
    /// reference. Empty unless there are at least two bodies.
    #[serde(default)]
    pub between: Vec<BodyFit>,
    /// Pairs a [`Pairs::Held`] evaluate left unmeasured; `between` is then
    /// only the ones it held, and is whole only when this is 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pairs_left: usize,
    /// Only what drawing needs is here ([`Request::drawing`]): `mass`,
    /// `overhang`, `tag_extents` and `unlocated_tags` are not measured yet,
    /// not absent.
    #[serde(default, skip_serializing_if = "is_false")]
    pub drawing: bool,
    /// Where each tag's own surface is, from the faces the kernel's lineage
    /// gives it, bounded exactly. One entry per tag that owns a face of the
    /// finished part; the rest are in `unlocated_tags`.
    #[serde(default)]
    pub tag_extents: Vec<TagBounds>,
    /// Tags no face of the finished part carries: everything the node made
    /// was cut away or buried, or the name is spelled differently.
    #[serde(default)]
    pub unlocated_tags: Vec<String>,
    /// Every cut that took material from a named feature besides the one it
    /// was for, measured on the exact solids as the cut was made.
    #[serde(default)]
    pub collisions: Vec<Collision>,
    /// Each body's overhang in the orientation it prints, reference bodies
    /// left out; one entry for a one-solid part.
    #[serde(default)]
    pub overhang: Vec<Overhang>,
    /// How many edges each treatment's selector resolved to on the shape it
    /// ran against, by node — measured, not the `.expect()` the script wrote.
    #[serde(default)]
    pub treatment_edges: Vec<TreatmentEdges>,
    /// Where a body's edge finish is not carried through; reference and
    /// bought bodies and surfaces left out. Empty is the common case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uneven_finish: Vec<UnevenFinish>,
    /// Pairs of alike holes or posts that stand unmirrored on a body whose
    /// others mirror; the same bodies as `uneven_finish`. Empty is the common case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmirrored: Vec<Unmirrored>,
    /// Each anchor the graph names, measured against its body; empty from a
    /// worker older than the field and for a part drawn before it is measured.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<AnchorMeasured>,
    /// Anchors past `ANCHORS_MEASURED_PER_BODY` of a body, left unmeasured.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub anchors_unmeasured: usize,
    /// The same bodies' corners, counted: all zero from a worker older than
    /// the field and for a part drawn before it is measured.
    #[serde(default)]
    pub edge_finish: EdgeFinish,
    /// The part's volume, area and centre, integrated over the exact
    /// surfaces; reference bodies left out. Absent from a worker older than
    /// the field, whose host then falls back to the mesh.
    #[serde(default)]
    pub mass: Option<ExactMass>,
    pub timings: Timings,
    pub step_path: Option<PathBuf>,
    pub stl_path: Option<PathBuf>,
}

/// One named body's share of a [`Success`]: its own face and edge counts,
/// and where its triangles sit in the shared buffers. The mesh is built body
/// by body and concatenated, so a body's triangles are one contiguous run and
/// a host can measure the body with the code that measures the whole.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodySpan {
    pub name: String,
    #[serde(default)]
    pub kind: BodyKind,
    /// A reference body: drawn and measured against the others, never part
    /// of the part. Left out of every whole-part number and every file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
    /// Face numbers run body by body in [`Success::bodies`] order, references
    /// included: this body's first face is the sum of the `faces` before it.
    pub faces: usize,
    pub edges: usize,
    /// First triangle of this body in `indices`, counted in triangles.
    pub triangle_start: usize,
    pub triangle_count: usize,
    /// This body's volume, area and centre on the exact surfaces.
    #[serde(default)]
    pub mass: Option<ExactMass>,
}

/// Volume, area and centre from `BRepGProp` on the B-rep, never a mesh: a
/// tessellation sits a chord's sag inside every curved face and reads a
/// sphere 0.2 % small.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExactMass {
    /// Absent for a surface, which encloses nothing.
    pub volume_mm3: Option<f64>,
    pub area_mm2: f64,
    /// The centre of the volume, or of a surface's area.
    pub centroid: [f64; 3],
}

impl ExactMass {
    /// Several bodies as one: volumes and areas add, and the centre is the
    /// volume-weighted one where there is volume, else the area-weighted one.
    pub fn combined(parts: &[ExactMass]) -> Option<ExactMass> {
        if parts.is_empty() {
            return None;
        }
        let volume: f64 = parts.iter().filter_map(|p| p.volume_mm3).sum();
        let area: f64 = parts.iter().map(|p| p.area_mm2).sum();
        let solid = parts.iter().any(|p| p.volume_mm3.is_some());
        let weight = |p: &ExactMass| if solid { p.volume_mm3.unwrap_or(0.0) } else { p.area_mm2 };
        let total: f64 = parts.iter().map(weight).sum();
        let mut centroid = [0.0; 3];
        if total > 0.0 {
            for p in parts {
                for (c, pc) in centroid.iter_mut().zip(p.centroid) {
                    *c += pc * weight(p) / total;
                }
            }
        }
        Some(ExactMass { volume_mm3: solid.then_some(volume), area_mm2: area, centroid })
    }

    /// These figures where there are any, `mesh`'s where there are not: a
    /// surface's volume, which the B-rep leaves out.
    pub fn over(&self, mesh: MassProperties) -> MassProperties {
        let [x, y, z] = self.centroid;
        MassProperties {
            volume_mm3: self.volume_mm3.unwrap_or(mesh.volume_mm3),
            area_mm2: self.area_mm2,
            centroid: parcad_core::graph::V3::new(x, y, z),
        }
    }
}

/// The figures a reply reports for a part or a body: the B-rep's own where the
/// worker could trust its integrals, otherwise `mesh`'s, and `true` then.
pub fn mass_or(exact: Option<&ExactMass>, mesh: MassProperties) -> (MassProperties, bool) {
    match exact {
        Some(exact) => (exact.over(mesh), false),
        None => (mesh, true),
    }
}

impl Success {
    /// The body pairs this reply holds, as [`FitPairs::known`] takes them.
    pub fn pairs_held(&self) -> Vec<BodyFit> {
        self.between.clone()
    }

    /// This reply with the pairs `fitted` settled beside those it held, a
    /// held bound replaced where `fitted` measured the pair, in the order an
    /// evaluate lists them, and `fitted`'s count of what is left.
    pub fn with_pairs_fitted(mut self, fitted: PairsFitted) -> Success {
        let mut between = std::mem::take(&mut self.between);
        let place = |name: &str| self.bodies.iter().position(|body| body.name == name).unwrap_or(usize::MAX);
        for fit in fitted.between {
            match between.iter_mut().find(|held| held.a == fit.a && held.b == fit.b) {
                Some(held) if held.clearance_at_least_mm.is_some() => *held = fit,
                Some(_) => {}
                None => between.push(fit),
            }
        }
        between.sort_by_key(|fit| (place(&fit.a), place(&fit.b)));
        Success { between, pairs_left: fitted.left, ..self }
    }

    /// How many body pairs `exactly` still wants settled: those this reply
    /// does not hold, and its bounds `exactly` wants measured.
    pub fn pairs_wanted(&self, exactly: &Exactly) -> usize {
        let n = self.bodies.len();
        let reference = |name: &str| self.bodies.iter().any(|body| body.reference && body.name == name);
        let wanted = exactly.wanted(&self.between, &reference).into_iter().filter(|wanted| *wanted).count();
        (n * n.saturating_sub(1) / 2).saturating_sub(self.between.len()) + wanted
    }

    /// The triangles of the part itself: every body's but the reference
    /// bodies', which are drawn beside the part and are never in a file, a
    /// volume or a piece count. The whole buffer when there are none.
    pub fn part_indices(&self) -> std::borrow::Cow<'_, [u32]> {
        if !self.bodies.iter().any(|b| b.reference) {
            return std::borrow::Cow::Borrowed(&self.indices);
        }
        let mut out = Vec::with_capacity(self.indices.len());
        for span in self.bodies.iter().filter(|b| !b.reference) {
            let start = (span.triangle_start * 3).min(self.indices.len());
            let end = ((span.triangle_start + span.triangle_count) * 3).min(self.indices.len());
            out.extend_from_slice(&self.indices[start..end]);
        }
        std::borrow::Cow::Owned(out)
    }

    /// The names of the reference bodies, in the script's order.
    pub fn reference_bodies(&self) -> Vec<&str> {
        self.bodies.iter().filter(|b| b.reference).map(|b| b.name.as_str()).collect()
    }

    /// The part's mesh as every file and whole-part number reads it: the
    /// triangles of [`Self::part_indices`], over only the vertices they use,
    /// so a reference body's vertices cannot widen the bounds either.
    pub fn part_mesh(&self) -> (Vec<[f32; 3]>, Vec<[usize; 3]>) {
        let vertices: Vec<[f32; 3]> = self.positions.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let mut triangles: Vec<[usize; 3]> = self
            .part_indices()
            .chunks_exact(3)
            .map(|c| [c[0] as usize, c[1] as usize, c[2] as usize])
            .collect();
        if self.reference_bodies().is_empty() {
            return (vertices, triangles);
        }
        let mut kept = vec![usize::MAX; vertices.len()];
        let mut compact = Vec::new();
        for triangle in &mut triangles {
            for index in triangle.iter_mut() {
                if kept[*index] == usize::MAX {
                    kept[*index] = compact.len();
                    compact.push(vertices[*index]);
                }
                *index = kept[*index];
            }
        }
        (compact, triangles)
    }
}

/// Two named bodies of one part, and how they sit: the fit report's verdict,
/// shared volume and clearance, between a pair rather than against a
/// reference. A clip that overlaps the body it is meant to clip onto is a
/// design error the volume states outright.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyFit {
    pub a: String,
    pub b: String,
    /// `"clear"`, `"touching"`, or `"interfering"`; `"crossing"` when a
    /// surface passes through the other body.
    pub verdict: String,
    pub interference_mm3: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_mm: Option<f64>,
    /// A point on `a`, then one on `b`, where the clearance is measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closest_mm: Option<[[f64; 3]; 2]>,
    /// How far one reaches into the other, mm, and where: the thickest the
    /// shared material gets. Absent unless they interfere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest_mm: Option<[f64; 3]>,
    /// The surface they share, mm², in how many patches, centred where.
    /// Absent unless they touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_patches: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_center_mm: Option<[f64; 3]>,
    /// The nearest the two come where they do not touch, and a point on
    /// `a`, then one on `b`, it is between. See [`FitReport::gap_mm`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_at_mm: Option<[[f64; 3]; 2]>,
    /// Present instead of the measured figures for a pair [`Exactly`] left
    /// out: certainly clear, by at least this much.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_at_least_mm: Option<f64>,
    /// Present where the two interfere as a round body sunk into a round hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press_fit: Option<PressFit>,
}

/// A round body of one of a pair sunk coaxially into a round hole of the
/// other that is smaller than it: both walls exact cylinders on one axis,
/// the pin's the larger, overlapping along it. Geometry only; with several
/// such seats in one pair, the one whose bore is opened most for its size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PressFit {
    /// The body that holds the bore, and the one sunk into it.
    pub hole: String,
    pub pin: String,
    /// Unit, along the shared axis, its largest component positive.
    pub axis: [f64; 3],
    /// On the axis, where the bore and the pin begin and end overlapping
    /// along it, and how far that is. An end a slanted or curved face cuts
    /// is read from points sampled along that cut.
    pub from_mm: [f64; 3],
    pub to_mm: [f64; 3],
    pub length_mm: f64,
    pub bore_radius_mm: f64,
    pub pin_radius_mm: f64,
    /// The pin's radius less the bore's: what each side of the bore gives.
    pub interference_mm: f64,
    /// Whether the bore's circle bounds a hole in the section of its body
    /// square to the axis, midway along the overlap: false where a slit
    /// carries the bore out to that section's outer boundary, and the ring
    /// has no hoop to stretch.
    pub ring_closed: bool,
    /// Whether the axis runs within [`PressFit::ALONG_PRINT_DEG`] of the way
    /// the bore's body prints up, so each layer is a ring round the bore.
    /// Absent for a body that is not printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_along_print: Option<bool>,
    /// How many such seats the pair has.
    pub seats: usize,
}

impl PressFit {
    /// The angle from the way a body prints within which an axis runs along it, degrees.
    pub const ALONG_PRINT_DEG: f64 = 15.0;

    /// Whether the axis runs within that angle of the unit direction `up`, either way along it.
    pub fn runs_along(&self, up: [f64; 3]) -> bool {
        let along: f64 = self.axis.iter().zip(up).map(|(a, u)| a * u).sum();
        along.abs() >= Self::ALONG_PRINT_DEG.to_radians().cos()
    }
}

impl BodyFit {
    /// `a` and `b`, clear by at least `mm` and not measured exactly.
    pub fn bounded(a: &str, b: &str, mm: f64) -> Self {
        Self {
            a: a.to_owned(),
            b: b.to_owned(),
            verdict: "clear".to_owned(),
            interference_mm3: 0.0,
            clearance_mm: None,
            closest_mm: None,
            depth_mm: None,
            deepest_mm: None,
            contact_mm2: None,
            contact_patches: None,
            contact_center_mm: None,
            gap_mm: None,
            gap_at_mm: None,
            clearance_at_least_mm: Some(mm),
            press_fit: None,
        }
    }

    /// `a` and `b` as `fit` measured them.
    pub fn measured(a: &str, b: &str, fit: FitReport) -> Self {
        Self {
            a: a.to_owned(),
            b: b.to_owned(),
            verdict: fit.verdict,
            interference_mm3: fit.interference_mm3,
            clearance_mm: fit.clearance_mm,
            closest_mm: fit.closest_mm,
            depth_mm: fit.depth_mm,
            deepest_mm: fit.deepest_mm,
            contact_mm2: fit.contact_mm2,
            contact_patches: fit.contact_patches,
            contact_center_mm: fit.contact_center_mm,
            gap_mm: fit.gap_mm,
            gap_at_mm: fit.gap_at_mm,
            clearance_at_least_mm: None,
            press_fit: None,
        }
    }
}

/// One face's triangles, as a span of the index buffer. `start`/`count` are in
/// triangles. See docs/GOTCHAS.md for why `face` is not the run's own position.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FaceRun {
    /// Position in the shape's face traversal. Ephemeral, like `edge@N`.
    pub face: u32,
    pub start: u32,
    pub count: u32,
}

/// One face of an evaluated part, as `Shape_faces_json` emits it. Position in
/// the list is the kernel's face number, the same one [`FaceRun`] carries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceSummary {
    pub area_mm2: f64,
    pub centroid: [f64; 3],
    /// Faces sharing an edge with this one, each named once, never itself.
    pub adjacent: Vec<u32>,
    pub surface: SurfacePlacement,
    /// Which named body this face belongs to, for a part that returns
    /// several. Set by the worker after the parse; absent for a one-solid part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The tags this face carries, nearest first: the node that made it,
    /// then every enclosing tagged node — a tagged transform being the node
    /// that made its copy's faces (`perceive::face_tags`). Set by the worker from the lineage
    /// after the parse; empty for a face no tagged node owns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Which graph nodes made this face, one chain per maker: the node that
    /// made it first (a primitive, or the fillet or chamfer that generated
    /// it), then every op applied to it since, in order, up to its body's
    /// root. Ids index `Doc::nodes`. Several chains where a merge or a
    /// boolean made one face of several makers' faces. An op that keeps no
    /// history made every face it returns. Set by the worker from each
    /// operation's own history; ephemeral like `EdgeCurve::treatment_node`,
    /// never graph input.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made_by: Vec<Vec<u32>>,
    /// What the face's body wears (`Doc::body_materials`). Set by the worker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<parcad_core::graph::Material>,
}

/// Where `faces` break what [`FaceSummary::made_by`] states about the graph
/// they were built from: a face with no chain, a chain that does not end at
/// its body's root, or a node in one that is not an input of the next. Empty
/// when every face holds.
pub fn made_by_faults(doc: &Doc, faces: &[FaceSummary]) -> Vec<String> {
    let root_of = |face: &FaceSummary| match (&face.body, doc.bodies()) {
        (Some(name), Some(bodies)) => bodies.iter().find(|body| &body.name == name).map(|body| body.child),
        _ => Some(doc.root),
    };
    let mut faults = Vec::new();
    for (i, face) in faces.iter().enumerate() {
        if face.made_by.is_empty() {
            faults.push(format!("face {i} names no node that made it"));
        }
        for chain in &face.made_by {
            let ends_at = chain.last().map(|&node| node as usize);
            if ends_at != root_of(face) {
                faults.push(format!("face {i}: the chain {chain:?} does not end at its body's root, node {:?}", root_of(face)));
            }
            for step in chain.windows(2) {
                let is_input = doc.children_of(step[1] as usize).is_ok_and(|inputs| inputs.contains(&(step[0] as usize)));
                if !is_input {
                    faults.push(format!("face {i}: in the chain {chain:?}, node {} is not an input of node {}", step[0], step[1]));
                }
            }
        }
    }
    faults
}

/// What kind of surface a face is, and how it is placed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfacePlacement {
    /// `plane`, `cylinder`, `cone`, `sphere`, `torus`, `nurbs`, `other`.
    pub kind: String,
    /// A plane's outward normal, or the axis of anything turned about one.
    /// Absent where the surface has no single direction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
    /// A cylinder's or sphere's radius, a cone's at its origin, a torus's major.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
}

/// Measured geometry of a foreign B-rep, read from a STEP export.
///
/// This is the reply to a [`Request::probe_step`] request, and it exists so a
/// part authored in another CAD system can be recreated against numbers rather
/// than an impression: every value is measured off the file's own B-rep by the
/// kernel, none is echoed from anywhere.
///
/// The worker deserialises this from the JSON the vendored wrapper's
/// `Shape_geometry_json` emits, so the two schemas are the same schema and a
/// drift fails loudly here. `face_types` and `polygon` are derived on the
/// worker side after that parse.
/// How a part and the object it is meant to hold sit against each other,
/// measured on the two exact solids. The answer to "does it fit", as a number
/// with a place, rather than a picture to squint at.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FitReport {
    /// `"clear"`, `"touching"`, or `"interfering"`.
    pub verdict: String,
    /// Volume the two solids share, mm³ — the material that would have to be
    /// removed for the object to fit. Zero when they do not overlap.
    pub interference_mm3: f64,
    /// Least distance between the two when they do not overlap, mm; zero when
    /// they touch, absent when they interfere.
    pub clearance_mm: Option<f64>,
    /// Where that clearance is measured: a point on the part, then one on the
    /// reference. Absent when they interfere.
    pub closest_mm: Option<[[f64; 3]; 2]>,
    /// How far one reaches into the other, mm — the thickest the shared
    /// material gets, and so what has to move for the two to part. Absent
    /// unless they interfere. The volume alone cannot be read as this:
    /// 0.002 mm³ along a coin's rim is a couple of microns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// Where that depth is attained. Absent unless they interfere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest_mm: Option<[f64; 3]>,
    /// The surface the two share where they touch, mm². Absent unless they
    /// touch; zero when they meet along a line or at a point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_mm2: Option<f64>,
    /// How many separate patches that surface is in: one seated face is 1,
    /// a lid on two bosses is 2, a corner graze is 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_patches: Option<usize>,
    /// The area-weighted centre of the contact. Absent unless they touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_center_mm: Option<[f64; 3]>,
    /// The nearest the two come where they do not touch, mm: between two
    /// faces that look at each other across open space, a lid's lip and the
    /// wall it drops inside. Absent unless they touch and such faces exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
    /// A point on the part, then one on the reference, that gap is between.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_at_mm: Option<[[f64; 3]; 2]>,
    /// The two boxes, for a [`Request::fit_against`]; zero in a body pair,
    /// whose reply carries none and which meshing for them would slow.
    pub part_bounds: [[f64; 3]; 2],
    pub reference_bounds: [[f64; 3]; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepProbe {
    pub solids: Vec<SolidProbe>,
    /// Faces belonging to no solid — surface bodies the exporter left loose.
    /// A file that is all free faces has no solid to recreate.
    pub free_faces: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolidProbe {
    /// Exact mass properties from the B-rep (BRepGProp), not a tessellation.
    pub volume_mm3: f64,
    pub area_mm2: f64,
    pub bbox_min: [f64; 3],
    pub bbox_max: [f64; 3],
    /// Tally of `faces` by surface kind: plane, cylinder, cone, sphere, torus,
    /// nurbs, other — the same nouns a Fusion measurement dump uses, so the
    /// two can be compared without translation.
    #[serde(default)]
    pub face_types: BTreeMap<String, usize>,
    pub faces: Vec<FaceProbe>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceProbe {
    /// Exact from the B-rep (BRepGProp): a tessellated area is short by the
    /// chord error on every curved face.
    pub area_mm2: f64,
    /// Centre of mass, which says where the face is — coaxial faces share an
    /// origin and an axis, so the surface definition does not.
    pub centroid: [f64; 3],
    /// Faces sharing an edge with this one, each named once, never itself.
    pub adjacent: Vec<usize>,
    pub surface: SurfaceProbe,
    pub wires: Vec<WireProbe>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SurfaceProbe {
    /// `normal` is the face's outward normal, orientation applied.
    Plane { origin: [f64; 3], normal: [f64; 3] },
    Cylinder {
        origin: [f64; 3],
        axis: [f64; 3],
        radius: f64,
    },
    Cone {
        origin: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        half_angle_deg: f64,
    },
    Sphere { center: [f64; 3], radius: f64 },
    Torus {
        center: [f64; 3],
        axis: [f64; 3],
        major_radius: f64,
        minor_radius: f64,
    },
    /// The full surface definition, because a loft target's sections have to
    /// be reverse-measured from the wall surfaces: boundary edges alone are
    /// not enough when the interior curves away from every boundary.
    Nurbs {
        u_degree: u32,
        v_degree: u32,
        rational: bool,
        u_knots: Vec<f64>,
        v_knots: Vec<f64>,
        u_mults: Vec<u32>,
        v_mults: Vec<u32>,
        /// Pole grid, `poles[u][v]`.
        poles: Vec<Vec<[f64; 3]>>,
    },
    Other { name: String },
}

impl SurfaceProbe {
    /// The tally noun for `face_types`.
    pub fn kind(&self) -> &'static str {
        match self {
            SurfaceProbe::Plane { .. } => "plane",
            SurfaceProbe::Cylinder { .. } => "cylinder",
            SurfaceProbe::Cone { .. } => "cone",
            SurfaceProbe::Sphere { .. } => "sphere",
            SurfaceProbe::Torus { .. } => "torus",
            SurfaceProbe::Nurbs { .. } => "nurbs",
            SurfaceProbe::Other { .. } => "other",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireProbe {
    /// Whether this is the face's outer boundary; `false` marks a hole loop.
    pub outer: bool,
    /// Edges in traversal order, orientation applied: each edge's `b` is the
    /// next edge's `a`.
    pub edges: Vec<CurveProbe>,
    /// When every edge is a straight line: the loop's vertices in traversal
    /// order, one per edge. This is the planar polygon an extrude or loft
    /// section wants, ready to use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polygon: Option<Vec<[f64; 3]>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CurveProbe {
    Line { a: [f64; 3], b: [f64; 3] },
    Circle {
        center: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        a: [f64; 3],
        b: [f64; 3],
    },
    /// Anything else — a B-spline boundary, an ellipse — with enough samples
    /// to see its path.
    Other {
        name: String,
        a: [f64; 3],
        b: [f64; 3],
        #[serde(default)]
        samples: Vec<[f64; 3]>,
    },
}

impl CurveProbe {
    pub fn endpoints(&self) -> ([f64; 3], [f64; 3]) {
        match self {
            CurveProbe::Line { a, b }
            | CurveProbe::Circle { a, b, .. }
            | CurveProbe::Other { a, b, .. } => (*a, *b),
        }
    }
}

/// What the worker prints on stdout, exactly once, if it survives.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Ok(Box<Success>),
    TargetPreview(TargetPreview),
    StepProbe(Box<StepProbe>),
    Fit(Box<FitReport>),
    Perceived(Box<Perceived>),
    Pairs(Box<PairsFitted>),
    /// The worker understood the request and refused it — a bad radius, an
    /// unsupported operation, a boolean that produced nothing.
    Error {
        stage: String,
        message: String,
    },
}

/// One request to a serving worker: a line of stdin, and where to leave the
/// reply. `reply` first, so a shell can read it off the line without a JSON
/// parser.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Frame {
    pub reply: String,
    pub request: Request,
    pub build: BuildId,
}

/// Which compilation of this crate a process is. A host and its worker are two
/// (the worker adds the `kernel` feature), and the worker refuses a host that
/// is not its twin, so a stale worker or one from the other profile is an
/// error and never a quietly different measurement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildId {
    /// The cargo profile: `release`, `iterate`, or `debug` for dev and test.
    pub profile: String,
    /// A digest of the sources both halves compile, from `build.rs`.
    pub source: String,
}

impl BuildId {
    pub fn this_build() -> BuildId {
        BuildId {
            profile: env!("PARCAD_BUILD_PROFILE").to_owned(),
            source: env!("PARCAD_SOURCE_DIGEST").to_owned(),
        }
    }

    /// Why a worker that is `self` must not serve `host`, naming the fix, or
    /// `None` when it may. Only `release` is measured, so it pairs only with
    /// itself; `debug` and `iterate` are both the local loop and pair freely.
    pub fn refuse(&self, host: &BuildId) -> Option<String> {
        let rebuild = if host.profile == "release" {
            "tools/build-worker.sh --release"
        } else {
            "tools/build-worker.sh"
        };
        if (self.profile == "release") != (host.profile == "release") {
            return Some(format!(
                "this worker was built with the `{}` cargo profile and the host with `{}`, \
                 and a release host only runs a release worker. Rebuild the worker with \
                 {rebuild}, or point PARCAD_OCCT_WORKER at one built with the host's profile",
                self.profile, host.profile
            ));
        }
        if self.source != host.source {
            return Some(format!(
                "this worker was built from different kernel sources than the host \
                 (digest {} against the host's {}), so it is stale or the host is. \
                 Rebuild the worker with {rebuild}, and the host if it is older",
                self.source, host.source
            ));
        }
        None
    }
}

/// What a serving worker prints to stderr, followed by the reply path, once
/// the reply is on disk. The host reads stderr anyway, for breadcrumbs, and
/// stdout is OCCT's.
pub const REPLY: &str = "@reply ";

/// What a serving worker prints to stderr before each `@reply`, followed by
/// the kilobytes it still holds now the request is answered (`resident`), so
/// the host can decide whether to keep it without a syscall of its own.
pub const RESIDENT: &str = "@resident ";

/// Marker the worker prints to stderr before each risky step.
///
/// When OCCT takes the process down there is no error value to return, so the
/// last breadcrumb is the only evidence of what it was doing. Turning "the
/// kernel died" into "the kernel died filleting node 3 at radius 6" is the
/// difference between an agent that can recover and one that is stuck.
pub const BREADCRUMB: &str = "@stage ";

pub fn breadcrumb(stage: &str) {
    eprintln!("{BREADCRUMB}{stage}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_serves_only_a_host_of_its_own_sources_and_measured_profile() {
        let build = |profile: &str, source: &str| BuildId { profile: profile.into(), source: source.into() };
        let release = build("release", "a");
        assert_eq!(release.refuse(&build("release", "a")), None);
        assert_eq!(build("iterate", "a").refuse(&build("debug", "a")), None);
        assert!(!release.refuse(&build("iterate", "a")).unwrap().contains("--release"));
        assert!(build("iterate", "a").refuse(&release).unwrap().contains("--release"));
        assert!(release.refuse(&build("release", "b")).unwrap().contains("stale"));
        assert!(!build("debug", "a").refuse(&build("iterate", "b")).unwrap().contains("--release"));
    }

    /// The exact shape `Shape_geometry_json` (vendored wrapper) emits, held
    /// here so a schema drift on either side goes red in a unit test instead
    /// of at the first probe of a real file. If this test needs changing, the
    /// C++ writer and these structs are being changed together — that is the
    /// contract.
    #[test]
    fn the_wrapper_geometry_schema_deserialises_into_a_step_probe() {
        let json = r#"{"solids":[{"volume_mm3":2000.5,"area_mm2":1187.5,
            "bbox_min":[-5,-5,0],"bbox_max":[5,5,30],
            "faces":[
              {"area_mm2":78.5,"centroid":[0,0,0],"adjacent":[1],
               "surface":{"kind":"plane","origin":[0,0,0],"normal":[0,0,-1]},
               "wires":[{"outer":true,"edges":[
                 {"kind":"line","a":[5,5,0],"b":[-5,5,0]},
                 {"kind":"circle","center":[0,0,0],"axis":[0,0,1],"radius":5,"a":[-5,5,0],"b":[5,5,0]}
               ]}]},
              {"area_mm2":942.0,"centroid":[0,0,15],"adjacent":[0],
               "surface":{"kind":"nurbs","u_degree":1,"v_degree":1,"rational":false,
               "u_knots":[0,1],"v_knots":[0,1],"u_mults":[2,2],"v_mults":[2,2],
               "poles":[[[5,5,0],[-5,5,30]],[[-5,5,0],[-5,-5,30]]]},
               "wires":[{"outer":true,"edges":[
                 {"kind":"other","name":"Geom_BSplineCurve","a":[5,5,0],"b":[-5,5,30],"samples":[[5,5,0],[-5,5,30]]}
               ]}]}
            ]}],"free_faces":0}"#;

        let probe: StepProbe = serde_json::from_str(json).expect("the wrapper schema must parse");
        assert_eq!(probe.solids.len(), 1);
        let solid = &probe.solids[0];
        assert_eq!(solid.faces.len(), 2);
        assert_eq!(solid.faces[0].surface.kind(), "plane");
        assert_eq!(solid.faces[1].surface.kind(), "nurbs");
        let (a, _) = solid.faces[0].wires[0].edges[1].endpoints();
        assert_eq!(a, [-5.0, 5.0, 0.0]);

        // The per-face measurements are part of the contract, not an optional
        // extra: they carry no serde default, so a wrapper that stops emitting
        // one fails here rather than reporting a silent zero area.
        assert_eq!(solid.faces[0].area_mm2, 78.5);
        assert_eq!(solid.faces[0].centroid, [0.0, 0.0, 0.0]);
        assert_eq!(solid.faces[0].adjacent, vec![1]);
        assert_eq!(solid.faces[1].adjacent, vec![0]);
    }

    /// The same contract for the compact writer, which has its own schema.
    ///
    /// Two writers means two ways to drift. This one is the more dangerous of
    /// the pair: it runs on every evaluation rather than on an explicit probe,
    /// and `describe_faces` deliberately swallows a parse failure so a bad
    /// description cannot fail an otherwise good build. That is the right
    /// behaviour and it means drift here is *silent* — the faces simply stop
    /// arriving. This test is what makes it loud instead.
    #[test]
    fn the_wrapper_face_schema_deserialises_into_face_summaries() {
        let json = r#"[
            {"area_mm2":1600,"centroid":[0,0,4],"adjacent":[1,2],
             "surface":{"kind":"plane","direction":[0,0,1]}},
            {"area_mm2":150.796,"centroid":[0,0,0],"adjacent":[0],
             "surface":{"kind":"cylinder","direction":[0,0,1],"radius":3}},
            {"area_mm2":42,"centroid":[1,2,3],"adjacent":[0],
             "surface":{"kind":"nurbs"}}
        ]"#;

        let faces: Vec<FaceSummary> =
            serde_json::from_str(json).expect("the wrapper's face schema must parse");
        assert_eq!(faces.len(), 3);
        assert_eq!(faces[0].surface.kind, "plane");
        assert_eq!(faces[0].surface.direction, Some([0.0, 0.0, 1.0]));
        assert_eq!(faces[0].surface.radius, None);
        assert_eq!(faces[1].surface.radius, Some(3.0));
        assert_eq!(faces[1].adjacent, vec![0]);
        // A B-spline reports neither, and that is the measurement: it has no
        // single direction and no radius, so inventing one would be a lie.
        assert_eq!(faces[2].surface.direction, None);
        assert_eq!(faces[2].surface.radius, None);
    }

    /// Two bodies are one part: volumes and areas add, and the centre is
    /// the volume-weighted one; a surface beside a solid weighs nothing.
    #[test]
    fn bodies_combine_into_the_part_s_figures() {
        let solid = |v: f64, x: f64| ExactMass { volume_mm3: Some(v), area_mm2: 10.0, centroid: [x, 0.0, 0.0] };
        let sheet = ExactMass { volume_mm3: None, area_mm2: 5.0, centroid: [100.0, 0.0, 0.0] };
        let part = ExactMass::combined(&[solid(1.0, 0.0), solid(3.0, 4.0), sheet]).unwrap();
        assert_eq!(part, ExactMass { volume_mm3: Some(4.0), area_mm2: 25.0, centroid: [3.0, 0.0, 0.0] });
        let sheets = ExactMass::combined(&[sheet, ExactMass { centroid: [0.0; 3], ..sheet }]).unwrap();
        assert_eq!(sheets, ExactMass { volume_mm3: None, area_mm2: 10.0, centroid: [50.0, 0.0, 0.0] });
        assert_eq!(ExactMass::combined(&[]), None);
    }

    #[test]
    fn target_preview_round_trips_over_the_worker_protocol() {
        let response = Response::TargetPreview(TargetPreview {
            node: 3,
            edges: vec![edge_curve(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]).unwrap()],
            vertices: vec![TargetVertex {
                id: "target-vertex@3.0".into(),
                point: [10.0, 0.0, 0.0],
            }],
            edge_count: 1,
            vertex_count: 1,
            provenance: vec!["mount_holes".into()],
        });

        let json = serde_json::to_string(&response).unwrap();
        let decoded: Response = serde_json::from_str(&json).unwrap();
        let Response::TargetPreview(preview) = decoded else {
            panic!("expected a target preview response");
        };
        assert_eq!(preview.node, 3);
        assert_eq!(preview.edges.len(), 1);
        assert_eq!(preview.vertices[0].id, "target-vertex@3.0");
        assert_eq!(preview.provenance, ["mount_holes"]);
    }

    fn clear(a: &str, b: &str, mm: f64) -> BodyFit {
        BodyFit::measured(a, b, FitReport {
            verdict: "clear".into(),
            interference_mm3: 0.0,
            clearance_mm: Some(mm),
            closest_mm: None,
            depth_mm: None,
            deepest_mm: None,
            contact_mm2: None,
            contact_patches: None,
            contact_center_mm: None,
            gap_mm: None,
            gap_at_mm: None,
            part_bounds: [[0.0; 3]; 2],
            reference_bounds: [[0.0; 3]; 2],
        })
    }

    fn wanted(exactly: &Exactly, fits: &[BodyFit], references: &[&str]) -> Vec<bool> {
        exactly.wanted(fits, &|name| references.contains(&name))
    }

    /// A bound settles once that many measured pairs of each group it is
    /// in are nearer by more than the rounding a reader ranks at; one that
    /// could touch, or that a check names, never does.
    #[test]
    fn a_bound_settles_only_behind_the_nearest_measured_pairs_of_each_group() {
        let two = Exactly { nearest: 2, ..Exactly::default() };
        let fits = [clear("a", "b", 1.0), clear("a", "c", 2.0), BodyFit::bounded("b", "c", 5.0)];
        assert_eq!(wanted(&two, &fits, &[]), [false, false, false]);
        let close = [clear("a", "b", 1.0), clear("a", "c", 4.999), BodyFit::bounded("b", "c", 5.0)];
        assert_eq!(wanted(&two, &close, &[]), [false, false, true], "4.999 and 5.000 can round alike");
        let one_measured = [clear("a", "b", 1.0), BodyFit::bounded("a", "c", 9.0), BodyFit::bounded("b", "c", 5.0)];
        assert_eq!(wanted(&two, &one_measured, &[]), [false, true, true]);
        assert_eq!(two.next(&one_measured, &|_| false), Some(2), "the nearest bound first");

        let touching = [clear("a", "b", 0.1), clear("a", "c", 0.2), BodyFit::bounded("b", "c", 0.001)];
        assert_eq!(wanted(&Exactly { nearest: 0, ..Exactly::default() }, &touching, &[]), [false, false, true]);
        let checked = Exactly { nearest: 0, pairs: vec![["c".into(), "b".into()]], ..Exactly::default() };
        assert_eq!(wanted(&checked, &fits, &[]), [false, false, true]);
        assert!(wanted(&Exactly::every(), &fits, &[])[2], "every pair, measured");
    }

    /// The pairs of two references rank after the part's, and the pairs of
    /// a body a reply names among themselves: each group has its own nearest.
    #[test]
    fn each_group_a_reader_ranks_has_its_own_nearest() {
        let one = Exactly { nearest: 1, ..Exactly::default() };
        let fits = [clear("part", "r1", 1.0), BodyFit::bounded("part", "r2", 9.0), BodyFit::bounded("r1", "r2", 9.0)];
        assert_eq!(wanted(&one, &fits, &["r1", "r2"]), [false, false, true], "no pair of two references is measured yet");
        let naming = Exactly { nearest: 1, bodies: vec!["r2".into()], ..Exactly::default() };
        let fits = [clear("part", "r1", 1.0), BodyFit::bounded("part", "r2", 9.0), clear("r1", "r2", 3.0)];
        assert_eq!(wanted(&naming, &fits, &["r1", "r2"]), [false, false, false]);
        let both = Exactly { nearest: 1, bodies: vec!["part".into(), "r2".into()], ..Exactly::default() };
        assert_eq!(wanted(&both, &fits, &["r1", "r2"]), [false, true, false], "a pair of two named bodies is listed first");
    }

    /// What the host holds is counted against what it wants: pairs it lacks,
    /// and bounds the asking wants measured.
    #[test]
    fn a_host_counts_the_pairs_it_lacks_and_the_bounds_it_wants() {
        let span = |name: &str| BodySpan {
            name: name.into(),
            kind: BodyKind::Solid,
            reference: false,
            faces: 6,
            edges: 12,
            triangle_start: 0,
            triangle_count: 12,
            mass: None,
        };
        let success = Success {
            bodies: vec![span("a"), span("b"), span("c")],
            between: vec![clear("a", "b", 1.0), BodyFit::bounded("a", "c", 7.0)],
            pairs_left: 1,
            ..serde_json::from_value(serde_json::json!({
                "positions": [], "normals": [], "indices": [], "face_runs": [], "faces": [], "edges": [],
                "deflection_mm": 0.01, "kind": "solid", "topology": { "faces": 0, "edges": 0 },
                "timings": { "build_ms": 0, "mesh_ms": 0, "export_ms": 0 }, "step_path": null, "stl_path": null,
            }))
            .unwrap()
        };
        assert_eq!(success.pairs_wanted(&Exactly { nearest: 1, ..Exactly::default() }), 1, "b-c only");
        assert_eq!(success.pairs_wanted(&Exactly { nearest: 1, bodies: vec!["c".into()], ..Exactly::default() }), 2);
        let measured = success.with_pairs_fitted(PairsFitted { between: vec![clear("a", "c", 7.5), clear("b", "c", 8.0)], left: 0 });
        let names: Vec<_> = measured.between.iter().map(|fit| (fit.a.as_str(), fit.b.as_str(), fit.clearance_mm)).collect();
        assert_eq!(names, [("a", "b", Some(1.0)), ("a", "c", Some(7.5)), ("b", "c", Some(8.0))], "a bound gives way to its measure");
    }
}
