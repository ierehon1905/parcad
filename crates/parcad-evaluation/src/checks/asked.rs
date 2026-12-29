//! What the checks ask the worker that made the build, what it answers, and
//! what they come to while it has not answered all of it.

use super::ChecksReport;
use parcad_occt::protocol::{HoleMeasure, MechanismMeasure, MechanismSpec, MotionMeasure, MotionSpec, MotionsLeft, ThicknessResult};

/// What a check asks the worker that made the build, and only when one asks.
pub struct Measures<'a> {
    /// The thickness sweep at a threshold: once per `wall` check.
    pub wall: &'a mut dyn FnMut(f64) -> Result<ThicknessResult, String>,
    /// Every round hole: once, for any number of `holes` checks.
    pub holes: &'a mut dyn FnMut() -> Result<Vec<HoleMeasure>, String>,
    /// Every motion swept and each mechanism driven through its range, in one
    /// request: once, for any number of `turns`, `slides`, `moves` and
    /// `pushes` checks, one answer per spec and per mechanism check in order.
    pub moving: &'a mut dyn FnMut(&[MotionSpec], &[MechanismSpec]) -> Result<Moved, String>,
}

/// What the worker answers for the checks that move a body.
pub enum Moved {
    Measured { motions: Vec<MotionMeasure>, mechanism: Vec<MechanismMeasure> },
    /// It answered before every pair was in: a slot per check, filled where
    /// the pairs that were in judge it or fail it already.
    Waiting { left: MotionsLeft, motions: Vec<Option<MotionMeasure>>, mechanism: Vec<Option<MechanismMeasure>> },
}

/// Every check judged, or what the checks that move a body are still waiting on.
pub enum Judged {
    Done(ChecksReport),
    /// With what fails already, where a check does: the pairs left cannot make it hold.
    Waiting { left: MotionsLeft, failing: Option<ChecksReport> },
}

impl Judged {
    /// The report, for a caller that gave the worker all the time it needed.
    pub fn done(self) -> Result<ChecksReport, String> {
        match self {
            Judged::Done(report) => Ok(report),
            Judged::Waiting { left, .. } => Err(format!("{} of {} motion pairs are still to sweep, with no time limit given", left.of - left.swept, left.of)),
        }
    }
}

/// What a report that fails before its motions are all in is based on.
pub(super) fn so_far(left: MotionsLeft, not_judged: usize) -> String {
    let others = match not_judged {
        0 => String::new(),
        1 => "; 1 other check has no verdict yet".to_string(),
        n => format!("; {n} other checks have no verdict yet"),
    };
    format!("found with {} of {} motion pairs measured: one of the others may come nearer or go deeper{others}", left.swept, left.of)
}
