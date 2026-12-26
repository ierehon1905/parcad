//! Clearance over a motion, certified at every pose rather than read at a
//! few: what a `turns` or `slides` check measures, and what a mechanism's
//! `moves` and `pushes` checks measure pair by pair along its drive.
//!
//! A pose is the built body transformed, never rebuilt, and every number
//! reported is the exact kernel's at a pose it was actually put in. What makes
//! the range *certified* is a bound between poses: no point of a piece moves
//! further than its speed times the step — its greatest distance from the
//! axis per degree for a turn, 1 mm per mm for a slide, and for a body on a
//! chain of joints the sum over the chain of each joint's rate times the
//! piece's distance from that joint's axis — so a clearance measured at one
//! pose, less that, holds across the step around it. The range is bisected
//! until every step is held, a pose is found closer than the check allows, or
//! the budget runs out, in which case the check is refused with the interval
//! it could not close rather than passed. This is Schwarzer, Saha and
//! Latombe's argument (IEEE T-RO 21(3), 2005): a distance lower bound against
//! a bound on how far any point can travel.
//!
//! The bound alone would be hopeless for the parts this is for. A hinge pin
//! sits 0.4 mm inside its bore for the whole swing and the knuckles stand
//! 0.5 mm apart; held to 0.3 mm with a plate 55 mm from the axis, the raw
//! bound wants a pose every 0.1° for 170°. Two things fix it. The sweep runs
//! per *piece* of the moving body — a whole curved face, or a planar face cut
//! along its own triangulation into pieces no longer than [`PIECE_MM`], each
//! an exact sub-face — so the plate's reach never widens the pin's steps, and
//! a knuckle's piece beside the axis moves slowly however far the latch
//! swings. And where the two bodies' relative motion is a single turn or
//! slide — one body against fixed ones, or one joint between two bodies of a
//! mechanism — each piece has a *footprint* the motion cannot change: its
//! extent along the axis and its band of radii for a turn, its projection
//! across the direction for a slide — and two points' distance is never less
//! than the distance between their footprints. A pair of pieces whose
//! footprints are already far enough apart is proven for the whole range
//! without being posed once; the pin against the bore and knuckle beside
//! knuckle are exactly such pairs. What is left to pose is the plate against
//! the base, far apart for most of the swing and near only at the ends,
//! where the steps shrink on their own. Pieces are why a face shaped like a
//! comb — a lid's top with its knuckles on it — does not drag the whole
//! sweep down to the 0.5 mm its teeth keep from the other body's teeth.
//!
//! A face the turn carries onto itself ([`round`]) needs no steps: what one
//! pose measures of it holds at every pose. And the kernel is asked only what
//! the meshes cannot settle ([`nearby`]): whether a step is held, where they
//! hold it, and otherwise the distance to the few pieces that could be nearest.
//!
//! When both bodies of a pair move on chains of their own there is no
//! invariant to read a footprint off, and the pieces that need posing are
//! chosen per step instead: a piece's box at the step's middle, grown by its
//! speed times half the step, holds every pose it takes in the step, and two
//! pieces whose grown boxes are far enough apart are proven for the step
//! without a measurement.
//!
//! Once the range is held, the same bounds locate the least clearance to
//! within [`LOCATE_MM`], and that pose is then measured once more on the two
//! whole solids, so the number reported is exact and at the pose where it is.
//!
//! A check is its [`Pair`]s: the moving body against each body it names, or
//! each pair of a mechanism's check, swept on its own with a budget of its
//! own. That makes a pair's answer the two shapes' and the motion's alone, so
//! a worker keeps it under the two bodies' build keys (`serve::MeasureCache`)
//! and sweeps the rest side by side, and the check is folded from them in the
//! order it names its bodies.
//!
//! docs/ARCHITECTURE.md, "One worker serves many requests".

use crate::backend::surfaces::{kind_of, Kind};
use crate::backend::{self, BuiltPart};
use crate::protocol::{
    MechanismCheck, MechanismMeasure, MechanismSpec, Motion, MotionClearance, MotionInterference, MotionMeasure, MotionReading,
    MotionSpec, MotionsWithin, PairClearance, PairInterference,
};
use crate::protocol::SHOWN_DEFLECTION_MM;
use anyhow::{bail, Result};
use glam::{DAffine3, DMat3, DMat4, DQuat, DVec2, DVec3};
use opencascade::primitives::{Compound, Edge, Face, Shape, Wire};
use parcad_core::mechanism::{JointKind, Linkage, Pose};
use std::cell::OnceCell;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

mod nearby;
mod round;
#[cfg(test)]
mod tests;
mod triangles;

use nearby::{Nearby, Skin, STRAY_MM};
use round::Axis;
use triangles::triangle_distance;

/// Distances one pair's sweep may measure before it refuses. Two triangles are
/// measured here in closed form at a few hundred nanoseconds; a pair with a
/// curved face in it goes to the kernel at a few milliseconds, and so counts
/// for [`KERNEL_WEIGHT`] of these. A hinge costs some thousands, and a sweep
/// still open past this is a clearance at the limit itself.
const CERTIFY_BUDGET: usize = 400_000;
/// What a kernel measurement costs against a closed-form one, in the budget.
const KERNEL_WEIGHT: usize = 100;
/// What holding a step by the meshes alone costs against a closed-form one.
const MESH_WEIGHT: usize = 10;
/// What a boolean measuring a bite's depth costs against a closed-form one.
const DEPTH_WEIGHT: usize = 1000;
/// Spent after the range is held, locating the least clearance.
const LOCATE_BUDGET: usize = 40_000;
/// How near the reported least clearance is to the true least, mm.
const LOCATE_MM: f64 = 0.005;
/// Booleans a sweep may spend measuring how deep an interference goes.
const DEPTH_BUDGET: usize = 32;
/// Kernel measurements a `catches` sweep may spend settling whether a depth
/// is reached anywhere in its range: proving it is not costs the range's
/// length times the body's reach over that depth, so a wide range asked for
/// a shallow bite is refused with the advice to narrow it.
const CATCH_BUDGET: usize = 600;
/// What a `pushes` sweep may spend on the whole solids holding a gap and a
/// depth under their limit: a pair in contact for the whole drive is posed
/// every few hundredths of it, so this is some thousands of distances.
const PUSH_BUDGET: usize = 200_000;
/// Bisections locating the pose at which two bodies first meet.
const CONTACT_BISECTIONS: usize = 14;
/// At or under this a measured distance is a touch.
const TOUCH_MM: f64 = 1e-6;
/// A step whose bound is tighter than this cannot be split to any purpose:
/// the clearance is the limit itself, to the kernel's own tolerance.
const FLOOR_MM: f64 = 1e-7;
/// The longest edge a piece of a planar face keeps, mm: smaller pieces prove
/// more by footprint and cost more to set up.
const PIECE_MM: f64 = 8.0;
/// An edge whose middle is further than this off the chord of its ends is a
/// curve, and a planar face with one is only as exact as its triangulation.
const STRAIGHT_MM: f64 = 1e-7;
/// How far off one plane a planar face's triangulation nodes may sit.
const COPLANAR_MM: f64 = 1e-7;
/// The farthest a clearance pair's moving body travels in one unit, mm: a
/// longer motion is swept in spans of its range side by side, each its own
/// unit, kept and resumed alone, so no pair takes longer than its slowest span.
const SPAN_MM: f64 = 60.0;
/// The most spans one pair's range is cut into.
const MOST_SPANS: usize = 16;

/// One pair of bodies under one motion, or one span of a long pair's range:
/// the unit every motion check is folded from. Each is swept on its own, with
/// a budget of its own and on copies of its two bodies, so what it measures is
/// the two shapes' and its span's alone — which is what lets a worker keep it,
/// and sweep several side by side.
#[derive(Clone, Copy)]
pub struct Pair<'a> {
    /// Which check it is folded into: the motion checks in order, then the mechanism's.
    check: usize,
    /// Where it stands among that check's units, its spans in order.
    index: usize,
    of: Of<'a>,
    span: Span,
}

/// The part of its motion's range a unit sweeps: the `at`th of `of` equal spans.
#[derive(Clone, Copy, PartialEq)]
struct Span {
    at: usize,
    of: usize,
}

impl Span {
    const WHOLE: Span = Span { at: 0, of: 1 };

    /// This span of `[from, to]`, its ends exactly theirs.
    fn of_range(self, [from, to]: [f64; 2]) -> [f64; 2] {
        let end = |i: usize| match i {
            0 => from,
            i if i == self.of => to,
            i => from + (to - from) * i as f64 / self.of as f64,
        };
        [end(self.at), end(self.at + 1)]
    }
}

#[derive(Clone, Copy)]
enum Of<'a> {
    /// A `turns` or `slides` check's body against one of the bodies it names.
    Motion { spec: &'a MotionSpec, against: &'a str },
    /// One pair of a mechanism's check, swept along the drive.
    Mechanism { linkage: &'a Linkage, check: &'a MechanismCheck, pair: &'a [String; 2] },
}

impl Pair<'_> {
    /// The two bodies whose shapes the sweep reads, as the check names them.
    pub fn bodies(&self) -> [&str; 2] {
        match self.of {
            Of::Motion { spec, against } => [spec.body.as_str(), against],
            Of::Mechanism { pair, .. } => [pair[0].as_str(), pair[1].as_str()],
        }
    }

    /// Everything else the sweep reads, as text: equal for two pairs that
    /// would measure the same on the same two shapes.
    pub fn context(&self) -> String {
        let text = match self.of {
            Of::Motion { spec, against } => serde_json::to_string(&(&spec.body, against, &spec.motion, &spec.reading, self.span.at, self.span.of)),
            Of::Mechanism { linkage, check, pair } => match check {
                MechanismCheck::Moves { at_least_mm, .. } => serde_json::to_string(&(linkage, "moves", at_least_mm, pair, self.span.at, self.span.of)),
                MechanismCheck::Pushes { within_mm, .. } => serde_json::to_string(&(linkage, "pushes", within_mm, pair, self.span.at, self.span.of)),
            },
        };
        text.expect("a motion and a linkage serialise")
    }
}

/// What one [`Pair`]'s sweep found, kept as it is folded, and how long it took.
#[derive(Clone)]
pub struct Swept {
    found: Found,
    ms: u64,
}

impl Swept {
    /// The sweep's wall time on its thread: what orders the next request's units.
    pub fn ms(&self) -> u64 {
        self.ms
    }

    /// Whether this pair decides its check whatever the pairs after it find:
    /// it hit, or its range could not be held.
    fn decides(&self) -> bool {
        match &self.found {
            Found::Clear(clear, _) => clear.deepest.is_some() || clear.uncertified.is_some(),
            Found::Moves { deepest, uncertified, .. } => deepest.is_some() || uncertified.is_some(),
            Found::Caught(..) | Found::Pushes(_) => false,
        }
    }
}

/// When a request's pairs stop, as instants: see [`MotionsWithin`].
#[derive(Clone, Copy)]
pub struct Within {
    soft: Instant,
    hard: Instant,
}

impl Within {
    /// `within` counted from `arrived`, when the request reached the worker.
    pub fn of(arrived: Instant, within: MotionsWithin) -> Self {
        Self { soft: arrived + Duration::from_millis(within.soft_ms), hard: arrived + Duration::from_millis(within.hard_ms) }
    }
}

/// What a pair the request's time stopped answers: nothing, until the next
/// request sweeps it.
#[derive(Debug)]
struct OutOfTime;

impl std::fmt::Display for OutOfTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the request's time ran out before this pair was in")
    }
}

impl std::error::Error for OutOfTime {}

/// Where a sweep stands against its check and its request: once a pair
/// before it has decided the check, nothing it could find is read, and past
/// its deadline it is left for the next request; either way it stops at its
/// next measurement.
struct Stop {
    decided: Arc<[AtomicUsize]>,
    check: usize,
    index: usize,
    within: Option<Within>,
    /// The request's first pair not yet in, which goes on to the hard deadline.
    first: bool,
}

impl Stop {
    fn reached(&self) -> Result<()> {
        if self.decided[self.check].load(std::sync::atomic::Ordering::Relaxed) < self.index {
            bail!("stopped: a pair before this one decided its check");
        }
        if let Some(within) = self.within {
            if Instant::now() >= if self.first { within.hard } else { within.soft } {
                return Err(OutOfTime.into());
            }
        }
        Ok(())
    }

    fn decide(&self) {
        self.decided[self.check].fetch_min(self.index, std::sync::atomic::Ordering::Relaxed);
    }
}

#[derive(Clone)]
enum Found {
    Clear(Clear, usize),
    Caught(Caught, usize),
    Moves { least: Option<PairClearance>, certified_above_mm: f64, deepest: Option<PairInterference>, uncertified: Option<String>, measurements: usize },
    Pushes(MechanismMeasure),
}

/// Every unit the motion checks in `specs` and each mechanism's checks are
/// folded from, in the order [`fold`] reads them: each pair, and a long
/// clearance pair in [`spans`].
pub fn pairs<'a>(part: &BuiltPart, specs: &'a [MotionSpec], mechanisms: &'a [MechanismSpec]) -> Vec<Pair<'a>> {
    let mut out = Vec::new();
    for (check, spec) in specs.iter().enumerate() {
        // A catches reading names exactly one body; `fold` refuses any other, so none is swept.
        if matches!(spec.reading, MotionReading::Catches { .. }) && spec.against.len() != 1 {
            continue;
        }
        let of = spans(part, spec);
        let units = spec.against.iter().flat_map(|against| (0..of).map(move |at| (against, Span { at, of })));
        for (index, (against, span)) in units.enumerate() {
            out.push(Pair { check, index, of: Of::Motion { spec, against }, span });
        }
    }
    let mechanism_checks = mechanisms.iter().flat_map(|spec| spec.checks.iter().map(|check| (&spec.linkage, check)));
    for (offset, (linkage, check)) in mechanism_checks.enumerate() {
        let pairs: &[[String; 2]] = match check {
            MechanismCheck::Moves { pairs, .. } => pairs,
            MechanismCheck::Pushes { pair, .. } => std::slice::from_ref(pair),
        };
        let units = pairs.iter().flat_map(|pair| {
            let of = match check {
                MechanismCheck::Moves { .. } => joint_spans(part, linkage, pair),
                MechanismCheck::Pushes { .. } => 1,
            };
            (0..of).map(move |at| (pair, Span { at, of }))
        });
        for (index, (pair, span)) in units.enumerate() {
            out.push(Pair { check: specs.len() + offset, index, of: Of::Mechanism { linkage, check, pair }, span });
        }
    }
    out
}

/// How many spans each pair of a motion check is swept in: enough that its
/// moving body's farthest point travels at most [`SPAN_MM`] in each, read off
/// the body's box — the reach a turn's bound already rests on. A mechanism's
/// pairs, and a check that reads how deep a body catches, are swept whole.
fn spans(part: &BuiltPart, spec: &MotionSpec) -> usize {
    match spec.reading {
        MotionReading::Clear { .. } => spans_of(part, &spec.body, &spec.motion),
        MotionReading::Catches { .. } => 1,
    }
}

/// [`spans`] for a `moves` pair with one joint between its two bodies, cut
/// as the same turn or slide written as a `turns` or `slides` check is, so the
/// two measure alike; a pair moving on chains of its own is swept whole.
fn joint_spans(part: &BuiltPart, linkage: &Linkage, [a, b]: &[String; 2]) -> usize {
    match joint_between(linkage, a, b) {
        Some(joint) => spans_of(part, joint.moving, &joint.motion),
        None => 1,
    }
}

/// Enough spans that `body`'s farthest point travels at most [`SPAN_MM`] in each.
fn spans_of(part: &BuiltPart, body: &str, motion: &Motion) -> usize {
    let travel = match motion {
        Motion::Slide { mm: [from, to], .. } => (to - from).abs(),
        Motion::Turn { axis, at, degrees: [from, to] } => {
            let Some((lo, hi)) = body_of(part, body).ok().and_then(Shape::bounds_optimal) else {
                return 1;
            };
            let (axis, at) = (DVec3::from_array(*axis).normalize(), DVec3::from_array(*at));
            let off_axis = |corner: DVec3| {
                let r = corner - at;
                (r - axis * r.dot(axis)).length()
            };
            let reach = Box3 { lo, hi }.corners().into_iter().map(off_axis).fold(0.0, f64::max);
            reach * (to - from).abs().to_radians()
        }
    };
    ((travel / SPAN_MM).ceil() as usize).clamp(1, MOST_SPANS)
}

/// The one joint between two bodies of a mechanism, as the body hanging from
/// it moves against the other over the joint's range.
struct JointBetween<'a> {
    joint: usize,
    moving: &'a str,
    fixed: &'a str,
    motion: Motion,
}

fn joint_between<'a>(linkage: &Linkage, a: &'a str, b: &'a str) -> Option<JointBetween<'a>> {
    let (joint, a_hangs) = linkage.single_joint_between(a, b)?;
    let j = &linkage.joints[joint];
    let axis = j.axis.expect("a turn or slide has an axis");
    let range = if linkage.monotone(joint) {
        let [from, to] = linkage.drive;
        [linkage.value(joint, from), linkage.value(joint, to)]
    } else {
        linkage.span(joint)
    };
    let motion = match j.kind {
        JointKind::Turn => Motion::Turn { axis, at: j.at.unwrap_or([0.0; 3]), degrees: range },
        JointKind::Slide => Motion::Slide { direction: axis, mm: range },
        JointKind::Rides => unreachable!("a ride is never the joint between two bodies"),
    };
    let (moving, fixed) = if a_hangs { (a, b) } else { (b, a) };
    Some(JointBetween { joint, moving, fixed, motion })
}

/// Each pair's sweep: `kept[i]` where a caller holds one for `pairs[i]`, and
/// the others swept on the part's finished bodies, side by side.
///
/// Every body a pair reads is copied and meshed afresh here first, on this
/// thread ([`Shape::bare_copy`]), so what a pair measures is its shapes'
/// alone, never the mesh a window or an export left on a body; each pair then
/// reads copies of those made for it alone ([`Shape::private_copy`]), so
/// nothing one sweep writes on a shape is read by another, and a pair
/// measures the same whichever thread takes it and whatever was swept before it. A pair after
/// one that has decided its check is never read, and is stopped rather than
/// finished; so is one still sweeping past `within`, which [`fold`] reads as
/// not in yet.
///
/// The units are started longest first, by `took`, what each took the last
/// time it was swept, and those never swept before any: the slowest unit
/// then starts at once rather than after the quick ones, and the order
/// changes when an answer arrives, never what it is.
pub fn sweep(
    part: &BuiltPart,
    pairs: &[Pair],
    kept: Vec<Option<Swept>>,
    took: &[Option<u64>],
    within: Option<Within>,
    drawn: &mut HashMap<String, Shape>,
) -> Vec<Result<Swept>> {
    let checks = pairs.iter().map(|pair| pair.check + 1).max().unwrap_or(0);
    let decided: Arc<[AtomicUsize]> = (0..checks).map(|_| AtomicUsize::new(usize::MAX)).collect();
    let mut todo: Vec<(usize, &Pair)> = pairs.iter().enumerate().zip(&kept).filter(|(_, kept)| kept.is_none()).map(|(unit, _)| unit).collect();
    for (pair, kept) in pairs.iter().zip(&kept) {
        if kept.as_ref().is_some_and(Swept::decides) {
            decided[pair.check].fetch_min(pair.index, std::sync::atomic::Ordering::Relaxed);
        }
    }
    // Each body meshed afresh on a copy of its own, so its pieces are its
    // shape's alone, whatever mesh it carries for the window or an export;
    // the caller keeps the copies, and the ones it lacks are meshed side by side.
    let mut missing: Vec<&str> = Vec::new();
    for name in todo.iter().flat_map(|(_, pair)| pair.bodies()) {
        if !drawn.contains_key(name) && !missing.contains(&name) && body_of(part, name).is_ok() {
            missing.push(name);
        }
    }
    let settings = opencascade::mesh::MeshSettings { deflection: SHOWN_DEFLECTION_MM, ..Default::default() };
    // A finished shape is only read here, and OCCT reads one from many threads: docs/DEV_GOTCHAS.md, "A sweep reads one shape from every core".
    struct Read<'a>(&'a BuiltPart);
    unsafe impl Sync for Read<'_> {}
    impl Read<'_> {
        fn drawn(&self, name: &str, settings: &opencascade::mesh::MeshSettings) -> std::result::Result<Shape, String> {
            let copy = body_of(self.0, name).map_err(|e| e.to_string())?.bare_copy()?;
            copy.mesh_with(settings)?;
            Ok(copy)
        }
    }
    // Each thread meshes a copy of its own, and a copy shares no topology with any other.
    struct Sent(std::result::Result<Shape, String>);
    unsafe impl Send for Sent {}
    let reading = Read(part);
    let meshed = parcad_core::par::map_with(&missing, || (), |_, name| Sent(reading.drawn(name, &settings)));
    let mut unmeshed: HashMap<&str, String> = HashMap::new();
    for (name, Sent(copy)) in missing.iter().zip(meshed) {
        match copy {
            Ok(copy) => {
                drawn.insert((*name).to_owned(), copy);
            }
            Err(why) => {
                unmeshed.insert(name, why);
            }
        }
    }
    let drawn: &HashMap<String, Shape> = drawn;
    struct Sweeping<'a>(&'a BuiltPart, &'a HashMap<String, Shape>, &'a HashMap<&'a str, String>);
    unsafe impl Sync for Sweeping<'_> {}
    impl Sweeping<'_> {
        fn sweep(&self, pair: &Pair, stop: Stop) -> Result<Swept> {
            let copy_of = |name: &str| -> Result<Shape> {
                body_of(self.0, name)?;
                if let Some(why) = self.2.get(name) {
                    bail!("the kernel could not mesh body \"{name}\" afresh to sweep it: {why}");
                }
                self.1[name].private_copy().map_err(|why| anyhow::anyhow!("the kernel could not copy body \"{name}\" to sweep it: {why}"))
            };
            let swept = sweep_pair(&copy_of, pair, &stop);
            if swept.as_ref().map_or(true, Swept::decides) {
                stop.decide();
            }
            swept
        }
    }
    let part = Sweeping(part, drawn, &unmeshed);
    let first = todo
        .iter()
        .find(|(_, pair)| decided[pair.check].load(std::sync::atomic::Ordering::Relaxed) >= pair.index)
        .map(|(unit, _)| *unit);
    todo.sort_by_key(|(unit, _)| took[*unit].map(std::cmp::Reverse));
    let swept = parcad_core::par::map_with(&todo, || (), |_, (unit, pair)| {
        let first = first == Some(*unit);
        // A unit that took longer last time than the request has left would be stopped anyway.
        let late = |within: Within| took[*unit].is_some_and(|ms| Instant::now() + Duration::from_millis(ms) > within.soft);
        if !first && within.is_some_and(late) {
            return Err(OutOfTime.into());
        }
        part.sweep(pair, Stop { decided: decided.clone(), check: pair.check, index: pair.index, within, first })
    });
    let mut fresh: Vec<Option<Result<Swept>>> = (0..pairs.len()).map(|_| None).collect();
    for ((unit, _), swept) in todo.iter().zip(swept) {
        fresh[*unit] = Some(swept);
    }
    kept.into_iter().zip(fresh).map(|(kept, fresh)| kept.map_or_else(|| fresh.expect("a sweep for every unit not kept"), Ok)).collect()
}

/// One unit swept on copies `copy_of` makes of its two bodies.
fn sweep_pair(copy_of: &dyn Fn(&str) -> Result<Shape>, pair: &Pair, stop: &Stop) -> Result<Swept> {
    stop.reached()?;
    let started = Instant::now();
    match pair.of {
        Of::Motion { spec, against } => {
            let relative = Relative::Single(Frame::new(&spec.motion));
            let unit = match spec.motion {
                Motion::Turn { .. } => Unit::Degrees,
                Motion::Slide { .. } => Unit::Mm,
            };
            let mut sweep = Sweep {
                moving: Body::new(&spec.body, &copy_of(&spec.body)?, &relative, Side::Moving)?,
                relative,
                range: pair.span.of_range(spec.motion.range()),
                unit,
                measurements: 0,
                spent: 0,
                stop: Some(stop),
            };
            let fixed = Body::new(against, &copy_of(against)?, &sweep.relative, Side::Fixed)?;
            let found = match spec.reading {
                MotionReading::Clear { at_least_mm } => Found::Clear(sweep.clear(&fixed, at_least_mm)?, sweep.measurements),
                MotionReading::Catches { deeper_than_mm } => Found::Caught(sweep.catches(&fixed, deeper_than_mm)?, sweep.measurements),
            };
            Ok(Swept { found, ms: started.elapsed().as_millis() as u64 })
        }
        Of::Mechanism { linkage, check, pair: [a, b] } => {
            let (mut sweep, fixed) = pair_sweep(copy_of, linkage, [a, b], pair.span, stop)?;
            let found = match check {
                MechanismCheck::Moves { at_least_mm, .. } => {
                    let clear = sweep.clear(&fixed, *at_least_mm)?;
                    Found::Moves {
                        least: clear.least.as_ref().map(|least| sweep.pair_clearance(a, b, least)),
                        certified_above_mm: clear.certified_above_mm,
                        deepest: clear.deepest.as_ref().map(|deep| sweep.pair_interference(a, b, deep)),
                        uncertified: clear.uncertified,
                        measurements: sweep.measurements,
                    }
                }
                MechanismCheck::Pushes { within_mm, .. } => {
                    let pushed = sweep.pushes(&fixed, *within_mm)?;
                    Found::Pushes(MechanismMeasure {
                        widest_gap: pushed.widest.map(|gap| sweep.pair_clearance(a, b, &gap)),
                        deepest: pushed.deepest.map(|deep| sweep.pair_interference(a, b, &deep)),
                        certified_gap_below_mm: pushed.certified_gap_below_mm,
                        certified_depth_below_mm: pushed.certified_depth_below_mm,
                        uncertified: pushed.uncertified,
                        measurements: sweep.measurements,
                        ..MechanismMeasure::default()
                    })
                }
            };
            Ok(Swept { found, ms: started.elapsed().as_millis() as u64 })
        }
    }
}

/// What [`fold`] makes of the pairs' sweeps.
pub enum Folded {
    /// Every check's measure, motion checks first, in the order asked.
    Measured(Vec<MotionMeasure>, Vec<MechanismMeasure>),
    /// A pair some check reads was not in: of the pairs the checks read, as
    /// far as the fold could tell, `swept` were.
    Waiting { swept: usize, of: usize },
}

/// How far a fold got through the pairs the checks read.
#[derive(Default)]
struct Tally {
    swept: usize,
    of: usize,
    waiting: bool,
}

impl Tally {
    /// One check's pairs in order, each handed to `read` until one decides
    /// the check (`read` says so); false when a pair it reads was not in.
    fn read(&mut self, found: Vec<(Span, Result<Swept>)>, mut read: impl FnMut(Found, Span) -> bool) -> Result<bool> {
        let count = found.len();
        let mut units = found.into_iter().enumerate();
        while let Some((at, (span, found))) = units.next() {
            match found {
                Ok(Swept { found, .. }) => {
                    self.of += 1;
                    self.swept += 1;
                    if read(found, span) {
                        return Ok(true);
                    }
                }
                Err(e) if e.is::<OutOfTime>() => {
                    // What follows may yet be read, unless this unit decides the check: count it all.
                    self.of += count - at;
                    self.swept += units.by_ref().filter(|(_, (_, found))| found.is_ok()).count();
                    self.waiting = true;
                    return Ok(false);
                }
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }
}

/// Each motion check's and mechanism check's measure, from its pairs' sweeps
/// in the order [`pairs`] gave them: a check's pairs are read in the order it
/// names its bodies, and the first that hits or cannot be held decides it —
/// the pairs after it are not read, nor anything they failed with. A check
/// whose pairs are not all in has no measure yet, and then neither has any.
pub fn fold(specs: &[MotionSpec], mechanisms: &[MechanismSpec], pairs: &[Pair], swept: Vec<Result<Swept>>) -> Result<Folded> {
    let mechanism_checks: Vec<&MechanismCheck> = mechanisms.iter().flat_map(|spec| &spec.checks).collect();
    let mut units = vec![0; specs.len() + mechanism_checks.len()];
    for pair in pairs {
        units[pair.check] += 1;
    }
    let mut swept = pairs.iter().map(|pair| pair.span).zip(swept);
    let mut take = |check: usize| -> Vec<(Span, Result<Swept>)> { swept.by_ref().take(units[check]).collect() };
    let mut tally = Tally::default();
    let mut motions = Vec::new();
    for (check, spec) in specs.iter().enumerate() {
        let mut out = MotionMeasure {
            body: spec.body.clone(),
            motion: spec.motion.clone(),
            least: None,
            certified_above_mm: None,
            deepest: None,
            certified_below_mm: None,
            uncertified: None,
            measurements: 0,
        };
        if matches!(spec.reading, MotionReading::Catches { .. }) && spec.against.len() != 1 {
            bail!("a catches reading names one body to catch, not {}", spec.against.len());
        }
        let mut certified: Option<f64> = None;
        // The least clearance of the pair whose spans are being read, put
        // with the check's at its last span: a pair that hits reports no
        // clearance of its own, as one sweep of its whole range does not.
        let mut pair_least: Option<MotionClearance> = None;
        let nearer = |least: &mut Option<MotionClearance>, found: Option<MotionClearance>| {
            if let Some(found) = found {
                if least.as_ref().is_none_or(|have| found.clearance_mm < have.clearance_mm) {
                    *least = Some(found);
                }
            }
        };
        let complete = tally.read(take(check), |found, span| match found {
            Found::Clear(clear, measurements) => {
                out.measurements += measurements;
                if span.at == 0 {
                    pair_least = None;
                }
                nearer(&mut pair_least, clear.least);
                if clear.deepest.is_some() || clear.uncertified.is_some() {
                    if clear.deepest.is_some() {
                        pair_least = None;
                    }
                    nearer(&mut out.least, pair_least.take());
                    out.deepest = clear.deepest;
                    out.uncertified = clear.uncertified;
                    certified = None;
                    return true;
                }
                if span.at + 1 == span.of {
                    nearer(&mut out.least, pair_least.take());
                }
                certified = Some(certified.map_or(clear.certified_above_mm, |c: f64| c.min(clear.certified_above_mm)));
                false
            }
            Found::Caught(caught, measurements) => {
                out.measurements += measurements;
                out.deepest = caught.deepest;
                out.certified_below_mm = caught.certified_below_mm;
                out.uncertified = caught.uncertified;
                false
            }
            Found::Moves { .. } | Found::Pushes(_) => unreachable!("a motion check's pairs are motion sweeps"),
        })?;
        out.certified_above_mm = certified;
        if complete {
            motions.push(out);
        }
    }
    let mut measured = Vec::new();
    for (offset, check) in mechanism_checks.iter().enumerate() {
        let mut out = MechanismMeasure::default();
        let mut certified: Option<f64> = None;
        // As for a turns check: a pair that hits reports no clearance of its own.
        let mut pair_least: Option<PairClearance> = None;
        let nearer = |least: &mut Option<PairClearance>, found: Option<PairClearance>| {
            if let Some(found) = found {
                if least.as_ref().is_none_or(|have| found.clearance_mm < have.clearance_mm) {
                    *least = Some(found);
                }
            }
        };
        let complete = tally.read(take(specs.len() + offset), |found, span| match found {
            Found::Moves { least, certified_above_mm, deepest, uncertified, measurements } => {
                out.measurements += measurements;
                if span.at == 0 {
                    pair_least = None;
                }
                nearer(&mut pair_least, least);
                if deepest.is_some() || uncertified.is_some() {
                    if deepest.is_some() {
                        pair_least = None;
                    }
                    nearer(&mut out.least, pair_least.take());
                    out.deepest = deepest;
                    out.uncertified = uncertified;
                    certified = None;
                    return true;
                }
                if span.at + 1 == span.of {
                    nearer(&mut out.least, pair_least.take());
                }
                certified = Some(certified.map_or(certified_above_mm, |c: f64| c.min(certified_above_mm)));
                false
            }
            Found::Pushes(pushed) => {
                out = pushed;
                false
            }
            Found::Clear(..) | Found::Caught(..) => unreachable!("a mechanism check's pairs are mechanism sweeps"),
        })?;
        if let MechanismCheck::Moves { .. } = check {
            out.certified_above_mm = certified;
        }
        if complete {
            measured.push(out);
        }
    }
    Ok(if tally.waiting { Folded::Waiting { swept: tally.swept, of: tally.of } } else { Folded::Measured(motions, measured) })
}

/// Measure every motion in `specs` on the part's finished bodies, keeping
/// nothing.
pub fn measure(part: &BuiltPart, specs: &[MotionSpec]) -> Result<Vec<MotionMeasure>> {
    let pairs = pairs(part, specs, &[]);
    let kept = vec![None; pairs.len()];
    match fold(specs, &[], &pairs, sweep(part, &pairs, kept, &vec![None; pairs.len()], None, &mut HashMap::new()))? {
        Folded::Measured(motions, _) => Ok(motions),
        Folded::Waiting { .. } => unreachable!("a sweep with no deadline finishes every pair"),
    }
}

/// Measure every check of each mechanism on the part's finished bodies, each
/// pair swept along the drive, keeping nothing.
pub fn measure_mechanisms(part: &BuiltPart, specs: &[MechanismSpec]) -> Result<Vec<MechanismMeasure>> {
    let pairs = pairs(part, &[], specs);
    let kept = vec![None; pairs.len()];
    match fold(&[], specs, &pairs, sweep(part, &pairs, kept, &vec![None; pairs.len()], None, &mut HashMap::new()))? {
        Folded::Measured(_, mechanism) => Ok(mechanism),
        Folded::Waiting { .. } => unreachable!("a sweep with no deadline finishes every pair"),
    }
}

fn body_of<'a>(part: &'a BuiltPart, name: &str) -> Result<&'a Shape> {
    match part.bodies.iter().find(|b| b.name == name) {
        Some(b) => Ok(&b.shape),
        None => bail!(
            "no body named \"{name}\" to measure a motion on; the part's bodies are {}",
            part.bodies.iter().map(|b| format!("\"{}\"", b.name)).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// The sweep for one pair of a mechanism: in the one joint's own frame when
/// exactly one joint lies between the two, where footprints hold, else both
/// on their chains along the drive. Returns the sweep with `a` or `b` as its
/// moving body, and the other as the body to sweep against.
fn pair_sweep<'a>(
    shape_of: &dyn Fn(&str) -> Result<Shape>,
    linkage: &Linkage,
    [a, b]: [&str; 2],
    span: Span,
    stop: &'a Stop,
) -> Result<(Sweep<'a>, Body)> {
    let (relative, moving, fixed, range, unit) = match joint_between(linkage, a, b) {
        Some(JointBetween { joint, moving, fixed, motion }) => {
            let (kinematics, unit) = match motion {
                Motion::Turn { axis, at, .. } => (Kinematics::Turn { axis: DVec3::from_array(axis), at: DVec3::from_array(at) }, Unit::Degrees),
                Motion::Slide { direction, .. } => (Kinematics::Slide { direction: DVec3::from_array(direction) }, Unit::Mm),
            };
            let range = span.of_range(motion.range());
            (Relative::Joint { frame: Frame::of(kinematics), linkage: linkage.clone(), joint, fixed: fixed.to_owned() }, moving, fixed, range, unit)
        }
        None => {
            let coupled = Coupled { linkage: linkage.clone(), moving: Chain::of(linkage, a), fixed: Chain::of(linkage, b) };
            (Relative::Coupled(coupled), a, b, linkage.drive, Unit::Drive)
        }
    };
    let sweep = Sweep {
        moving: Body::new(moving, &shape_of(moving)?, &relative, Side::Moving)?,
        relative,
        range,
        unit,
        measurements: 0,
        spent: 0,
        stop: Some(stop),
    };
    let fixed = Body::new(fixed, &shape_of(fixed)?, &sweep.relative, Side::Fixed)?;
    Ok((sweep, fixed))
}

/// How the pair's relative pose follows the sweep's parameter.
enum Relative {
    /// The moving body turns or slides against bodies that stay as drawn;
    /// the parameter is degrees or mm.
    Single(Frame),
    /// One joint of a mechanism between the two: the same single motion in
    /// the fixed body's frame, the parameter the joint's value, and the
    /// linkage to put a result back at a drive value in the part's frame.
    Joint { frame: Frame, linkage: Linkage, joint: usize, fixed: String },
    /// Both bodies on chains of their own; the parameter is the drive.
    Coupled(Coupled),
}

struct Coupled {
    linkage: Linkage,
    moving: Chain,
    fixed: Chain,
}

/// Which body of a pair a [`Body`] is, for the extents it needs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Moving,
    Fixed,
}

impl Relative {
    /// The frame footprints are read in, when the relative motion has one.
    fn frame(&self) -> Option<&Frame> {
        match self {
            Relative::Single(frame) | Relative::Joint { frame, .. } => Some(frame),
            Relative::Coupled(_) => None,
        }
    }

    /// The chain whose speeds bound a body's pieces, when both move.
    fn chain(&self, side: Side) -> Option<&Chain> {
        match (self, side) {
            (Relative::Coupled(c), Side::Moving) => Some(&c.moving),
            (Relative::Coupled(c), Side::Fixed) => Some(&c.fixed),
            _ => None,
        }
    }

    /// Whether a piece's footprint holds for the whole range, so the pieces
    /// it is posed against need choosing once.
    fn invariant(&self) -> bool {
        self.frame().is_some()
    }

    /// The transforms of the moving body and the fixed body at parameter `t`.
    fn affines(&self, t: f64) -> [DAffine3; 2] {
        match self {
            Relative::Single(frame) | Relative::Joint { frame, .. } => [frame.affine(t), DAffine3::IDENTITY],
            Relative::Coupled(c) => [affine(c.linkage.pose_matrix(&c.moving.body, t)), affine(c.linkage.pose_matrix(&c.fixed.body, t))],
        }
    }

    /// The moving body's shape at parameter `t`.
    fn pose(&self, shape: &Shape, t: f64) -> Shape {
        match self {
            Relative::Single(frame) | Relative::Joint { frame, .. } => frame.pose(shape, t),
            Relative::Coupled(_) => posed(shape, self.affines(t)[0]),
        }
    }

    /// The fixed body's shape at parameter `t`: as drawn unless it moves too.
    fn pose_fixed(&self, shape: &Shape, t: f64) -> Shape {
        match self {
            Relative::Coupled(_) => posed(shape, self.affines(t)[1]),
            _ => shape.clone(),
        }
    }

    /// The drive value a parameter stands for.
    fn drive_of(&self, t: f64) -> f64 {
        match self {
            Relative::Joint { linkage, joint, .. } => linkage.drive_at(*joint, t),
            _ => t,
        }
    }

    /// A point measured in the sweep's frame at parameter `t`, in the part's
    /// frame at the drive value it stands for.
    fn to_part_frame(&self, p: [f64; 3], t: f64) -> [f64; 3] {
        match self {
            Relative::Joint { linkage, joint, fixed, .. } => {
                affine(linkage.pose_matrix(fixed, linkage.drive_at(*joint, t))).transform_point3(DVec3::from_array(p)).to_array()
            }
            _ => p,
        }
    }
}

/// A row-major 4×4 pose as glam applies it.
fn affine(pose: Pose) -> DAffine3 {
    DAffine3::from_mat4(DMat4::from_cols_array(&pose).transpose())
}

/// A shape under a rigid transform: its rotation about the origin, then its
/// translation, which is what the kernel's own transform takes in two steps.
fn posed(shape: &Shape, by: DAffine3) -> Shape {
    let (axis, angle) = DQuat::from_mat3(&by.matrix3).to_axis_angle();
    let turned = if angle.abs() > 1e-15 { shape.rotated(DVec3::ZERO, axis, angle) } else { shape.clone() };
    if by.translation.length() > 1e-15 { turned.translated(by.translation) } else { turned }
}

/// How the sweep's parameter is written in a sentence.
#[derive(Clone, Copy)]
enum Unit {
    Degrees,
    Mm,
    Drive,
}

impl Unit {
    fn at(self, t: f64) -> String {
        match self {
            Unit::Degrees => format!("{}°", round(t)),
            Unit::Mm => format!("{} mm", round(t)),
            Unit::Drive => format!("drive {}", round(t)),
        }
    }
}

/// The joints that move one body of a mechanism, nearest first, as the
/// speed bound reads them: how far each can carry a point per unit of drive.
struct Chain {
    body: String,
    joints: Vec<ChainJoint>,
}

struct ChainJoint {
    index: usize,
    /// The axis and a point on it for a turn; `None` for a slide.
    turn: Option<(DVec3, DVec3)>,
    /// The furthest the joint's value gets from the drawn pose: radians for
    /// a turn, mm for a slide. Bounds what the joints nearer the body can
    /// have moved a point before this one turns it.
    excursion: f64,
}

impl Chain {
    fn of(linkage: &Linkage, body: &str) -> Self {
        let joints = linkage
            .chain(body)
            .into_iter()
            .map(|index| {
                let j = &linkage.joints[index];
                let axis = DVec3::from_array(j.axis.expect("a chain holds turns and slides only"));
                let (turn, excursion) = match j.kind {
                    JointKind::Turn => (Some((axis, DVec3::from_array(j.at.unwrap_or([0.0; 3])))), linkage.excursion(index).to_radians()),
                    _ => (None, linkage.excursion(index)),
                };
                ChainJoint { index, turn, excursion }
            })
            .collect();
        Self { body: body.to_owned(), joints }
    }

    /// Per joint of the chain, how far a point of the piece can be from the
    /// joint's axis when the joint turns it: the furthest of `points` as
    /// drawn, plus `margin`, plus whatever the joints nearer the body may
    /// already have moved it; 1 for a slide, which carries every point the
    /// same distance.
    fn radii(&self, points: &[DVec3], margin: f64) -> Vec<f64> {
        let mut below = 0.0;
        let mut radii = Vec::with_capacity(self.joints.len());
        for joint in &self.joints {
            match joint.turn {
                Some((axis, at)) => {
                    let furthest = points.iter().map(|p| (*p - at).reject_from(axis).length()).fold(0.0, f64::max);
                    let reach = furthest + margin + below;
                    radii.push(reach);
                    below += reach * joint.excursion;
                }
                None => {
                    radii.push(1.0);
                    below += joint.excursion;
                }
            }
        }
        radii
    }

    /// How far a point with these radii can move per unit of drive anywhere
    /// between `lo` and `hi`: each joint's steepest rate there times the
    /// point's reach about it.
    fn speed(&self, linkage: &Linkage, radii: &[f64], lo: f64, hi: f64) -> f64 {
        self.joints
            .iter()
            .zip(radii)
            .map(|(joint, radius)| {
                let rate = linkage.rate(joint.index, lo, hi);
                radius * if joint.turn.is_some() { rate.to_radians() } else { rate }
            })
            .sum()
    }
}

/// The motion's own coordinates: the posing transform, and the frame in
/// which footprints are read — the axis or direction along +X.
#[derive(Clone, Copy)]
struct Frame {
    motion: Kinematics,
    /// Takes a world point to the frame: `basis * (p - origin)`.
    basis: DMat3,
    origin: DVec3,
}

#[derive(Clone, Copy)]
enum Kinematics {
    Turn { axis: DVec3, at: DVec3 },
    Slide { direction: DVec3 },
}

impl Frame {
    fn new(motion: &Motion) -> Self {
        Self::of(match motion {
            Motion::Turn { axis, at, .. } => Kinematics::Turn { axis: DVec3::from_array(*axis), at: DVec3::from_array(*at) },
            Motion::Slide { direction, .. } => Kinematics::Slide { direction: DVec3::from_array(*direction) },
        })
    }

    fn of(motion: Kinematics) -> Self {
        let (motion, along, origin) = match motion {
            Kinematics::Turn { axis, at } => {
                let axis = axis.normalize();
                (Kinematics::Turn { axis, at }, axis, at)
            }
            Kinematics::Slide { direction } => {
                let direction = direction.normalize();
                (Kinematics::Slide { direction }, direction, DVec3::ZERO)
            }
        };
        let cross = along.cross(DVec3::X);
        let basis = if cross.length() < 1e-12 {
            if along.dot(DVec3::X) < 0.0 { DMat3::from_axis_angle(DVec3::Y, std::f64::consts::PI) } else { DMat3::IDENTITY }
        } else {
            DMat3::from_quat(DQuat::from_axis_angle(cross.normalize(), cross.length().atan2(along.dot(DVec3::X))))
        };
        Self { motion, basis, origin }
    }

    /// The line it turns about; a slide has none.
    fn axis(&self) -> Option<Axis> {
        match self.motion {
            Kinematics::Turn { axis, at } => Some(Axis { at, along: axis }),
            Kinematics::Slide { .. } => None,
        }
    }

    /// The shape at parameter `t`: degrees of turn, or mm of slide.
    fn pose(&self, shape: &Shape, t: f64) -> Shape {
        match self.motion {
            Kinematics::Turn { axis, at } => shape.rotated(at, axis, t.to_radians()),
            Kinematics::Slide { direction } => shape.translated(direction * t),
        }
    }

    /// The same motion in closed form, for points.
    fn affine(&self, t: f64) -> DAffine3 {
        match self.motion {
            Kinematics::Turn { axis, at } => {
                DAffine3::from_translation(at) * DAffine3::from_axis_angle(axis, t.to_radians()) * DAffine3::from_translation(-at)
            }
            Kinematics::Slide { direction } => DAffine3::from_translation(direction * t),
        }
    }

    fn local(&self, p: DVec3) -> DVec3 {
        self.basis * (p - self.origin)
    }

    /// The footprint of a box in frame coordinates, and the reach of its
    /// furthest point.
    fn footprint_of_box(&self, lo: DVec3, hi: DVec3) -> (Rect, f64) {
        let across = Rect { lo: DVec2::new(lo.y, lo.z), hi: DVec2::new(hi.y, hi.z) };
        match self.motion {
            Kinematics::Turn { .. } => {
                let [nearest, farthest] = across.radii();
                (Rect { lo: DVec2::new(lo.x, nearest), hi: DVec2::new(hi.x, farthest) }, farthest.to_radians())
            }
            Kinematics::Slide { .. } => (across, 1.0),
        }
    }

    /// The footprint of a triangle, exact: along the axis and in radius for
    /// a turn — the nearest radius being that of the triangle itself, not of
    /// its box — or its projection across a slide.
    fn footprint_of_triangle(&self, tri: [DVec3; 3]) -> (Rect, f64) {
        let local = tri.map(|p| self.local(p));
        let (lo, hi) = local
            .iter()
            .fold((DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        match self.motion {
            Kinematics::Turn { .. } => {
                let flat = local.map(|p| DVec2::new(p.y, p.z));
                let nearest = distance_to_triangle(DVec2::ZERO, flat);
                let farthest = flat.iter().map(|p| p.length()).fold(0.0, f64::max);
                (Rect { lo: DVec2::new(lo.x, nearest), hi: DVec2::new(hi.x, farthest) }, farthest.to_radians())
            }
            Kinematics::Slide { .. } => (Rect { lo: DVec2::new(lo.y, lo.z), hi: DVec2::new(hi.y, hi.z) }, 1.0),
        }
    }

    /// A whole shape's footprint from its exact bounds, and the reach of its
    /// furthest point.
    fn footprint_of_shape(&self, shape: &Shape) -> Option<(Rect, f64)> {
        let aligned = shape.translated(-self.origin);
        let (axis, angle) = DQuat::from_mat3(&self.basis).to_axis_angle();
        let aligned = if angle.abs() > 1e-12 { aligned.rotated(DVec3::ZERO, axis, angle) } else { aligned };
        let (lo, hi) = aligned.bounds_optimal()?;
        Some(self.footprint_of_box(lo, hi))
    }

    /// A curved face's footprint from its triangulation's nodes, which lie on
    /// the surface: the surface itself stays within the mesher's deflection
    /// of the triangles, and a chord sags inward by at most that much, so
    /// the band is the nodes' grown by it. For a cylinder coaxial with a
    /// turn's axis the band is three deflections wide, which is the whole of
    /// why a pin in its bore is proven apart without being posed once.
    fn footprint_of_nodes<'a>(&self, nodes: impl Iterator<Item = &'a DVec3>) -> Option<(Rect, f64)> {
        let d = SHOWN_DEFLECTION_MM;
        let mut seen = false;
        let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        let (mut nearest, mut farthest) = (f64::INFINITY, 0.0f64);
        for p in nodes.map(|p| self.local(*p)) {
            seen = true;
            lo = lo.min(p);
            hi = hi.max(p);
            let radius = DVec2::new(p.y, p.z).length();
            nearest = nearest.min(radius);
            farthest = farthest.max(radius);
        }
        if !seen {
            return None;
        }
        Some(match self.motion {
            Kinematics::Turn { .. } => (
                Rect { lo: DVec2::new(lo.x - d, (nearest - 2.0 * d).max(0.0)), hi: DVec2::new(hi.x + d, farthest + d) },
                (farthest + d).to_radians(),
            ),
            Kinematics::Slide { .. } => (Rect { lo: DVec2::new(lo.y - d, lo.z - d), hi: DVec2::new(hi.y + d, hi.z + d) }, 1.0),
        })
    }
}

/// An axis-aligned rectangle in the frame's two invariant coordinates: what
/// a piece keeps through the motion. Two points are never nearer than the
/// rectangles they lie in.
#[derive(Clone, Copy, Debug)]
struct Rect {
    lo: DVec2,
    hi: DVec2,
}

impl Rect {
    fn distance(&self, other: &Rect) -> f64 {
        (self.lo - other.hi).max(other.lo - self.hi).max(DVec2::ZERO).length()
    }

    fn grown(&self, by: f64) -> Rect {
        Rect { lo: self.lo - DVec2::splat(by), hi: self.hi + DVec2::splat(by) }
    }

    /// The least and greatest distance from the origin to a point of this
    /// rectangle: the band of radii a turn keeps a box in.
    fn radii(&self) -> [f64; 2] {
        let nearest = DVec2::ZERO.max(self.lo).min(self.hi);
        let farthest = self.lo.abs().max(self.hi.abs());
        [nearest.length(), farthest.length()]
    }
}

/// An axis-aligned box in the part's frame.
#[derive(Clone, Copy, Debug)]
struct Box3 {
    lo: DVec3,
    hi: DVec3,
}

impl Box3 {
    fn of(points: impl Iterator<Item = DVec3>) -> Self {
        let (lo, hi) =
            points.fold((DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(p), hi.max(p)));
        Self { lo, hi }
    }

    fn corners(&self) -> [DVec3; 8] {
        let (l, h) = (self.lo, self.hi);
        [
            DVec3::new(l.x, l.y, l.z),
            DVec3::new(h.x, l.y, l.z),
            DVec3::new(l.x, h.y, l.z),
            DVec3::new(h.x, h.y, l.z),
            DVec3::new(l.x, l.y, h.z),
            DVec3::new(h.x, l.y, h.z),
            DVec3::new(l.x, h.y, h.z),
            DVec3::new(h.x, h.y, h.z),
        ]
    }

    fn grown(&self, by: f64) -> Self {
        Self { lo: self.lo - DVec3::splat(by), hi: self.hi + DVec3::splat(by) }
    }

    /// The box holding this one under a rigid transform.
    fn posed(&self, by: DAffine3) -> Self {
        Self::of(self.corners().into_iter().map(|c| by.transform_point3(c)))
    }

    fn distance(&self, other: &Self) -> f64 {
        (self.lo - other.hi).max(other.lo - self.hi).max(DVec3::ZERO).length()
    }
}

/// The distance from a point to a triangle in the plane: zero inside it.
fn distance_to_triangle(p: DVec2, [a, b, c]: [DVec2; 3]) -> f64 {
    let side = |u: DVec2, v: DVec2| (v - u).perp_dot(p - u);
    let (sab, sbc, sca) = (side(a, b), side(b, c), side(c, a));
    if (sab >= 0.0 && sbc >= 0.0 && sca >= 0.0) || (sab <= 0.0 && sbc <= 0.0 && sca <= 0.0) {
        return 0.0;
    }
    let to_segment = |u: DVec2, v: DVec2| {
        let d = v - u;
        let t = if d.length_squared() > 0.0 { ((p - u).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        (u + d * t - p).length()
    };
    to_segment(a, b).min(to_segment(b, c)).min(to_segment(c, a))
}

/// Split a triangle along its longest edges until none is longer than `max`.
fn split(tri: [DVec3; 3], max: f64, into: &mut Vec<[DVec3; 3]>) {
    let [a, b, c] = tri;
    let lengths = [(b - c).length(), (c - a).length(), (a - b).length()];
    let (longest, length) = lengths.iter().enumerate().fold((0, 0.0), |(i, l), (j, m)| if *m > l { (j, *m) } else { (i, l) });
    if length <= max {
        into.push(tri);
        return;
    }
    // The vertex opposite the longest edge, then the edge's two ends.
    let (apex, u, v) = match longest {
        0 => (a, b, c),
        1 => (b, c, a),
        _ => (c, a, b),
    };
    let mid = 0.5 * (u + v);
    split([apex, u, mid], max, into);
    split([apex, mid, v], max, into);
}

/// Whether every node of a face's triangulation lies in the plane of its
/// first triangle: the nodes of a curved face sit on the curve, and the
/// mesher's 0.01 mm deflection keeps them well off any one plane. A face this
/// misreads — a curved face so narrow its nodes are two lines — still has a
/// curved edge, and so keeps the margin its triangulation needs.
fn coplanar(mesh: &opencascade::mesh::Mesh, run: &opencascade::mesh::FaceRun) -> bool {
    let indices = &mesh.indices[run.start * 3..(run.start + run.count) * 3];
    let Some(first) = indices.chunks_exact(3).find_map(|tri| {
        let [a, b, c] = [mesh.vertices[tri[0]], mesh.vertices[tri[1]], mesh.vertices[tri[2]]];
        let normal = (b - a).cross(c - a);
        (normal.length() > 1e-12).then(|| (a, normal.normalize()))
    }) else {
        return false;
    };
    let (origin, normal) = first;
    indices.iter().all(|&i| (mesh.vertices[i] - origin).dot(normal).abs() <= COPLANAR_MM)
}

/// One unit the sweep poses: an exact sub-triangle of a planar face, or a
/// whole face that is curved, or that a turn leaves where it is.
struct Piece {
    geometry: Geometry,
    extent: Extent,
    /// How far the true face may lie outside this piece: the mesher's
    /// deflection for a planar face with a curved edge, whose triangulation
    /// is inscribed in it; zero for anything exact.
    margin: f64,
    /// Whether the motion leaves it where it is, a whole band about a turn's
    /// axis: nothing measured against it changes from pose to pose.
    still: bool,
    skin: OnceCell<Skin>,
}

impl Piece {
    /// Its triangles as drawn: itself for a triangle, a curved face's mesh
    /// for a curved one, and none for a face the mesher left bare.
    fn triangles(&self) -> &[[DVec3; 3]] {
        match &self.geometry {
            Geometry::Triangle { points, .. } => std::slice::from_ref(points),
            Geometry::Face { triangles, .. } => triangles,
        }
    }

    /// How far its triangles may lie from the shape the kernel measures.
    fn stray(&self) -> f64 {
        match &self.geometry {
            Geometry::Triangle { .. } => 0.0,
            Geometry::Face { .. } => STRAY_MM,
        }
    }

    fn skin(&self) -> &Skin {
        self.skin.get_or_init(|| Skin::of(self.triangles().iter().map(|&points| (points, 0))))
    }
}

/// What bounds a piece's travel, and what the motion cannot change about it.
#[derive(Clone, Debug)]
enum Extent {
    /// Under a single turn or slide: its footprint, and how far its furthest
    /// point moves per unit of the parameter.
    Invariant { footprint: Rect, reach: f64 },
    /// On a chain of joints: its box as drawn, and its reach about each joint
    /// of the chain, which the rates turn into a speed per unit of drive.
    Chained { drawn: Box3, radii: Vec<f64> },
}

impl Extent {
    /// Of a set of points — a triangle's corners, a box's — the true surface
    /// no further than `margin` outside them.
    fn of_points(points: &[DVec3], margin: f64, relative: &Relative, side: Side) -> Self {
        match relative.chain(side) {
            None => {
                let frame = relative.frame().expect("a relative motion is single or coupled");
                let (footprint, reach) = match points {
                    [a, b, c] => frame.footprint_of_triangle([*a, *b, *c]),
                    _ => {
                        let Box3 { lo, hi } = Box3::of(points.iter().copied());
                        frame.footprint_of_box(lo, hi)
                    }
                };
                Extent::Invariant { footprint: footprint.grown(margin), reach: reach + margin.to_radians() }
            }
            Some(chain) => Extent::Chained { drawn: Box3::of(points.iter().copied()).grown(margin), radii: chain.radii(points, margin) },
        }
    }

    fn footprint(&self) -> &Rect {
        match self {
            Extent::Invariant { footprint, .. } => footprint,
            Extent::Chained { .. } => unreachable!("a chained piece has no footprint"),
        }
    }
}

/// A triangle is measured in closed form against another triangle, and goes
/// to the kernel as a face only when the other side is curved.
enum Geometry {
    Triangle { points: [DVec3; 3], face: OnceCell<Shape> },
    Face { shape: Shape, triangles: Vec<[DVec3; 3]> },
}

impl Geometry {
    fn shape(&self) -> &Shape {
        match self {
            Geometry::Face { shape, .. } => shape,
            Geometry::Triangle { points: [a, b, c], face } => face.get_or_init(|| {
                let edges = [Edge::segment(*a, *b), Edge::segment(*b, *c), Edge::segment(*c, *a)];
                Face::from_wire(&Wire::from_edges(edges.iter())).into()
            }),
        }
    }
}

struct Body {
    name: String,
    solid: Shape,
    pieces: Vec<Piece>,
    /// The whole body's extent, which bounds the whole solid's travel.
    extent: Extent,
    /// Every piece's triangles, built once something is measured against them.
    skin: OnceCell<Skin>,
}

impl Body {
    fn new(name: &str, shape: &Shape, relative: &Relative, side: Side) -> Result<Self> {
        let Some((lo, hi)) = shape.bounds_optimal() else {
            bail!("the kernel could not bound body \"{name}\", so nothing can be said about where it moves");
        };
        let whole = Box3 { lo, hi };
        let extent = match relative.frame() {
            Some(frame) => {
                let (_, reach) = frame.footprint_of_shape(shape).unwrap_or_else(|| frame.footprint_of_box(lo, hi));
                Extent::Invariant { footprint: Rect { lo: DVec2::splat(f64::NEG_INFINITY), hi: DVec2::splat(f64::INFINITY) }, reach }
            }
            None => Extent::of_points(&whole.corners(), 0.0, relative, side),
        };
        let axis = relative.frame().and_then(Frame::axis);
        // Meshed by `sweep` before the body was copied: read, never meshed again here.
        let mesh = opencascade::mesh::Mesh::read(shape);
        let mut pieces = Vec::new();
        for (i, face) in shape.faces().enumerate() {
            let run = mesh.faces.iter().find(|run| run.face == i);
            let still = axis.is_some_and(|axis| axis.turns_onto_itself(&face));
            let planar = !still && run.is_some_and(|run| coplanar(&mesh, run));
            if let (true, Some(run)) = (planar, run) {
                let straight = face.edges().all(|edge| {
                    let chord = 0.5 * (edge.start_point() + edge.end_point());
                    (edge.middle().0 - chord).length() <= STRAIGHT_MM
                });
                let margin = if straight { 0.0 } else { SHOWN_DEFLECTION_MM };
                let mut triangles = Vec::new();
                for tri in mesh.indices[run.start * 3..(run.start + run.count) * 3].chunks_exact(3) {
                    split([mesh.vertices[tri[0]], mesh.vertices[tri[1]], mesh.vertices[tri[2]]], PIECE_MM, &mut triangles);
                }
                for tri in triangles {
                    let [a, b, c] = tri;
                    if (b - a).cross(c - a).length() <= 1e-12 {
                        continue;
                    }
                    pieces.push(Piece {
                        geometry: Geometry::Triangle { points: tri, face: OnceCell::new() },
                        extent: Extent::of_points(&tri, margin, relative, side),
                        margin,
                        still: false,
                        skin: OnceCell::new(),
                    });
                }
                continue;
            }
            let face = Shape::from(face);
            let nodes = run.map(|run| &mesh.indices[run.start * 3..(run.start + run.count) * 3]).unwrap_or(&[]);
            let extent = match relative.frame() {
                Some(frame) => {
                    let unbounded = (Rect { lo: DVec2::splat(f64::NEG_INFINITY), hi: DVec2::splat(f64::INFINITY) }, reach_of(&extent));
                    let (footprint, reach) = frame
                        .footprint_of_nodes(nodes.iter().map(|&i| &mesh.vertices[i]))
                        .or_else(|| frame.footprint_of_shape(&face))
                        .unwrap_or(unbounded);
                    Extent::Invariant { footprint, reach }
                }
                None => {
                    // The surface lies within the mesher's deflection of its
                    // triangles, so within that of the nodes' box; the face's
                    // own exact bounds when it has no triangulation.
                    let drawn = if nodes.is_empty() {
                        face.bounds_optimal().map(|(lo, hi)| Box3 { lo, hi }).unwrap_or(whole)
                    } else {
                        Box3::of(nodes.iter().map(|&i| mesh.vertices[i])).grown(SHOWN_DEFLECTION_MM)
                    };
                    Extent::of_points(&drawn.corners(), 0.0, relative, side)
                }
            };
            let triangles = nodes.chunks_exact(3).map(|tri| [mesh.vertices[tri[0]], mesh.vertices[tri[1]], mesh.vertices[tri[2]]]).collect();
            pieces.push(Piece { geometry: Geometry::Face { shape: face, triangles }, extent, margin: 0.0, still, skin: OnceCell::new() });
        }
        Ok(Self { name: name.to_owned(), solid: shape.clone(), pieces, extent, skin: OnceCell::new() })
    }

    fn skin(&self) -> &Skin {
        self.skin.get_or_init(|| {
            Skin::of(self.pieces.iter().enumerate().flat_map(|(i, piece)| piece.triangles().iter().map(move |&points| (points, i))))
        })
    }
}

fn reach_of(extent: &Extent) -> f64 {
    match extent {
        Extent::Invariant { reach, .. } => *reach,
        Extent::Chained { .. } => unreachable!("a chained body has speeds, not a reach"),
    }
}

/// The fixed pieces a step is posed against: a piece is stepped apart against
/// those the motion leaves still and those it does not, since what it measures
/// of the first holds at every pose.
#[derive(Clone, Copy, PartialEq)]
enum Among {
    Still,
    Stirred,
    All,
}

/// One piece of the moving body over one interval of the parameter, and
/// what is known of its clearance there.
struct Step {
    piece: usize,
    among: Among,
    lo: f64,
    hi: f64,
    /// A lower bound on the piece's clearance at every pose of the interval.
    bound: f64,
    /// The fixed pieces this step is posed against: every one whose footprint,
    /// or whose box over the interval, comes nearer than `threshold`. The
    /// rest are proven apart without a pose, the nearest of them at
    /// `excluded`.
    threshold: f64,
    targets: Vec<usize>,
    excluded: f64,
    /// What a measured distance may overstate the true one by: this piece's
    /// margin and the largest among its targets.
    margin: f64,
    /// The clearance measured at the interval's middle, once it has been.
    sampled: Option<f64>,
}

/// Steps by their bound, least first.
struct ByBound(Step);

impl PartialEq for ByBound {
    fn eq(&self, other: &Self) -> bool {
        self.0.bound == other.0.bound
    }
}
impl Eq for ByBound {}
impl PartialOrd for ByBound {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ByBound {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.bound.total_cmp(&self.0.bound)
    }
}

#[derive(Clone)]
struct Clear {
    least: Option<MotionClearance>,
    /// Infinite when nothing of the fixed body comes near at any pose.
    certified_above_mm: f64,
    deepest: Option<MotionInterference>,
    uncertified: Option<String>,
}

#[derive(Clone)]
struct Caught {
    deepest: Option<MotionInterference>,
    certified_below_mm: Option<f64>,
    uncertified: Option<String>,
}

struct Pushed {
    /// The widest the gap was measured, with the pose.
    widest: Option<MotionClearance>,
    deepest: Option<MotionInterference>,
    certified_gap_below_mm: Option<f64>,
    certified_depth_below_mm: Option<f64>,
    uncertified: Option<String>,
}

struct Sweep<'a> {
    relative: Relative,
    moving: Body,
    range: [f64; 2],
    unit: Unit,
    /// Every distance taken, closed-form or kernel.
    measurements: usize,
    /// What the budget has been charged: a kernel measurement is
    /// [`KERNEL_WEIGHT`] closed-form ones.
    spent: usize,
    /// Checked at every measurement; `None` for a sweep nothing else waits on.
    stop: Option<&'a Stop>,
}

impl Sweep<'_> {
    /// Refused once a pair before this one has decided the check.
    fn reached(&self) -> Result<()> {
        self.stop.map_or(Ok(()), Stop::reached)
    }

    /// The exact distance between the moving shape and the fixed one, both
    /// at pose `t`, with the two closest points; infinite when there is
    /// nothing to pose against.
    fn distance(&mut self, moving: &Shape, fixed: &Shape, t: f64, against: &str) -> Result<(f64, [[f64; 3]; 2])> {
        if fixed.faces().count() == 0 {
            return Ok((f64::INFINITY, [[0.0; 3]; 2]));
        }
        self.reached()?;
        self.measurements += 1;
        self.spent += KERNEL_WEIGHT;
        match self.relative.pose(moving, t).least_distance_to(&self.relative.pose_fixed(fixed, t)) {
            Some((d, on_moving, on_fixed)) => Ok((d, [on_moving.to_array(), on_fixed.to_array()])),
            None => bail!("the kernel could not measure the distance between {} and {against} at {}", self.moving.name, self.unit.at(t)),
        }
    }

    /// Which of `targets` could be nearest one moving piece at a pose, and how
    /// near they come at the least, both read off the meshes: `None` where a
    /// face among them carries none to read.
    fn nearby(&self, piece: usize, fixed: &Body, targets: &[usize], t: f64) -> Option<Nearby> {
        let moving = &self.moving.pieces[piece];
        if targets.is_empty() || moving.triangles().is_empty() || targets.iter().any(|&i| fixed.pieces[i].triangles().is_empty()) {
            return None;
        }
        let stray = moving.stray() + targets.iter().map(|&i| fixed.pieces[i].stray()).fold(0.0, f64::max);
        let [pose_a, pose_b] = self.relative.affines(t);
        fixed.skin().nearby(moving.skin(), pose_b.inverse() * pose_a, targets, stray)
    }

    /// The exact distance between one moving piece at a pose and the fixed
    /// pieces it is stepped against, measured against the ones `nearby` could
    /// not rule out. A distance past what the meshes allow says one strays
    /// further than it is taken to, and then every target is measured.
    fn piece_distance(&mut self, piece: usize, fixed: &Body, targets: &[usize], nearby: Option<&Nearby>, t: f64) -> Result<(f64, [[f64; 3]; 2])> {
        let Some(nearby) = nearby else {
            return self.distance_to_pieces(piece, fixed, targets, t);
        };
        let found = self.distance_to_pieces(piece, fixed, &nearby.pieces, t)?;
        if found.0 <= nearby.others_beyond_mm {
            return Ok(found);
        }
        self.distance_to_pieces(piece, fixed, targets, t)
    }

    /// The exact distance between one moving piece at a pose and some of the
    /// fixed pieces: two triangles in closed form, anything with a curved face
    /// through the kernel.
    fn distance_to_pieces(&mut self, piece: usize, fixed: &Body, targets: &[usize], t: f64) -> Result<(f64, [[f64; 3]; 2])> {
        self.reached()?;
        let mut least = (f64::INFINITY, [[0.0; 3]; 2]);
        let [pose_a, pose_b] = self.relative.affines(t);
        match &self.moving.pieces[piece].geometry {
            Geometry::Triangle { points, .. } => {
                let posed = points.map(|p| pose_a.transform_point3(p));
                let mut curved = Vec::new();
                for &i in targets {
                    match &fixed.pieces[i].geometry {
                        Geometry::Triangle { points: other, .. } => {
                            self.measurements += 1;
                            self.spent += 1;
                            let (d, on_moving, on_fixed) = triangle_distance(posed, other.map(|p| pose_b.transform_point3(p)));
                            if d < least.0 {
                                least = (d, [on_moving.to_array(), on_fixed.to_array()]);
                            }
                        }
                        Geometry::Face { shape, .. } => curved.push(shape),
                    }
                }
                if !curved.is_empty() {
                    let own = self.moving.pieces[piece].geometry.shape().clone();
                    let posed: Vec<Shape> = curved.iter().map(|shape| self.relative.pose_fixed(shape, t)).collect();
                    let compound: Shape = Compound::from_shapes(posed.iter()).into();
                    let found = self.distance_to_posed(&own, &compound, t, &fixed.name)?;
                    if found.0 < least.0 {
                        least = found;
                    }
                }
            }
            Geometry::Face { shape, .. } => {
                let shape = shape.clone();
                let posed: Vec<Shape> = targets.iter().map(|&i| self.relative.pose_fixed(fixed.pieces[i].geometry.shape(), t)).collect();
                let compound: Shape = Compound::from_shapes(posed.iter()).into();
                least = self.distance_to_posed(&shape, &compound, t, &fixed.name)?;
            }
        }
        Ok(least)
    }

    /// [`Sweep::distance`] against pieces already at their pose.
    fn distance_to_posed(&mut self, moving: &Shape, posed: &Shape, t: f64, against: &str) -> Result<(f64, [[f64; 3]; 2])> {
        if posed.faces().count() == 0 {
            return Ok((f64::INFINITY, [[0.0; 3]; 2]));
        }
        self.measurements += 1;
        self.spent += KERNEL_WEIGHT;
        match self.relative.pose(moving, t).least_distance_to(posed) {
            Some((d, on_moving, on_fixed)) => Ok((d, [on_moving.to_array(), on_fixed.to_array()])),
            None => bail!("the kernel could not measure the distance between {} and {against} at {}", self.moving.name, self.unit.at(t)),
        }
    }

    /// How deep the moving body reaches into `fixed` at pose `t` — zero when
    /// they only touch — and where.
    fn depth(&mut self, fixed: &Body, t: f64) -> Result<MotionInterference> {
        self.reached()?;
        self.measurements += 1;
        self.spent += DEPTH_WEIGHT;
        let fit = backend::fit_between(&self.relative.pose(&self.moving.solid, t), &self.relative.pose_fixed(&fixed.solid, t))?;
        let (depth_mm, deepest_mm) = match (fit.depth_mm, fit.deepest_mm) {
            (Some(depth), Some(at)) => (depth, at),
            _ => (0.0, fit.closest_mm.map_or([0.0; 3], |[on_moving, _]| on_moving)),
        };
        Ok(MotionInterference { depth_mm, at: t, against: fixed.name.clone(), deepest_mm, touches_from: None })
    }

    /// How far a piece's furthest point can move across half of `[lo, hi]`,
    /// together with the furthest any of `targets` can: the slack a distance
    /// measured at the middle is good for.
    fn slack(&self, piece: &Piece, targets: &[usize], fixed: &Body, lo: f64, hi: f64) -> f64 {
        let half = 0.5 * (hi - lo).abs();
        match &self.relative {
            Relative::Coupled(c) => {
                let speed = |extent: &Extent, chain: &Chain| match extent {
                    Extent::Chained { radii, .. } => chain.speed(&c.linkage, radii, lo, hi),
                    Extent::Invariant { .. } => unreachable!("a coupled sweep has chained pieces"),
                };
                let own = speed(&piece.extent, &c.moving);
                let theirs = targets.iter().map(|&i| speed(&fixed.pieces[i].extent, &c.fixed)).fold(0.0, f64::max);
                (own + theirs) * half
            }
            _ => reach_of(&piece.extent) * half,
        }
    }

    /// The slack for the whole solids over half of `[lo, hi]`.
    fn solid_slack(&self, fixed: &Body, lo: f64, hi: f64) -> f64 {
        let half = 0.5 * (hi - lo).abs();
        match &self.relative {
            Relative::Coupled(c) => {
                let speed = |body: &Body, chain: &Chain| match &body.extent {
                    Extent::Chained { radii, .. } => chain.speed(&c.linkage, radii, lo, hi),
                    Extent::Invariant { .. } => unreachable!("a coupled sweep has chained bodies"),
                };
                (speed(&self.moving, &c.moving) + speed(fixed, &c.fixed)) * half
            }
            _ => reach_of(&self.moving.extent) * half,
        }
    }

    /// Whether every pose of a step measures what one does.
    fn stands_still(&self, step: &Step) -> bool {
        self.moving.pieces[step.piece].still || step.among == Among::Still
    }

    /// A step of one piece over `[lo, hi]`, aimed at the fixed pieces that
    /// can come nearer than `threshold` there: by footprint when the motion
    /// has one, else by each piece's box over the interval.
    fn aim(&self, piece: usize, among: Among, [lo, hi]: [f64; 2], threshold: f64, fixed: &Body) -> Step {
        let moving = &self.moving.pieces[piece];
        let mut near = Vec::new();
        let mut excluded = f64::INFINITY;
        let mut margin = moving.margin;
        let proven: Box<dyn Fn(&Piece) -> f64 + '_> = match &self.relative {
            Relative::Coupled(c) => {
                let mid = 0.5 * (lo + hi);
                let half = 0.5 * (hi - lo).abs();
                let [pose_a, pose_b] = self.relative.affines(mid);
                let Extent::Chained { drawn, radii } = &moving.extent else {
                    unreachable!("a coupled sweep has chained pieces")
                };
                let own = drawn.posed(pose_a).grown(c.moving.speed(&c.linkage, radii, lo, hi) * half);
                Box::new(move |target: &Piece| match &target.extent {
                    Extent::Chained { drawn, radii } => own.distance(&drawn.posed(pose_b).grown(c.fixed.speed(&c.linkage, radii, lo, hi) * half)),
                    Extent::Invariant { .. } => unreachable!("a coupled sweep has chained pieces"),
                })
            }
            _ => {
                let footprint = *moving.extent.footprint();
                Box::new(move |target: &Piece| footprint.distance(target.extent.footprint()))
            }
        };
        for (i, target) in fixed.pieces.iter().enumerate() {
            if among != Among::All && target.still != (among == Among::Still) {
                continue;
            }
            let apart = proven(target);
            if apart < threshold {
                near.push(i);
                margin = margin.max(moving.margin + target.margin);
            } else {
                excluded = excluded.min(apart);
            }
        }
        // Nothing is known of the pieces still to be posed against; only an
        // empty target set is a bound before the first measurement.
        let bound = if near.is_empty() { excluded } else { f64::NEG_INFINITY };
        Step { piece, among, lo, hi, bound, threshold, targets: near, excluded, margin, sampled: None }
    }

    /// The steps a sweep starts from: each piece over the whole range, twice
    /// where only some of the fixed body stays put under it.
    fn first_steps(&self, fixed: &Body, threshold: f64) -> Vec<Step> {
        let some_still = fixed.pieces.iter().any(|piece| piece.still);
        let mut steps = Vec::new();
        for (i, piece) in self.moving.pieces.iter().enumerate() {
            let among: &[Among] = if piece.still || !some_still { &[Among::All] } else { &[Among::Still, Among::Stirred] };
            steps.extend(among.iter().map(|&among| self.aim(i, among, self.range, threshold, fixed)));
        }
        steps
    }

    fn clear(&mut self, fixed: &Body, at_least: f64) -> Result<Clear> {
        let [from, to] = self.range;
        let mut out = Clear { least: None, certified_above_mm: f64::INFINITY, deepest: None, uncertified: None };
        // The ends, on the whole solids: a body drawn inside another, or
        // swallowing it, touches no face of it. What they measure is the
        // least clearance until a pose in between beats it.
        let solid = self.moving.solid.clone();
        let mut best: Option<MotionClearance> = None;
        for t in [from, to] {
            let (d, closest) = self.distance(&solid, &fixed.solid, t, &fixed.name)?;
            if d <= TOUCH_MM {
                out.deepest = Some(self.hit(fixed, t)?);
                return Ok(out);
            }
            if best.as_ref().is_none_or(|b| d < b.clearance_mm) {
                best = Some(MotionClearance { clearance_mm: d, at: t, against: fixed.name.clone(), closest_mm: closest });
            }
        }
        // A pose measured nearer than the check allows, on the whole solids:
        // the check has failed there whatever the rest of the range does, and
        // the sweep goes on only to find where it is nearest.
        let mut violation: Option<MotionClearance> = None;
        if best.as_ref().is_some_and(|b| b.clearance_mm < at_least) {
            violation = best.clone();
        }
        let mut heap: BinaryHeap<ByBound> =
            self.first_steps(fixed, at_least).into_iter().map(ByBound).collect();
        let mut certified = false;
        // The least bound over the range at the moment it was held, which is
        // what the sweep has proven whatever the locating phase does after.
        let mut proven = f64::NEG_INFINITY;
        // What the budget stood at when the range was held: the locating
        // phase has its own allowance after it.
        let mut locating = 0usize;
        // The least bound among the steps no pose can add to.
        let mut settled = f64::INFINITY;
        while let Some(ByBound(step)) = heap.pop() {
            // Holding the range is the check; once held, the same bounds
            // close in on the least clearance until it is known to LOCATE_MM.
            let goal = match &best {
                Some(b) if certified || violation.is_some() => b.clearance_mm - LOCATE_MM,
                _ => at_least,
            };
            if step.bound >= goal {
                let bound = step.bound;
                heap.push(ByBound(step));
                if certified || violation.is_some() {
                    break;
                }
                certified = true;
                proven = bound;
                locating = self.spent;
                continue;
            }
            if (certified || violation.is_some()) && self.spent - locating >= LOCATE_BUDGET {
                heap.push(ByBound(step));
                break;
            }
            if !certified && violation.is_none() && self.spent >= CERTIFY_BUDGET {
                if std::env::var_os("PARCAD_MOTION_TRACE").is_some() {
                    trace(&heap, &self.moving);
                }
                out.least = best;
                out.uncertified = Some(format!(
                    "between {} and {} {} is {} mm from {} at the middle and may come nearer in between, and the sweep \
                     could not hold the {at_least} mm the check asks for in {CERTIFY_BUDGET} measurements; the clearance \
                     there is near the limit itself, so ask for a little less, or move the two apart",
                    self.unit.at(step.lo),
                    self.unit.at(step.hi),
                    self.moving.name,
                    step.sampled.map_or("an unmeasured distance".to_string(), |d| round(d).to_string()),
                    fixed.name,
                ));
                return Ok(out);
            }
            let still = self.stands_still(&step);
            if still && step.sampled.is_some() && step.excluded >= goal {
                settled = settled.min(step.bound);
                continue;
            }
            let split = step.sampled.is_some() && !still;
            let halves = if split {
                let mid = 0.5 * (step.lo + step.hi);
                vec![[step.lo, mid], [mid, step.hi]]
            } else {
                vec![[step.lo, step.hi]]
            };
            for [lo, hi] in halves {
                // Re-aimed when the pieces left out by footprint are no longer
                // far enough for the goal, and, where the pieces' boxes stand
                // in for a footprint, whenever the interval changes.
                let step = if step.excluded < goal || (split && !self.relative.invariant()) {
                    self.aim(step.piece, step.among, [lo, hi], goal, fixed)
                } else {
                    Step {
                        piece: step.piece,
                        among: step.among,
                        lo,
                        hi,
                        bound: step.bound,
                        threshold: step.threshold,
                        targets: step.targets.clone(),
                        excluded: step.excluded,
                        margin: step.margin,
                        sampled: step.sampled,
                    }
                };
                let mid = 0.5 * (lo + hi);
                let slack = if still { 0.0 } else { self.slack(&self.moving.pieces[step.piece], &step.targets, fixed, lo, hi) };
                let nearby = self.nearby(step.piece, fixed, &step.targets, mid);
                // Held by the meshes alone: posed on the kernel only if a
                // later goal asks for more than they can show.
                if let Some(nearby) = &nearby {
                    let bound = (nearby.at_least_mm - slack - step.margin).min(step.excluded);
                    if bound >= goal {
                        self.reached()?;
                        self.measurements += 1;
                        self.spent += MESH_WEIGHT;
                        heap.push(ByBound(Step { bound, sampled: None, ..step }));
                        continue;
                    }
                }
                let (d, closest) = self.piece_distance(step.piece, fixed, &step.targets, nearby.as_ref(), mid)?;
                if d <= TOUCH_MM + step.margin {
                    out.least = best;
                    out.deepest = Some(self.hit(fixed, mid)?);
                    return Ok(out);
                }
                if best.as_ref().is_none_or(|b| d < b.clearance_mm) {
                    best = Some(MotionClearance { clearance_mm: d, at: mid, against: fixed.name.clone(), closest_mm: closest });
                }
                // Nearer than allowed by more than the pieces can be wrong:
                // a certain violation. Within the margin of it: the solids
                // say, once, whether it is one.
                let nearer = if d + step.margin < at_least {
                    Some(MotionClearance { clearance_mm: d, at: mid, against: fixed.name.clone(), closest_mm: closest })
                } else if d - step.margin < at_least && violation.is_none() {
                    let (exact, closest) = self.distance(&solid, &fixed.solid, mid, &fixed.name)?;
                    if exact <= TOUCH_MM {
                        out.least = best;
                        out.deepest = Some(self.hit(fixed, mid)?);
                        return Ok(out);
                    }
                    (exact < at_least).then(|| MotionClearance { clearance_mm: exact, at: mid, against: fixed.name.clone(), closest_mm: closest })
                } else {
                    None
                };
                if let Some(nearer) = nearer {
                    if violation.is_none() {
                        locating = self.spent;
                    }
                    if violation.as_ref().is_none_or(|v| nearer.clearance_mm < v.clearance_mm) {
                        violation = Some(nearer);
                    }
                }
                let bound = (d - slack - step.margin).min(step.excluded);
                if !certified && violation.is_none() && slack < FLOOR_MM && bound < at_least {
                    out.least = best;
                    out.uncertified = Some(format!(
                        "at {} {} is {} mm from {}, which is the {at_least} mm the check asks for to within the kernel's own \
                         tolerance; ask for a little less, or move the two apart",
                        self.unit.at(mid),
                        self.moving.name,
                        round(d),
                        fixed.name
                    ));
                    return Ok(out);
                }
                heap.push(ByBound(Step { bound, sampled: Some(d), ..step }));
            }
        }
        // Locating re-aims steps at a higher threshold and re-measures them
        // against more pieces, which can leave a step's bound below what the
        // sweep already proved; the proof stands.
        out.certified_above_mm = heap.peek().map_or(f64::INFINITY, |ByBound(s)| s.bound).min(settled).max(proven);
        // The least pose is known; what it measures is read off the two
        // whole solids there, so the number is exact and the points are on
        // the bodies rather than on a piece.
        let mut poses = Vec::new();
        if let Some(found) = &best {
            poses.push(found.at);
        }
        if let Some(found) = &violation {
            poses.push(found.at);
        }
        for t in poses {
            let (d, closest) = self.distance(&solid, &fixed.solid, t, &fixed.name)?;
            if d <= TOUCH_MM {
                out.least = None;
                out.deepest = Some(self.hit(fixed, t)?);
                return Ok(out);
            }
            if out.least.as_ref().is_none_or(|have| d < have.clearance_mm) {
                out.least = Some(MotionClearance { clearance_mm: d, at: t, against: fixed.name.clone(), closest_mm: closest });
            }
            out.certified_above_mm = out.certified_above_mm.min(d);
        }
        Ok(out)
    }

    /// A pose where the two bodies meet, as a clear reading reports it: how
    /// deep they overlap at worst nearby, and the pose they first met at,
    /// coming from the start of the range.
    fn hit(&mut self, fixed: &Body, t: f64) -> Result<MotionInterference> {
        let mut deepest = self.deepest_near(fixed, t)?;
        let [from, _] = self.range;
        let solid = self.moving.solid.clone();
        let (mut clear, mut meets) = (from, t);
        if self.distance(&solid, &fixed.solid, from, &fixed.name)?.0 <= TOUCH_MM {
            deepest.touches_from = Some(from);
            return Ok(deepest);
        }
        for _ in 0..CONTACT_BISECTIONS {
            let mid = 0.5 * (clear + meets);
            if self.distance(&solid, &fixed.solid, mid, &fixed.name)?.0 <= TOUCH_MM {
                meets = mid;
            } else {
                clear = mid;
            }
        }
        deepest.touches_from = Some(meets);
        Ok(deepest)
    }

    /// The deepest interference near a pose known to interfere: a bounded
    /// walk outward from it for the pose where the bodies overlap most, so
    /// the report says where the bite is, not merely where the sweep landed.
    fn deepest_near(&mut self, fixed: &Body, t: f64) -> Result<MotionInterference> {
        self.climb(t, DEPTH_BUDGET, |sweep, t| sweep.depth(fixed, t), |found| found.depth_mm)
    }

    /// The widest gap near a pose where the two are known to stand apart.
    fn widest_near(&mut self, fixed: &Body, t: f64) -> Result<MotionClearance> {
        let solid = self.moving.solid.clone();
        self.climb(
            t,
            DEPTH_BUDGET,
            |sweep, t| {
                let (d, closest) = sweep.distance(&solid, &fixed.solid, t, &fixed.name)?;
                Ok(MotionClearance { clearance_mm: d, at: t, against: fixed.name.clone(), closest_mm: closest })
            },
            |found| found.clearance_mm,
        )
    }

    /// A bounded walk outward from `t`, either way along the range, for the
    /// pose where `measure` reads largest by `key`: coarse strides first,
    /// halved whenever a stride stops improving.
    fn climb<T>(
        &mut self,
        t: f64,
        budget: usize,
        mut measure: impl FnMut(&mut Self, f64) -> Result<T>,
        key: impl Fn(&T) -> f64,
    ) -> Result<T> {
        let [from, to] = self.range;
        let mut best = measure(self, t)?;
        let mut spent = 1;
        let coarse = (to - from).abs() / 64.0;
        for direction in [-1.0, 1.0] {
            let mut stride = coarse;
            let mut here = t;
            while spent < budget && stride >= coarse / 16.0 {
                let next = here + direction * stride;
                if (next - from) * (next - to) > 0.0 {
                    stride *= 0.5;
                    continue;
                }
                let there = measure(self, next)?;
                spent += 1;
                if key(&there) > key(&best) {
                    best = there;
                    here = next;
                } else {
                    stride *= 0.5;
                }
            }
        }
        Ok(best)
    }

    fn catches(&mut self, fixed: &Body, deeper_than: f64) -> Result<Caught> {
        if kind_of(&self.moving.solid)? == Kind::Surface || kind_of(&fixed.solid)? == Kind::Surface {
            bail!("catches reads how deep two solids overlap, and a surface has no depth; thicken it first (.thicken(t))");
        }
        let [from, to] = self.range;
        let mut out = Caught { deepest: None, certified_below_mm: None, uncertified: None };
        // Branch and bound on the depth: over a step it is at most the
        // middle's plus what the body can move across half of it.
        struct Reach {
            lo: f64,
            hi: f64,
            upper: f64,
        }
        let solid = self.moving.solid.clone();
        let mut open = vec![Reach { lo: from, hi: to, upper: f64::INFINITY }];
        let started = self.measurements;
        let mut proven_below = 0.0f64;
        while let Some(i) = open.iter().enumerate().max_by(|a, b| a.1.upper.total_cmp(&b.1.upper)).map(|(i, _)| i) {
            let step = open.swap_remove(i);
            if step.upper < deeper_than {
                proven_below = proven_below.max(step.upper);
                continue;
            }
            if self.measurements - started >= CATCH_BUDGET {
                out.uncertified = Some(format!(
                    "between {} and {} {} may reach up to {} mm into {} and the sweep could not settle whether it \
                     reaches the {deeper_than} mm the check asks for in {CATCH_BUDGET} measurements; narrow the range to \
                     where the catch happens",
                    self.unit.at(step.lo),
                    self.unit.at(step.hi),
                    self.moving.name,
                    round(step.upper),
                    fixed.name,
                ));
                return Ok(out);
            }
            let mid = 0.5 * (step.lo + step.hi);
            let depth = if self.distance(&solid, &fixed.solid, mid, &fixed.name)?.0 <= TOUCH_MM {
                let here = self.depth(fixed, mid)?;
                let depth = here.depth_mm;
                if out.deepest.as_ref().is_none_or(|d| depth > d.depth_mm) {
                    out.deepest = Some(here);
                }
                depth
            } else {
                0.0
            };
            if depth >= deeper_than {
                // Caught; what is left to say is where it bites deepest.
                out.deepest = Some(self.deepest_near(fixed, mid)?);
                return Ok(out);
            }
            let slack = self.solid_slack(fixed, step.lo, step.hi);
            if slack < FLOOR_MM {
                proven_below = proven_below.max(depth);
                continue;
            }
            open.push(Reach { lo: step.lo, hi: mid, upper: depth + slack });
            open.push(Reach { lo: mid, hi: step.hi, upper: depth + slack });
        }
        out.certified_below_mm = Some(proven_below);
        Ok(out)
    }

    /// Whether the two stay in contact within `within` over the whole range:
    /// branch and bound on the whole solids, holding both the gap and the
    /// depth under the limit. Each is at most the middle's plus what the
    /// solids can move across half the step, since neither can change faster
    /// than the bodies move.
    fn pushes(&mut self, fixed: &Body, within: f64) -> Result<Pushed> {
        if kind_of(&self.moving.solid)? == Kind::Surface || kind_of(&fixed.solid)? == Kind::Surface {
            bail!("pushes reads how far two solids stand apart or overlap, and a surface has no depth; thicken it first (.thicken(t))");
        }
        let [from, to] = self.range;
        let mut out = Pushed { widest: None, deepest: None, certified_gap_below_mm: None, certified_depth_below_mm: None, uncertified: None };
        struct Reach {
            lo: f64,
            hi: f64,
            gap_upper: f64,
            depth_upper: f64,
        }
        let solid = self.moving.solid.clone();
        let mut open = vec![Reach { lo: from, hi: to, gap_upper: f64::INFINITY, depth_upper: f64::INFINITY }];
        let started = self.spent;
        let (mut gap_below, mut depth_below) = (0.0f64, 0.0f64);
        let worst = |step: &Reach| step.gap_upper.max(step.depth_upper);
        while let Some(i) = open.iter().enumerate().max_by(|a, b| worst(a.1).total_cmp(&worst(b.1))).map(|(i, _)| i) {
            let step = open.swap_remove(i);
            if worst(&step) <= within {
                gap_below = gap_below.max(step.gap_upper);
                depth_below = depth_below.max(step.depth_upper);
                continue;
            }
            if self.spent - started >= PUSH_BUDGET {
                out.uncertified = Some(format!(
                    "between {} and {} {} and {} may stand up to {} mm apart or bite up to {} mm deep, and the sweep could \
                     not hold the {within} mm the check asks for in {} measurements; the contact is near the limit itself, \
                     so allow a little more, or draw the two closer",
                    self.unit.at(step.lo),
                    self.unit.at(step.hi),
                    self.moving.name,
                    fixed.name,
                    round(step.gap_upper),
                    round(step.depth_upper),
                    self.measurements,
                ));
                return Ok(out);
            }
            let mid = 0.5 * (step.lo + step.hi);
            let (gap, closest) = self.distance(&solid, &fixed.solid, mid, &fixed.name)?;
            let depth = if gap <= TOUCH_MM {
                let here = self.depth(fixed, mid)?;
                let depth = here.depth_mm;
                if out.deepest.as_ref().is_none_or(|d| depth > d.depth_mm) {
                    out.deepest = Some(here);
                }
                depth
            } else {
                if out.widest.as_ref().is_none_or(|w| gap > w.clearance_mm) {
                    out.widest = Some(MotionClearance { clearance_mm: gap, at: mid, against: fixed.name.clone(), closest_mm: closest });
                }
                0.0
            };
            // Past the limit at a measured pose: the check has failed, and
            // what is left to say is where it is worst nearby.
            if gap > within {
                out.widest = Some(self.widest_near(fixed, mid)?);
                return Ok(out);
            }
            if depth > within {
                out.deepest = Some(self.deepest_near(fixed, mid)?);
                return Ok(out);
            }
            let slack = self.solid_slack(fixed, step.lo, step.hi);
            if slack < FLOOR_MM {
                gap_below = gap_below.max(gap);
                depth_below = depth_below.max(depth);
                continue;
            }
            for [lo, hi] in [[step.lo, mid], [mid, step.hi]] {
                open.push(Reach { lo, hi, gap_upper: gap + slack, depth_upper: depth + slack });
            }
        }
        out.certified_gap_below_mm = Some(gap_below);
        out.certified_depth_below_mm = Some(depth_below);
        Ok(out)
    }

    /// A clearance the sweep found, as the pair `a`, `b` of a mechanism at a
    /// drive value, its points in the part's frame and in that order.
    fn pair_clearance(&self, a: &str, b: &str, found: &MotionClearance) -> PairClearance {
        let [on_moving, on_fixed] = found.closest_mm.map(|p| self.relative.to_part_frame(p, found.at));
        let closest_mm = if self.moving.name == a { [on_moving, on_fixed] } else { [on_fixed, on_moving] };
        PairClearance { a: a.to_owned(), b: b.to_owned(), clearance_mm: found.clearance_mm, at_drive: self.relative.drive_of(found.at), closest_mm }
    }

    /// An interference the sweep found, as the pair at a drive value.
    fn pair_interference(&self, a: &str, b: &str, found: &MotionInterference) -> PairInterference {
        PairInterference {
            a: a.to_owned(),
            b: b.to_owned(),
            depth_mm: found.depth_mm,
            at_drive: self.relative.drive_of(found.at),
            deepest_mm: self.relative.to_part_frame(found.deepest_mm, found.at),
        }
    }
}

/// Where a sweep that ran out of budget spent it, per piece, on stderr.
fn trace(heap: &BinaryHeap<ByBound>, moving: &Body) {
    let mut per_piece: std::collections::BTreeMap<usize, (usize, f64, f64)> = Default::default();
    for ByBound(s) in heap.iter() {
        let e = per_piece.entry(s.piece).or_insert((0, f64::INFINITY, 0.0));
        e.0 += 1;
        e.1 = e.1.min(s.bound);
        e.2 = e.2.max((s.hi - s.lo).abs());
    }
    for (piece, (steps, bound, widest)) in per_piece {
        eprintln!("piece {piece}: {steps} steps, min bound {bound:.3}, widest {widest:.3}, extent {:?}", moving.pieces[piece].extent);
    }
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
