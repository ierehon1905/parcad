//! Resumable whole-solid branch-and-bound sweeps (`catches` and `pushes`),
//! kept as part of a paused [`super::Frontier`] across request deadlines.

use super::frontier::ClimbState;
use super::{round, Body, Caught, Pushed, Sweep, CATCH_BUDGET, DEPTH_BUDGET, FLOOR_MM, PUSH_BUDGET, TOUCH_MM};
use crate::backend::surfaces::{kind_of, Kind};
use crate::protocol::{MotionClearance, MotionInterference};
use anyhow::{bail, Result};

#[derive(Clone, Copy)]
struct CatchReach {
    lo: f64,
    hi: f64,
    upper: f64,
}

#[derive(Clone)]
pub(super) struct CatchState {
    open: Vec<CatchReach>,
    proven_below: f64,
    out: Caught,
    phase: CatchPhase,
}

impl CatchState {
    pub(super) fn new([from, to]: [f64; 2]) -> Self {
        Self {
            open: vec![CatchReach { lo: from, hi: to, upper: f64::INFINITY }],
            proven_below: 0.0,
            out: Caught { deepest: None, certified_below_mm: None, uncertified: None },
            phase: CatchPhase::Loop,
        }
    }
}

#[derive(Clone)]
enum CatchPhase {
    Loop,
    Depth { step: CatchReach, mid: f64 },
    Climb(ClimbState<MotionInterference>),
}

#[derive(Clone, Copy)]
struct PushReach {
    lo: f64,
    hi: f64,
    gap_upper: f64,
    depth_upper: f64,
}

impl PushReach {
    fn worst(&self) -> f64 {
        self.gap_upper.max(self.depth_upper)
    }
}

#[derive(Clone)]
pub(super) struct PushState {
    open: Vec<PushReach>,
    gap_below: f64,
    depth_below: f64,
    out: Pushed,
    phase: PushPhase,
}

impl PushState {
    pub(super) fn new([from, to]: [f64; 2]) -> Self {
        Self {
            open: vec![PushReach { lo: from, hi: to, gap_upper: f64::INFINITY, depth_upper: f64::INFINITY }],
            gap_below: 0.0,
            depth_below: 0.0,
            out: Pushed {
                widest: None,
                deepest: None,
                certified_gap_below_mm: None,
                certified_depth_below_mm: None,
                uncertified: None,
            },
            phase: PushPhase::Loop,
        }
    }
}

#[derive(Clone)]
enum PushPhase {
    Loop,
    Depth { step: PushReach, mid: f64, gap: f64 },
    ClimbWidest(ClimbState<MotionClearance>),
    ClimbDeepest(ClimbState<MotionInterference>),
}

impl Sweep<'_> {
    pub(super) fn catches_resumable(&mut self, fixed: &Body, deeper_than: f64, state: &mut CatchState) -> Result<Caught> {
        if kind_of(&self.moving.solid)? == Kind::Surface || kind_of(&fixed.solid)? == Kind::Surface {
            bail!("catches reads how deep two solids overlap, and a surface has no depth; thicken it first (.thicken(t))");
        }
        let solid = self.moving.solid.clone();
        loop {
            match &mut state.phase {
                CatchPhase::Loop => {
                    let Some(i) = state.open.iter().enumerate().max_by(|a, b| a.1.upper.total_cmp(&b.1.upper)).map(|(i, _)| i) else {
                        state.out.certified_below_mm = Some(state.proven_below);
                        return Ok(state.out.clone());
                    };
                    let step = state.open[i];
                    if step.upper < deeper_than {
                        state.open.swap_remove(i);
                        state.proven_below = state.proven_below.max(step.upper);
                        continue;
                    }
                    if self.measurements >= CATCH_BUDGET {
                        state.out.uncertified = Some(format!(
                            "between {} and {} {} may reach up to {} mm into {} and the sweep could not settle whether it \
                             reaches the {deeper_than} mm the check asks for in {CATCH_BUDGET} measurements; narrow the range to \
                             where the catch happens",
                            self.unit.at(step.lo),
                            self.unit.at(step.hi),
                            self.moving.name,
                            round(step.upper),
                            fixed.name,
                        ));
                        return Ok(state.out.clone());
                    }
                    let mid = 0.5 * (step.lo + step.hi);
                    let touches = self.distance(&solid, &fixed.solid, mid, &fixed.name)?.0 <= TOUCH_MM;
                    state.open.swap_remove(i);
                    if touches {
                        state.phase = CatchPhase::Depth { step, mid };
                    } else {
                        self.finish_catch_step(fixed, step, mid, 0.0, state);
                    }
                }
                CatchPhase::Depth { step, mid } => {
                    let (step, mid) = (*step, *mid);
                    let here = self.depth(fixed, mid)?;
                    let depth = here.depth_mm;
                    if state.out.deepest.as_ref().is_none_or(|d| depth > d.depth_mm) {
                        state.out.deepest = Some(here);
                    }
                    if depth >= deeper_than {
                        state.phase = CatchPhase::Climb(ClimbState::new(mid, DEPTH_BUDGET, self.range));
                    } else {
                        self.finish_catch_step(fixed, step, mid, depth, state);
                        state.phase = CatchPhase::Loop;
                    }
                }
                CatchPhase::Climb(climb) => {
                    state.out.deepest = Some(self.resume_climb(climb, |sweep, t| sweep.depth(fixed, t), |found| found.depth_mm)?);
                    return Ok(state.out.clone());
                }
            }
        }
    }

    fn finish_catch_step(&self, fixed: &Body, step: CatchReach, mid: f64, depth: f64, state: &mut CatchState) {
        let slack = self.solid_slack(fixed, step.lo, step.hi);
        if slack < FLOOR_MM {
            state.proven_below = state.proven_below.max(depth);
            return;
        }
        state.open.push(CatchReach { lo: step.lo, hi: mid, upper: depth + slack });
        state.open.push(CatchReach { lo: mid, hi: step.hi, upper: depth + slack });
    }

    pub(super) fn pushes_resumable(&mut self, fixed: &Body, within: f64, state: &mut PushState) -> Result<Pushed> {
        if kind_of(&self.moving.solid)? == Kind::Surface || kind_of(&fixed.solid)? == Kind::Surface {
            bail!("pushes reads how far two solids stand apart or overlap, and a surface has no depth; thicken it first (.thicken(t))");
        }
        let solid = self.moving.solid.clone();
        loop {
            match &mut state.phase {
                PushPhase::Loop => {
                    let Some(i) = state.open.iter().enumerate().max_by(|a, b| a.1.worst().total_cmp(&b.1.worst())).map(|(i, _)| i) else {
                        state.out.certified_gap_below_mm = Some(state.gap_below);
                        state.out.certified_depth_below_mm = Some(state.depth_below);
                        return Ok(state.out.clone());
                    };
                    let step = state.open[i];
                    if step.worst() <= within {
                        state.open.swap_remove(i);
                        state.gap_below = state.gap_below.max(step.gap_upper);
                        state.depth_below = state.depth_below.max(step.depth_upper);
                        continue;
                    }
                    if self.spent >= PUSH_BUDGET {
                        state.out.uncertified = Some(format!(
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
                        return Ok(state.out.clone());
                    }
                    let mid = 0.5 * (step.lo + step.hi);
                    let (gap, closest) = self.distance(&solid, &fixed.solid, mid, &fixed.name)?;
                    state.open.swap_remove(i);
                    if gap <= TOUCH_MM {
                        state.phase = PushPhase::Depth { step, mid, gap };
                    } else {
                        if state.out.widest.as_ref().is_none_or(|w| gap > w.clearance_mm) {
                            state.out.widest = Some(MotionClearance {
                                clearance_mm: gap,
                                at: mid,
                                against: fixed.name.clone(),
                                closest_mm: closest,
                            });
                        }
                        if gap > within {
                            state.phase = PushPhase::ClimbWidest(ClimbState::new(mid, DEPTH_BUDGET, self.range));
                        } else {
                            self.finish_push_step(fixed, step, mid, gap, 0.0, state);
                        }
                    }
                }
                PushPhase::Depth { step, mid, gap } => {
                    let (step, mid, gap) = (*step, *mid, *gap);
                    let here = self.depth(fixed, mid)?;
                    let depth = here.depth_mm;
                    if state.out.deepest.as_ref().is_none_or(|d| depth > d.depth_mm) {
                        state.out.deepest = Some(here);
                    }
                    if gap > within {
                        state.phase = PushPhase::ClimbWidest(ClimbState::new(mid, DEPTH_BUDGET, self.range));
                    } else if depth > within {
                        state.phase = PushPhase::ClimbDeepest(ClimbState::new(mid, DEPTH_BUDGET, self.range));
                    } else {
                        self.finish_push_step(fixed, step, mid, gap, depth, state);
                        state.phase = PushPhase::Loop;
                    }
                }
                PushPhase::ClimbWidest(climb) => {
                    state.out.widest = Some(self.resume_climb(
                        climb,
                        |sweep, t| {
                            let (d, closest) = sweep.distance(&solid, &fixed.solid, t, &fixed.name)?;
                            Ok(MotionClearance { clearance_mm: d, at: t, against: fixed.name.clone(), closest_mm: closest })
                        },
                        |found| found.clearance_mm,
                    )?);
                    return Ok(state.out.clone());
                }
                PushPhase::ClimbDeepest(climb) => {
                    state.out.deepest = Some(self.resume_climb(climb, |sweep, t| sweep.depth(fixed, t), |found| found.depth_mm)?);
                    return Ok(state.out.clone());
                }
            }
        }
    }

    fn finish_push_step(&self, fixed: &Body, step: PushReach, mid: f64, gap: f64, depth: f64, state: &mut PushState) {
        let slack = self.solid_slack(fixed, step.lo, step.hi);
        if slack < FLOOR_MM {
            state.gap_below = state.gap_below.max(gap);
            state.depth_below = state.depth_below.max(depth);
            return;
        }
        for [lo, hi] in [[step.lo, mid], [mid, step.hi]] {
            state.open.push(PushReach { lo, hi, gap_upper: gap + slack, depth_upper: depth + slack });
        }
    }
}
