//! Persisted frontiers for motion sweeps stopped by a request deadline, and
//! scheduling order across units.
//!
//! When a request's soft or hard deadline (`Within`) fires mid-sweep, the
//! open branch-and-bound state (priority queue, bounds, pending split halves,
//! confirmation poses, or hit-climb progress) is returned as a [`Frontier`]
//! instead of being discarded. The next request validates that the cached
//! meshed copies match and resumes from the exact interruption point,
//! producing the same [`MotionMeasure`] / [`MechanismMeasure`] as an
//! uninterrupted sweep.

use super::reach::{CatchState, PushState};
use super::{
    round, trace, Body, Clear, OutOfTime, Pair, Sweep, CERTIFY_BUDGET, CONTACT_BISECTIONS,
    DEPTH_BUDGET, FLOOR_MM, LOCATE_BUDGET, LOCATE_MM, MESH_WEIGHT, TOUCH_MM,
};
use crate::protocol::{MotionClearance, MotionInterference};
use anyhow::Result;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// What a unit's last completed sweep recorded: wall time and whether it
/// failed its check.
#[derive(Clone, Copy, Debug)]
pub struct Prior {
    pub ms: u64,
    pub failed: bool,
}

/// The open work of one [`Pair`]'s sweep stopped by a request deadline, kept
/// by the worker so the next request resumes rather than starting from zero.
#[derive(Clone)]
pub struct Frontier {
    pieces: [usize; 2],
    ms: u64,
    measurements: usize,
    spent: usize,
    state: State,
}

impl Frontier {
    pub(super) fn new(
        pieces: [usize; 2],
        ms: u64,
        measurements: usize,
        spent: usize,
        state: State,
    ) -> Self {
        Self { pieces, ms, measurements, spent, state }
    }

    /// Distance measurements recorded in this frontier so far.
    pub fn measurements(&self) -> usize {
        self.measurements
    }

    /// Wall time spent on this unit across prior paused slices, ms.
    pub fn ms(&self) -> u64 {
        self.ms
    }

    pub(super) fn spent(&self) -> usize {
        self.spent
    }

    /// Whether this frontier's piece indices and sweep kind match the freshly
    /// constructed `(moving, fixed)` bodies, so resuming cannot read out of
    /// bounds or mix sweep kinds.
    pub(super) fn compatible(&self, moving_pieces: usize, fixed_pieces: usize, kind: StateKind) -> bool {
        self.pieces == [moving_pieces, fixed_pieces]
            && self.state.kind() == kind
            && self.state.valid_for(moving_pieces, fixed_pieces)
    }

    pub(super) fn into_state(self) -> State {
        self.state
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StateKind {
    Clear,
    Catches,
    Pushes,
}

#[derive(Clone)]
pub(super) enum State {
    Clear(ClearState),
    Catches(CatchState),
    Pushes(PushState),
}

impl State {
    pub(super) fn kind(&self) -> StateKind {
        match self {
            State::Clear(_) => StateKind::Clear,
            State::Catches(_) => StateKind::Catches,
            State::Pushes(_) => StateKind::Pushes,
        }
    }

    fn valid_for(&self, moving_pieces: usize, fixed_pieces: usize) -> bool {
        match self {
            State::Clear(clear) => clear.valid_for(moving_pieces, fixed_pieces),
            State::Catches(_) | State::Pushes(_) => true,
        }
    }
}

/// The fixed pieces a step is posed against: a piece is stepped apart against
/// those the motion leaves still and those it does not, since what it measures
/// of the first holds at every pose.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Among {
    Still,
    Stirred,
    All,
}

/// One piece of the moving body over one interval of the parameter, and
/// what is known of its clearance there.
#[derive(Clone)]
pub(super) struct Step {
    pub(super) piece: usize,
    pub(super) among: Among,
    pub(super) lo: f64,
    pub(super) hi: f64,
    /// A lower bound on the piece's clearance at every pose of the interval.
    pub(super) bound: f64,
    /// The fixed pieces this step is posed against: every one whose footprint,
    /// or whose box over the interval, comes nearer than `threshold`. The
    /// rest are proven apart without a pose, the nearest of them at
    /// `excluded`.
    pub(super) threshold: f64,
    pub(super) targets: Vec<usize>,
    pub(super) excluded: f64,
    /// What a measured distance may overstate the true one by: this piece's
    /// margin and the largest among its targets.
    pub(super) margin: f64,
    /// The clearance measured at the interval's middle, once it has been.
    pub(super) sampled: Option<f64>,
}

impl Step {
    fn valid_for(&self, moving_pieces: usize, fixed_pieces: usize) -> bool {
        self.piece < moving_pieces && self.targets.iter().all(|&t| t < fixed_pieces)
    }
}

/// Steps by their bound, least first.
#[derive(Clone)]
pub(super) struct ByBound(pub(super) Step);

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

/// Order units to sweep: previously failing units first (so a failing check
/// decides sooner), then units already holding a paused frontier (so an
/// in-progress unit finishes rather than leaving many partial frontiers),
/// then never-swept and longest-running first (LPT). Order changes only
/// timing, never the folded result.
pub(super) fn sort_todo(todo: &mut [(usize, &Pair)], frontiers: &[Option<Frontier>], prior: &[Option<Prior>]) {
    todo.sort_by_key(|(unit, _)| {
        let failed_last = prior[*unit].is_some_and(|p| p.failed);
        let has_frontier = frontiers[*unit].is_some();
        let took = prior[*unit].map(|p| std::cmp::Reverse(p.ms));
        (!failed_last, !has_frontier, took)
    });
}

#[derive(Clone)]
pub(super) struct ClearState {
    phase: ClearPhase,
}

impl ClearState {
    pub(super) fn new() -> Self {
        Self { phase: ClearPhase::Endpoints { done: 0, best: None } }
    }

    fn valid_for(&self, moving_pieces: usize, fixed_pieces: usize) -> bool {
        match &self.phase {
            ClearPhase::Heap { heap, pending, .. } => {
                heap.iter().all(|ByBound(s)| s.valid_for(moving_pieces, fixed_pieces))
                    && pending.as_ref().is_none_or(|p| {
                        p.step.valid_for(moving_pieces, fixed_pieces)
                            && p.confirm.as_ref().is_none_or(|c| c.step.valid_for(moving_pieces, fixed_pieces))
                    })
            }
            ClearPhase::Endpoints { .. } | ClearPhase::Confirm { .. } | ClearPhase::Hit(_) => true,
        }
    }
}

#[derive(Clone)]
enum ClearPhase {
    Endpoints {
        done: usize,
        best: Option<MotionClearance>,
    },
    Heap {
        best: Option<MotionClearance>,
        violation: Option<MotionClearance>,
        heap: BinaryHeap<ByBound>,
        certified: bool,
        proven: f64,
        locating: usize,
        settled: f64,
        pending: Option<PendingStep>,
    },
    Confirm {
        poses: Vec<f64>,
        next_pose: usize,
        out: Clear,
    },
    Hit(HitState),
}

/// Remaining halves of a popped step interrupted mid-split by [`OutOfTime`],
/// resumed before popping the next step from `heap` so no interval is ever
/// dropped or double-split and the measurement order matches an unpaused run.
#[derive(Clone)]
struct PendingStep {
    step: Step,
    goal: f64,
    still: bool,
    split: bool,
    halves: Vec<[f64; 2]>,
    next_half: usize,
    confirm: Option<PendingConfirm>,
}

/// Exact whole-solid confirmation pending after a piece measurement fell
/// within `step.margin` of `at_least`.
#[derive(Clone)]
struct PendingConfirm {
    step: Step,
    mid: f64,
    d: f64,
    slack: f64,
}

#[derive(Clone)]
struct HitState {
    least: Option<MotionClearance>,
    t: f64,
    stage: HitStage,
}

impl HitState {
    fn new(least: Option<MotionClearance>, t: f64, range: [f64; 2]) -> Self {
        Self { least, t, stage: HitStage::Climb(ClimbState::new(t, DEPTH_BUDGET, range)) }
    }
}

#[derive(Clone)]
enum HitStage {
    Climb(ClimbState<MotionInterference>),
    CheckFrom { deepest: MotionInterference },
    Bisect { deepest: MotionInterference, clear: f64, meets: f64, done: usize },
}

#[derive(Clone)]
pub(super) struct ClimbState<T> {
    origin: f64,
    budget: usize,
    best: Option<T>,
    spent: usize,
    dir_idx: usize,
    stride: f64,
    here: f64,
}

impl<T> ClimbState<T> {
    pub(super) fn new(origin: f64, budget: usize, range: [f64; 2]) -> Self {
        let coarse = (range[1] - range[0]).abs() / 64.0;
        Self { origin, budget, best: None, spent: 0, dir_idx: 0, stride: coarse, here: origin }
    }
}

enum HeapExit {
    Confirm { poses: Vec<f64>, certified_above_mm: f64 },
    Hit(HitState),
    Uncertified(Clear),
}

impl Sweep<'_> {
    pub(super) fn clear_resumable(&mut self, fixed: &Body, at_least: f64, state: &mut ClearState) -> Result<Clear> {
        let solid = self.moving.solid.clone();
        loop {
            match &mut state.phase {
                ClearPhase::Endpoints { done, best } => {
                    let endpoints = self.range;
                    let mut hit = None;
                    while *done < 2 {
                        let t = endpoints[*done];
                        let (d, closest) = self.distance(&solid, &fixed.solid, t, &fixed.name)?;
                        if d <= TOUCH_MM {
                            hit = Some(HitState::new(None, t, self.range));
                            break;
                        }
                        if best.as_ref().is_none_or(|b| d < b.clearance_mm) {
                            *best = Some(MotionClearance {
                                clearance_mm: d,
                                at: t,
                                against: fixed.name.clone(),
                                closest_mm: closest,
                            });
                        }
                        *done += 1;
                    }
                    if let Some(hit) = hit {
                        state.phase = ClearPhase::Hit(hit);
                    } else {
                        let best = best.take();
                        let violation = best.as_ref().filter(|b| b.clearance_mm < at_least).cloned();
                        let heap: BinaryHeap<ByBound> =
                            self.first_steps(fixed, at_least).into_iter().map(ByBound).collect();
                        state.phase = ClearPhase::Heap {
                            best,
                            violation,
                            heap,
                            certified: false,
                            proven: f64::NEG_INFINITY,
                            locating: 0,
                            settled: f64::INFINITY,
                            pending: None,
                        };
                    }
                }
                ClearPhase::Heap { best, violation, heap, certified, proven, locating, settled, pending } => {
                    let exit = self.clear_heap_loop(
                        &solid, fixed, at_least, best, violation, heap, certified, proven, locating, settled, pending,
                    )?;
                    match exit {
                        HeapExit::Uncertified(out) => return Ok(out),
                        HeapExit::Hit(hit) => state.phase = ClearPhase::Hit(hit),
                        HeapExit::Confirm { poses, certified_above_mm } => {
                            state.phase = ClearPhase::Confirm {
                                poses,
                                next_pose: 0,
                                out: Clear { least: None, certified_above_mm, deepest: None, uncertified: None },
                            };
                        }
                    }
                }
                ClearPhase::Confirm { poses, next_pose, out } => {
                    let mut hit = None;
                    while *next_pose < poses.len() {
                        let t = poses[*next_pose];
                        let (d, closest) = self.distance(&solid, &fixed.solid, t, &fixed.name)?;
                        if d <= TOUCH_MM {
                            hit = Some(HitState::new(None, t, self.range));
                            break;
                        }
                        if out.least.as_ref().is_none_or(|have| d < have.clearance_mm) {
                            out.least = Some(MotionClearance {
                                clearance_mm: d,
                                at: t,
                                against: fixed.name.clone(),
                                closest_mm: closest,
                            });
                        }
                        out.certified_above_mm = out.certified_above_mm.min(d);
                        *next_pose += 1;
                    }
                    if let Some(hit) = hit {
                        state.phase = ClearPhase::Hit(hit);
                    } else {
                        return Ok(out.clone());
                    }
                }
                ClearPhase::Hit(hit) => {
                    let deepest = self.resume_hit(fixed, hit)?;
                    return Ok(Clear {
                        least: hit.least.clone(),
                        certified_above_mm: f64::INFINITY,
                        deepest: Some(deepest),
                        uncertified: None,
                    });
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clear_heap_loop(
        &mut self,
        solid: &opencascade::primitives::Shape,
        fixed: &Body,
        at_least: f64,
        best: &mut Option<MotionClearance>,
        violation: &mut Option<MotionClearance>,
        heap: &mut BinaryHeap<ByBound>,
        certified: &mut bool,
        proven: &mut f64,
        locating: &mut usize,
        settled: &mut f64,
        pending: &mut Option<PendingStep>,
    ) -> Result<HeapExit> {
        loop {
            if pending.is_none() {
                let Some(ByBound(step)) = heap.pop() else {
                    break;
                };
                // Holding the range is the check; once held, the same bounds
                // close in on the least clearance until it is known to LOCATE_MM.
                let goal = match best.as_ref() {
                    Some(b) if *certified || violation.is_some() => b.clearance_mm - LOCATE_MM,
                    _ => at_least,
                };
                if step.bound >= goal {
                    let bound = step.bound;
                    heap.push(ByBound(step));
                    if *certified || violation.is_some() {
                        break;
                    }
                    *certified = true;
                    *proven = bound;
                    *locating = self.spent;
                    continue;
                }
                if (*certified || violation.is_some()) && self.spent - *locating >= LOCATE_BUDGET {
                    heap.push(ByBound(step));
                    break;
                }
                if !*certified && violation.is_none() && self.spent >= CERTIFY_BUDGET {
                    if std::env::var_os("PARCAD_MOTION_TRACE").is_some() {
                        trace(heap, &self.moving);
                    }
                    return Ok(HeapExit::Uncertified(Clear {
                        least: best.clone(),
                        certified_above_mm: f64::INFINITY,
                        deepest: None,
                        uncertified: Some(format!(
                            "between {} and {} {} is {} mm from {} at the middle and may come nearer in between, and the sweep \
                             could not hold the {at_least} mm the check asks for in {CERTIFY_BUDGET} measurements; the clearance \
                             there is near the limit itself, so ask for a little less, or move the two apart",
                            self.unit.at(step.lo),
                            self.unit.at(step.hi),
                            self.moving.name,
                            step.sampled.map_or("an unmeasured distance".to_string(), |d| round(d).to_string()),
                            fixed.name,
                        )),
                    }));
                }
                let still = self.stands_still(&step);
                if still && step.sampled.is_some() && step.excluded >= goal {
                    *settled = settled.min(step.bound);
                    continue;
                }
                let split = step.sampled.is_some() && !still;
                let halves = if split {
                    let mid = 0.5 * (step.lo + step.hi);
                    vec![[step.lo, mid], [mid, step.hi]]
                } else {
                    vec![[step.lo, step.hi]]
                };
                *pending = Some(PendingStep { step, goal, still, split, halves, next_half: 0, confirm: None });
            }

            let p = pending.as_mut().expect("pending step just populated");
            while p.next_half < p.halves.len() {
                if let Some(c) = p.confirm.clone() {
                    let (exact, closest) = self.distance(solid, &fixed.solid, c.mid, &fixed.name)?;
                    p.confirm = None;
                    if exact <= TOUCH_MM {
                        return Ok(HeapExit::Hit(HitState::new(best.clone(), c.mid, self.range)));
                    }
                    if exact < at_least {
                        let nearer = MotionClearance {
                            clearance_mm: exact,
                            at: c.mid,
                            against: fixed.name.clone(),
                            closest_mm: closest,
                        };
                        if violation.is_none() {
                            *locating = self.spent;
                        }
                        if violation.as_ref().is_none_or(|v| nearer.clearance_mm < v.clearance_mm) {
                            *violation = Some(nearer);
                        }
                    }
                    if let Some(out) = self.finish_half(c.step, c.mid, c.d, c.slack, at_least, fixed, *certified, violation, best, heap) {
                        return Ok(HeapExit::Uncertified(out));
                    }
                    p.next_half += 1;
                    continue;
                }

                let [lo, hi] = p.halves[p.next_half];
                let half_step = if p.step.excluded < p.goal || (p.split && !self.relative.invariant()) {
                    self.aim(p.step.piece, p.step.among, [lo, hi], p.goal, fixed)
                } else {
                    Step {
                        piece: p.step.piece,
                        among: p.step.among,
                        lo,
                        hi,
                        bound: p.step.bound,
                        threshold: p.step.threshold,
                        targets: p.step.targets.clone(),
                        excluded: p.step.excluded,
                        margin: p.step.margin,
                        sampled: p.step.sampled,
                    }
                };
                let mid = 0.5 * (lo + hi);
                let slack = if p.still {
                    0.0
                } else {
                    self.slack(&self.moving.pieces[half_step.piece], &half_step.targets, fixed, lo, hi)
                };
                let nearby = self.nearby(half_step.piece, fixed, &half_step.targets, mid);
                // Held by the meshes alone: posed on the kernel only if a
                // later goal asks for more than they can show.
                if let Some(nearby) = &nearby {
                    let bound = (nearby.at_least_mm - slack - half_step.margin).min(half_step.excluded);
                    if bound >= p.goal {
                        self.reached()?;
                        self.count(MESH_WEIGHT);
                        heap.push(ByBound(Step { bound, sampled: None, ..half_step }));
                        p.next_half += 1;
                        continue;
                    }
                }
                let (d, closest) = self.piece_distance(half_step.piece, fixed, &half_step.targets, nearby.as_ref(), mid)?;
                if d <= TOUCH_MM + half_step.margin {
                    return Ok(HeapExit::Hit(HitState::new(best.clone(), mid, self.range)));
                }
                if best.as_ref().is_none_or(|b| d < b.clearance_mm) {
                    *best = Some(MotionClearance {
                        clearance_mm: d,
                        at: mid,
                        against: fixed.name.clone(),
                        closest_mm: closest,
                    });
                }
                // Nearer than allowed by more than the pieces can be wrong:
                // a certain violation. Within the margin of it: the solids
                // say, once, whether it is one.
                if d + half_step.margin < at_least {
                    let nearer = MotionClearance {
                        clearance_mm: d,
                        at: mid,
                        against: fixed.name.clone(),
                        closest_mm: closest,
                    };
                    if violation.is_none() {
                        *locating = self.spent;
                    }
                    if violation.as_ref().is_none_or(|v| nearer.clearance_mm < v.clearance_mm) {
                        *violation = Some(nearer);
                    }
                } else if d - half_step.margin < at_least && violation.is_none() {
                    p.confirm = Some(PendingConfirm { step: half_step, mid, d, slack });
                    continue;
                }
                if let Some(out) = self.finish_half(half_step, mid, d, slack, at_least, fixed, *certified, violation, best, heap) {
                    return Ok(HeapExit::Uncertified(out));
                }
                p.next_half += 1;
            }
            *pending = None;
        }
        // Locating re-aims steps at a higher threshold and re-measures them
        // against more pieces, which can leave a step's bound below what the
        // sweep already proved; the proof stands.
        let certified_above_mm = heap.peek().map_or(f64::INFINITY, |ByBound(s)| s.bound).min(*settled).max(*proven);
        let mut poses = Vec::new();
        if let Some(found) = best.as_ref() {
            poses.push(found.at);
        }
        if let Some(found) = violation.as_ref() {
            poses.push(found.at);
        }
        Ok(HeapExit::Confirm { poses, certified_above_mm })
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_half(
        &self,
        step: Step,
        mid: f64,
        d: f64,
        slack: f64,
        at_least: f64,
        fixed: &Body,
        certified: bool,
        violation: &Option<MotionClearance>,
        best: &Option<MotionClearance>,
        heap: &mut BinaryHeap<ByBound>,
    ) -> Option<Clear> {
        let bound = (d - slack - step.margin).min(step.excluded);
        if !certified && violation.is_none() && slack < FLOOR_MM && bound < at_least {
            return Some(Clear {
                least: best.clone(),
                certified_above_mm: f64::INFINITY,
                deepest: None,
                uncertified: Some(format!(
                    "at {} {} is {} mm from {}, which is the {at_least} mm the check asks for to within the kernel's own \
                     tolerance; ask for a little less, or move the two apart",
                    self.unit.at(mid),
                    self.moving.name,
                    round(d),
                    fixed.name
                )),
            });
        }
        heap.push(ByBound(Step { bound, sampled: Some(d), ..step }));
        None
    }

    /// Resumable [`hit`]: deepest overlap nearby, then first pose where the
    /// two meet coming from the start of the range.
    fn resume_hit(&mut self, fixed: &Body, hit: &mut HitState) -> Result<MotionInterference> {
        let [from, _] = self.range;
        let solid = self.moving.solid.clone();
        loop {
            match &mut hit.stage {
                HitStage::Climb(climb) => {
                    let deepest = self.resume_climb(climb, |sweep, t| sweep.depth(fixed, t), |found| found.depth_mm)?;
                    hit.stage = HitStage::CheckFrom { deepest };
                }
                HitStage::CheckFrom { deepest } => {
                    if self.distance(&solid, &fixed.solid, from, &fixed.name)?.0 <= TOUCH_MM {
                        let mut deepest = deepest.clone();
                        deepest.touches_from = Some(from);
                        return Ok(deepest);
                    }
                    hit.stage = HitStage::Bisect { deepest: deepest.clone(), clear: from, meets: hit.t, done: 0 };
                }
                HitStage::Bisect { deepest, clear, meets, done } => {
                    while *done < CONTACT_BISECTIONS {
                        let mid = 0.5 * (*clear + *meets);
                        if self.distance(&solid, &fixed.solid, mid, &fixed.name)?.0 <= TOUCH_MM {
                            *meets = mid;
                        } else {
                            *clear = mid;
                        }
                        *done += 1;
                    }
                    let mut deepest = deepest.clone();
                    deepest.touches_from = Some(*meets);
                    return Ok(deepest);
                }
            }
        }
    }

    pub(super) fn resume_climb<T: Clone>(
        &mut self,
        climb: &mut ClimbState<T>,
        mut measure: impl FnMut(&mut Self, f64) -> Result<T>,
        key: impl Fn(&T) -> f64,
    ) -> Result<T> {
        if climb.best.is_none() {
            climb.best = Some(measure(self, climb.origin)?);
            climb.spent = 1;
        }
        let [from, to] = self.range;
        let coarse = (to - from).abs() / 64.0;
        while climb.dir_idx < 2 {
            let direction = if climb.dir_idx == 0 { -1.0 } else { 1.0 };
            while climb.spent < climb.budget && climb.stride >= coarse / 16.0 {
                let next = climb.here + direction * climb.stride;
                if (next - from) * (next - to) > 0.0 {
                    climb.stride *= 0.5;
                    continue;
                }
                let there = measure(self, next)?;
                climb.spent += 1;
                if key(&there) > key(climb.best.as_ref().expect("best initialised")) {
                    climb.best = Some(there);
                    climb.here = next;
                } else {
                    climb.stride *= 0.5;
                }
            }
            climb.dir_idx += 1;
            climb.stride = coarse;
            climb.here = climb.origin;
        }
        Ok(climb.best.clone().expect("best initialised"))
    }
}

/// Whether `err` is an [`OutOfTime`] deadline pause rather than a real failure.
pub(super) fn is_out_of_time(err: &anyhow::Error) -> bool {
    err.is::<OutOfTime>()
}
