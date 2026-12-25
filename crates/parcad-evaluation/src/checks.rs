//! Judging a part's own checks against what its build measured.
//!
//! Every check reads a number the snapshot already carries — `between_bodies`,
//! `size`, `tag_extents`, `stands_on`, `bodies`, `watertight` — except `wall`
//! and `holes`, which ask the worker that made the build: the thickness sweep
//! and the holes, through the measures the caller hands in. The verdict goes
//! first in the reply, and a failure carries the measurement and where it was
//! taken: what the author asked and what the kernel found, in one place.

use crate::{round_mm, round_point, BodyFit, EvaluationSnapshot};
use parcad_core::checks::{dimensions, Check, CheckKind, Motion as CheckMotion, Names, MATCH_MM};
use parcad_core::graph::Doc;
use parcad_core::mechanism::{JointKind, Linkage};
use parcad_core::view::Axis;
use parcad_occt::protocol::{
    HoleMeasure, MechanismCheck, MechanismMeasure, MechanismSpec, Motion, MotionMeasure, MotionReading, MotionSpec,
    MotionsLeft, ThicknessResult, ThicknessSample, ThinKind,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

mod wall;
use wall::judge_wall;

type StaticStr = &'static str;

fn de_check_verdict<'de, D: Deserializer<'de>>(d: D) -> Result<StaticStr, D::Error> {
    match String::deserialize(d)?.as_str() {
        "passed" => Ok("passed"),
        "failed" => Ok("failed"),
        other => Err(serde::de::Error::custom(format!("unknown check verdict {other:?}"))),
    }
}

fn de_motion_verdict<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    match String::deserialize(d)?.as_str() {
        "passed" => Ok("passed"),
        "failed" => Ok("failed"),
        "uncertified" => Ok("uncertified"),
        other => Err(serde::de::Error::custom(format!("unknown motion verdict {other:?}"))),
    }
}

fn de_mechanism_kind<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    match String::deserialize(d)?.as_str() {
        "moves" => Ok("moves"),
        "pushes" => Ok("pushes"),
        other => Err(serde::de::Error::custom(format!("unknown mechanism kind {other:?}"))),
    }
}

/// Every check the part carries, judged: `passed` when nothing failed —
/// four words when there is nothing to say — or `failed` with each failure
/// named, measured and located.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChecksReport {
    /// `passed` or `failed`.
    #[serde(deserialize_with = "de_check_verdict")]
    pub verdict: StaticStr,
    /// How many of the part's checks hold.
    pub passed: usize,
    /// The ones that do not, worst first in the script's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<FailedCheck>,
    /// Every `turns` and `slides` check, measured, whether it held or not:
    /// the motion and the pose it came nearest at, which is what a viewer
    /// needs to show it moving.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motions: Vec<MotionReport>,
    /// Every `moves` and `pushes` check, measured over the whole drive
    /// whether it held or not: the pair and drive value it is worst at, and
    /// every moving body's pose there, which is what a viewer jumps to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mechanism: Vec<MechanismReport>,
}

/// One mechanism check as measured along the drive. Every number is the
/// kernel's at a pose the bodies were put in; `poses` are the transforms a
/// viewer applies to each moving body as drawn to show that pose.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MechanismReport {
    /// The check as the script wrote it.
    pub check: String,
    /// `passed`, `failed`, or `uncertified` — the drive could not be proven
    /// within the sweep's budget, which fails the check.
    #[serde(deserialize_with = "de_motion_verdict")]
    pub verdict: StaticStr,
    /// `moves` or `pushes`.
    #[serde(deserialize_with = "de_mechanism_kind")]
    pub kind: StaticStr,
    /// The pair the numbers below are about: the worst of a `moves` check's
    /// pairs, or the pair `pushes` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<String>,
    /// For `moves`: the least clearance of any pair at any drive value, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least_clearance_mm: Option<f64>,
    /// For `pushes`: the widest the two stood apart at any drive value, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widest_gap_mm: Option<f64>,
    /// How deep one reaches into the other at the pose reported, mm; present
    /// when they interfere somewhere in the drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest_mm: Option<f64>,
    /// The drive value the numbers above were measured at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_drive: Option<f64>,
    /// A point on `a` at that pose, then one on `b`; or where the bite is
    /// deepest, twice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closest_mm: Option<[[f64; 3]; 2]>,
    /// Every moving body's pose at `at_drive`, row-major 4×4.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub poses: BTreeMap<String, [f64; 16]>,
    /// For `moves`: a clearance proven for every pair at every drive value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_above_mm: Option<f64>,
    /// For `pushes`: a gap, and a depth, proven never exceeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_gap_below_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_depth_below_mm: Option<f64>,
    /// Why the sweep could not finish, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertified: Option<String>,
    /// How many exact measurements the sweep took.
    pub measurements: usize,
}

/// The part's mechanism as the reply carries it: every joint resolved to a
/// unit axis, its parent and its knots, so a viewer plays it without reading
/// the script, checked or not.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct MechanismPath {
    pub drive: [f64; 2],
    pub joints: Vec<JointPath>,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct JointPath {
    pub body: String,
    /// The body this one is carried by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// `turn`, `slide` or `rides`.
    pub kind: &'static str,
    /// Unit: a turn's axis or a slide's direction. Absent for a ride.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
    /// A point on a turn's axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 3]>,
    /// `[t, value]` pairs, the value in degrees or mm, straight between them.
    pub knots: Vec<[f64; 2]>,
}

impl From<&Linkage> for MechanismPath {
    fn from(linkage: &Linkage) -> Self {
        Self {
            drive: linkage.drive,
            joints: linkage
                .joints
                .iter()
                .map(|j| JointPath {
                    body: j.body.clone(),
                    parent: j.parent.clone(),
                    kind: match j.kind {
                        JointKind::Turn => "turn",
                        JointKind::Slide => "slide",
                        JointKind::Rides => "rides",
                    },
                    axis: j.axis.map(crate::round_dir),
                    at: j.at.map(round_point),
                    knots: j.knots.clone(),
                })
                .collect(),
        }
    }
}

/// One motion check as measured over its whole range. Every number is the
/// kernel's at a pose the body was put in; `worst_pose` is the transform a
/// viewer applies to the body as drawn to show that pose.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MotionReport {
    /// The check as the script wrote it.
    pub check: String,
    /// `passed`, `failed`, or `uncertified` — the range could not be proven
    /// within the sweep's budget, which fails the check.
    #[serde(deserialize_with = "de_motion_verdict")]
    pub verdict: StaticStr,
    /// The body that moves.
    pub body: String,
    #[serde(flatten)]
    pub path: MotionPath,
    /// The least clearance measured at any pose of the range, mm, and the
    /// body it is to; absent when the body interferes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least_clearance_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<String>,
    /// The pose that clearance, or the deepest interference, was measured at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_degrees: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<f64>,
    /// A point on the moving body at that pose, then one on `against`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closest_mm: Option<[[f64; 3]; 2]>,
    /// A clearance proven at every pose of the range, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_above_mm: Option<f64>,
    /// How deep the body reaches into `against` at the pose above, mm, and
    /// where; present when it interferes somewhere in the range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest_at_mm: Option<[f64; 3]>,
    /// The pose the two first meet at, coming from the start of the range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches_from_degrees: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches_from_mm: Option<f64>,
    /// Row-major 4×4, taking the body as drawn to the pose reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worst_pose: Option<[f64; 16]>,
    /// Why the sweep could not finish, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertified: Option<String>,
    /// How many exact measurements the sweep took.
    pub measurements: usize,
}

/// The motion itself, as the check resolved it: a unit axis or direction and
/// the range, so a viewer never reads the script to animate it.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotionPath {
    Turn { axis: [f64; 3], at: [f64; 3], degrees: [f64; 2] },
    Slide { direction: [f64; 3], mm: [f64; 2] },
}

impl From<&Motion> for MotionPath {
    fn from(motion: &Motion) -> Self {
        match motion {
            Motion::Turn { axis, at, degrees } => MotionPath::Turn { axis: crate::round_dir(*axis), at: round_point(*at), degrees: *degrees },
            Motion::Slide { direction, mm } => MotionPath::Slide { direction: crate::round_dir(*direction), mm: *mm },
        }
    }
}

impl ChecksReport {
    pub fn failing(&self) -> bool {
        !self.failed.is_empty()
    }
}

/// One check that did not hold, with what was measured in its place.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FailedCheck {
    /// The check as the script wrote it: `clear top↔stacks atLeast 0.2`.
    pub check: String,
    /// For a check about the request — `size: { is }`, `holes`, `feature` —
    /// what differs from it, in words: `2 Ø6 holes along z, not 4`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mismatch: Option<String>,
    /// For a check on a group: the pair the numbers are about, the worst of
    /// those it stands for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub between: Option<[String; 2]>,
    /// For a check on a group: how many of its other pairs fail too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_failing: Option<String>,
    /// What was measured, for a check about a distance: the clearance found,
    /// the thinnest wall, in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_mm: Option<f64>,
    /// What was measured, for `interferes`: the volume shared, in mm³.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_mm3: Option<f64>,
    /// What was measured, for `touching`: the surface shared, in mm².
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_mm2: Option<f64>,
    /// What was measured, for a check about a count, a fraction, a size or a
    /// verdict: the value found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured: Option<serde_json::Value>,
    /// Where: the two closest points of a pair, or a thin wall's two faces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[[f64; 3]; 2]>,
    /// For a thin wall: the tags of the two faces the material lies between.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opposite_surface_of: Option<String>,
    /// The script's own reason for the check, echoed back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

impl FailedCheck {
    fn of(check: &Check) -> Self {
        Self {
            check: check.sentence(),
            measured_mm: None,
            measured_mm3: None,
            measured_mm2: None,
            measured: None,
            mismatch: None,
            between: None,
            also_failing: None,
            at: None,
            surface_of: None,
            opposite_surface_of: None,
            why: check.why.clone(),
        }
    }

    /// The failure in one sentence, for a refusal.
    pub fn sentence(&self) -> String {
        let measured = if let Some(mismatch) = &self.mismatch {
            format!("measured {mismatch}")
        } else if let Some(mm) = self.measured_mm {
            format!("measured {mm} mm")
        } else if let Some(mm3) = self.measured_mm3 {
            format!("measured {mm3} mm³")
        } else if let Some(mm2) = self.measured_mm2 {
            format!("measured {mm2} mm²")
        } else if let Some(value) = &self.measured {
            format!("measured {value}")
        } else {
            "not measurable on this build".to_string()
        };
        let between = self.between.as_ref().map(|[a, b]| format!(" between {a} and {b}")).unwrap_or_default();
        let also = self.also_failing.as_ref().map(|also| format!(", and {also} fail")).unwrap_or_default();
        let measured = format!("{measured}{between}{also}");
        match &self.why {
            Some(why) => format!("{} {measured} ({why})", self.check),
            None => format!("{} {measured}", self.check),
        }
    }
}

/// What a check asks the worker that made the build, and only when one asks.
pub struct Measures<'a> {
    /// The thickness sweep at a threshold: once per `wall` check.
    pub wall: &'a mut dyn FnMut(f64) -> Result<ThicknessResult, String>,
    /// Every round hole: once, for any number of `holes` checks.
    pub holes: &'a mut dyn FnMut() -> Result<Vec<HoleMeasure>, String>,
    /// Every motion swept and the mechanism driven through its range, in one
    /// request: once, for any number of `turns`, `slides`, `moves` and
    /// `pushes` checks, one answer per spec and per mechanism check in order.
    pub moving: &'a mut dyn FnMut(&[MotionSpec], Option<&MechanismSpec>) -> Result<Moved, String>,
}

/// What the worker answers for the checks that move a body.
pub enum Moved {
    Measured { motions: Vec<MotionMeasure>, mechanism: Vec<MechanismMeasure> },
    /// Its time ran out first: no check that moves a body is judged yet.
    Waiting(MotionsLeft),
}

/// Every check judged, or what the checks that move a body are still waiting on.
pub enum Judged {
    Done(ChecksReport),
    Waiting(MotionsLeft),
}

impl Judged {
    /// The report, for a caller that gave the worker all the time it needed.
    pub fn done(self) -> Result<ChecksReport, String> {
        match self {
            Judged::Done(report) => Ok(report),
            Judged::Waiting(left) => Err(format!("{} of {} motion pairs are still to sweep, with no time limit given", left.of - left.swept, left.of)),
        }
    }
}

/// Judge every check in `doc` against `snapshot`, asking `measure` for what
/// the snapshot does not carry.
pub fn judge(doc: &Doc, snapshot: &EvaluationSnapshot, measure: Measures) -> Result<Judged, String> {
    let Measures { wall, holes, moving } = measure;
    let names = doc.names();
    let specs: Vec<MotionSpec> = doc.checks.iter().filter_map(|check| motion_spec(check, &names)).collect();
    let linkage = match (&doc.mechanism, doc.checks.iter().any(|c| c.moves.is_some() || c.pushes.is_some())) {
        (Some(declared), true) => Some(declared.resolve()?),
        _ => None,
    };
    let mechanism_spec = linkage.as_ref().map(|linkage| {
        let checks = doc.checks.iter().filter_map(|check| mechanism_check(check, linkage, &names, &doc.checks)).collect();
        MechanismSpec { linkage: linkage.clone(), checks }
    });
    let (motions, mechanism) = if specs.is_empty() && mechanism_spec.is_none() {
        (Vec::new(), Vec::new())
    } else {
        match moving(&specs, mechanism_spec.as_ref())? {
            Moved::Measured { motions, mechanism } => (motions, mechanism),
            Moved::Waiting(left) => return Ok(Judged::Waiting(left)),
        }
    };
    let mut measured_motions = motions.into_iter();
    let mut measured_mechanism = mechanism.into_iter();
    let found_holes = if doc.checks.iter().any(|check| check.holes.is_some()) { holes()? } else { Vec::new() };
    let mut reports = Vec::new();
    let mut mechanism_reports = Vec::new();
    let mut failed = Vec::new();
    for check in &doc.checks {
        let kind = check.kind().map_err(|why| format!("check {}: {why}", check.sentence()))?;
        let failure = match kind {
            CheckKind::Clear | CheckKind::Interferes | CheckKind::Touching => judge_pairs(check, kind, &names, snapshot),
            CheckKind::Turns | CheckKind::Slides => {
                let measured = measured_motions
                    .next()
                    .ok_or_else(|| format!("the kernel answered fewer motions than were asked; none for {}", check.sentence()))?;
                let (report, failure) = judge_motion(check, &measured);
                reports.push(report);
                failure
            }
            CheckKind::Moves | CheckKind::Pushes => {
                let measured = measured_mechanism
                    .next()
                    .ok_or_else(|| format!("the kernel answered fewer mechanism checks than were asked; none for {}", check.sentence()))?;
                let linkage = linkage.as_ref().ok_or_else(|| format!("{} needs a mechanism, and the part declares none", check.sentence()))?;
                let (report, failure) = judge_mechanism(check, linkage, &measured);
                mechanism_reports.push(report);
                failure
            }
            CheckKind::Wall => judge_wall(check, wall)?,
            CheckKind::Size => judge_size(check, snapshot),
            CheckKind::Holes => judge_holes(check, &found_holes),
            CheckKind::Feature => judge_feature(check, snapshot),
            CheckKind::StandsOn => {
                let least = check.stands_on.as_ref().expect("standsOn").at_least;
                let fraction = snapshot.stands_on.as_ref().map(|s| s.footprint_fraction);
                (fraction.unwrap_or(0.0) < least).then(|| {
                    let mut f = FailedCheck::of(check);
                    f.measured = Some(match fraction {
                        Some(fraction) => serde_json::json!(fraction),
                        None => serde_json::json!("no bed contact: the part is a surface"),
                    });
                    f
                })
            }
            CheckKind::Bodies => {
                let want = check.bodies.expect("bodies");
                (snapshot.bodies != want).then(|| {
                    let mut f = FailedCheck::of(check);
                    f.measured = Some(serde_json::json!(snapshot.bodies));
                    f
                })
            }
            CheckKind::Watertight => (snapshot.watertight != Some(true)).then(|| {
                let mut f = FailedCheck::of(check);
                f.measured = Some(match snapshot.watertight {
                    Some(closed) => serde_json::json!(closed),
                    None => serde_json::json!("a surface, which has no inside to close"),
                });
                f
            }),
        };
        failed.extend(failure);
    }
    Ok(Judged::Done(ChecksReport {
        verdict: if failed.is_empty() { "passed" } else { "failed" },
        passed: doc.checks.len() - failed.len(),
        failed,
        motions: reports,
        mechanism: mechanism_reports,
    }))
}

/// What the kernel is asked to sweep for a mechanism check: the pairs a
/// `moves` check reads once the pushed pairs are out, or the pair `pushes`
/// names, each with its limit. `None` for every other kind of check.
fn mechanism_check(check: &Check, linkage: &Linkage, names: &Names, checks: &[Check]) -> Option<MechanismCheck> {
    if check.moves.is_some() {
        let pairs = check.moving_pairs(linkage, names, checks).into_iter().map(|[a, b]| [a.to_owned(), b.to_owned()]).collect();
        return Some(MechanismCheck::Moves { pairs, at_least_mm: check.at_least.unwrap_or(0.0) });
    }
    let pair = check.pushes.clone()?;
    Some(MechanismCheck::Pushes { pair, within_mm: check.within.unwrap_or(0.0) })
}


/// The pose a mechanism check is worst at, and what it measured there.
enum Worst<'a> {
    Bite(&'a parcad_occt::protocol::PairInterference),
    Gap(&'a parcad_occt::protocol::PairClearance),
}

/// A mechanism check against what its sweep measured: the report every
/// reply carries, and the failure when it did not hold.
fn judge_mechanism(check: &Check, linkage: &Linkage, measured: &MechanismMeasure) -> (MechanismReport, Option<FailedCheck>) {
    let pushing = check.pushes.is_some();
    let at_least = check.at_least.unwrap_or(0.0);
    let within = check.within.unwrap_or(0.0);
    let at = |t: f64| format!("drive {}", round_mm(t));
    // The pose a viewer should show and the sentence that fails the check:
    // a bite past the limit, a gap past it, a clearance under it; else the
    // nearest pose measured, which a passing check still reports.
    let bite = measured.deepest.as_ref().filter(|deep| !pushing || deep.depth_mm > within);
    let gap = measured.widest_gap.as_ref().filter(|gap| gap.clearance_mm > within);
    let near = measured.least.as_ref().filter(|least| least.clearance_mm < at_least);
    let (worst, mismatch) = match (bite, gap, near) {
        (Some(deep), _, _) => {
            let past = if pushing { format!(", past {within}") } else { String::new() };
            (Some(Worst::Bite(deep)), Some(format!("{} bites {} mm into {} at {}{past}", deep.a, round_mm(deep.depth_mm), deep.b, at(deep.at_drive))))
        }
        (None, Some(gap), _) => (
            Some(Worst::Gap(gap)),
            Some(format!("{} and {} open {} mm apart at {}, past {within}", gap.a, gap.b, round_mm(gap.clearance_mm), at(gap.at_drive))),
        ),
        (None, None, Some(least)) => (
            Some(Worst::Gap(least)),
            Some(format!("{} and {} come within {} mm at {}, under {at_least}", least.a, least.b, round_mm(least.clearance_mm), at(least.at_drive))),
        ),
        (None, None, None) => {
            let shown = measured.least.as_ref().or(measured.widest_gap.as_ref()).map(Worst::Gap).or(measured.deepest.as_ref().map(Worst::Bite));
            let proven = match pushing {
                true => measured.certified_gap_below_mm.is_some() && measured.certified_depth_below_mm.is_some(),
                false => measured.certified_above_mm.is_some(),
            };
            let unproven = measured
                .uncertified
                .clone()
                .or_else(|| (!proven).then(|| "the sweep reported no bound for the drive, so nothing is proven".to_string()));
            (shown, unproven)
        }
    };
    let mut report = MechanismReport {
        check: check.sentence(),
        verdict: "passed",
        kind: if pushing { "pushes" } else { "moves" },
        a: None,
        b: None,
        least_clearance_mm: measured.least.as_ref().map(|l| round_mm(l.clearance_mm)),
        widest_gap_mm: measured.widest_gap.as_ref().map(|g| round_mm(g.clearance_mm)),
        deepest_mm: measured.deepest.as_ref().map(|d| round_mm(d.depth_mm)),
        at_drive: None,
        closest_mm: None,
        poses: BTreeMap::new(),
        certified_above_mm: measured.certified_above_mm.filter(|c| c.is_finite()).map(round_mm),
        certified_gap_below_mm: measured.certified_gap_below_mm.map(round_mm),
        certified_depth_below_mm: measured.certified_depth_below_mm.map(round_mm),
        uncertified: measured.uncertified.clone(),
        measurements: measured.measurements,
    };
    let measured_mm = match &worst {
        Some(Worst::Bite(deep)) => {
            report.a = Some(deep.a.clone());
            report.b = Some(deep.b.clone());
            report.at_drive = Some(round_mm(deep.at_drive));
            report.closest_mm = Some([round_point(deep.deepest_mm); 2]);
            Some(round_mm(deep.depth_mm))
        }
        Some(Worst::Gap(gap)) => {
            report.a = Some(gap.a.clone());
            report.b = Some(gap.b.clone());
            report.at_drive = Some(round_mm(gap.at_drive));
            report.closest_mm = Some([round_point(gap.closest_mm[0]), round_point(gap.closest_mm[1])]);
            Some(round_mm(gap.clearance_mm))
        }
        None => None,
    };
    if let Some(t) = report.at_drive {
        report.poses = linkage.poses(t).into_iter().collect();
    }
    let Some(mismatch) = mismatch else {
        return (report, None);
    };
    let budget_ran_out = bite.is_none() && gap.is_none() && near.is_none() && measured.uncertified.is_some();
    report.verdict = if budget_ran_out { "uncertified" } else { "failed" };
    let mut failure = FailedCheck::of(check);
    failure.mismatch = Some(mismatch);
    failure.measured_mm = measured_mm;
    failure.at = report.closest_mm;
    (report, Some(failure))
}


/// What the kernel is asked to sweep for a motion check: the motion with
/// its axis resolved to a unit vector, the bodies it is read against, and
/// which reading. `None` for every other kind of check.
fn motion_spec(check: &Check, names: &Names) -> Option<MotionSpec> {
    let motion = check.motion()?;
    // Validated by the envelope before the build; an unreadable axis here
    // is a motion the kernel is not asked about, and the judge says so.
    let (path, frame) = match motion {
        CheckMotion::Turn(t) => match &t.frame {
            Some(f) => (Motion::Turn { axis: [0.0, 0.0, 1.0], at: [0.0; 3], degrees: t.degrees }, Some(f.clone())),
            None => (Motion::Turn { axis: t.about.as_ref()?.unit().ok()?, at: t.at.unwrap_or([0.0; 3]), degrees: t.degrees }, None),
        },
        CheckMotion::Slide(s) => match &s.frame {
            Some(f) => (Motion::Slide { direction: [0.0, 0.0, 1.0], mm: s.mm }, Some(f.clone())),
            None => (Motion::Slide { direction: s.along.as_ref()?.unit().ok()?, mm: s.mm }, None),
        },
    };
    let reading = match check.catches {
        Some(_) => MotionReading::Catches { deeper_than_mm: check.deeper_than.unwrap_or(0.0) },
        None => MotionReading::Clear { at_least_mm: check.at_least.unwrap_or(0.0) },
    };
    Some(MotionSpec {
        body: motion.body().to_owned(),
        motion: path,
        frame,
        against: check.against(names).into_iter().map(str::to_owned).collect(),
        reading,
    })
}

/// A motion check against what its sweep measured: the report every reply
/// carries, and the failure when it did not hold.
fn judge_motion(check: &Check, measured: &MotionMeasure) -> (MotionReport, Option<FailedCheck>) {
    let motion = check.motion().expect("a motion check describes a motion");
    let unit = motion.unit();
    let turning = matches!(measured.motion, Motion::Turn { .. });
    let pose = |t: f64| -> (Option<f64>, Option<f64>) { if turning { (Some(round_mm(t)), None) } else { (None, Some(round_mm(t))) } };
    let mut report = MotionReport {
        check: check.sentence(),
        verdict: "passed",
        body: measured.body.clone(),
        path: MotionPath::from(&measured.motion),
        least_clearance_mm: None,
        against: None,
        at_degrees: None,
        at_mm: None,
        closest_mm: None,
        certified_above_mm: measured.certified_above_mm.filter(|c| c.is_finite()).map(round_mm),
        deepest_mm: None,
        deepest_at_mm: None,
        touches_from_degrees: None,
        touches_from_mm: None,
        worst_pose: None,
        uncertified: measured.uncertified.clone(),
        measurements: measured.measurements,
    };
    let mut failure = FailedCheck::of(check);
    // The pose a viewer should show: where it bites, else where it is nearest.
    let shown = measured.deepest.as_ref().map(|d| d.at).or(measured.least.as_ref().map(|l| l.at));
    if let Some(t) = shown {
        (report.at_degrees, report.at_mm) = pose(t);
        report.worst_pose = Some(measured.motion.transform(t));
    }
    if let Some(least) = &measured.least {
        report.least_clearance_mm = Some(round_mm(least.clearance_mm));
        report.against = Some(least.against.clone());
        report.closest_mm = Some([round_point(least.closest_mm[0]), round_point(least.closest_mm[1])]);
    }
    if let Some(deep) = &measured.deepest {
        report.deepest_mm = Some(round_mm(deep.depth_mm));
        report.deepest_at_mm = Some(round_point(deep.deepest_mm));
        report.against = Some(deep.against.clone());
        if let Some(from) = deep.touches_from {
            (report.touches_from_degrees, report.touches_from_mm) = pose(from);
        }
    }
    let at = |t: f64| format!("{}{unit}", round_mm(t));
    let mismatch = match (check.catches.as_deref(), check.deeper_than, check.at_least.unwrap_or(0.0)) {
        (Some(caught), Some(deeper_than), _) => match &measured.deepest {
            Some(deep) if deep.depth_mm >= deeper_than => None,
            _ if measured.uncertified.is_some() => measured.uncertified.clone(),
            Some(deep) => Some(format!(
                "never reaches {deeper_than} mm into {caught}; at most {} mm deep, at {}",
                round_mm(deep.depth_mm),
                at(deep.at)
            )),
            None => Some(format!(
                "never touches {caught}{}",
                measured.certified_below_mm.filter(|b| *b > 0.0).map(|b| format!(" by more than {} mm", round_mm(b))).unwrap_or_default()
            )),
        },
        (_, _, at_least) => match (&measured.deepest, &measured.least) {
            (Some(deep), _) => Some(format!(
                "interferes with {}{}, {} mm deep at {}",
                deep.against,
                deep.touches_from.map(|from| format!(" from {}", at(from))).unwrap_or_default(),
                round_mm(deep.depth_mm),
                at(deep.at)
            )),
            _ if measured.uncertified.is_some() => measured.uncertified.clone(),
            (None, Some(least)) if least.clearance_mm < at_least => Some(format!(
                "{} mm from {} at {}, under {at_least}",
                round_mm(least.clearance_mm),
                least.against,
                at(least.at)
            )),
            (None, _) if measured.certified_above_mm.is_none() => {
                Some("the sweep reported no bound for the range, so nothing is proven".to_string())
            }
            _ => None,
        },
    };
    let Some(mismatch) = mismatch else {
        return (report, None);
    };
    report.verdict = if measured.uncertified.is_some() { "uncertified" } else { "failed" };
    failure.mismatch = Some(mismatch);
    failure.measured_mm = report.deepest_mm.or(report.least_clearance_mm);
    failure.at = report.closest_mm.or(report.deepest_at_mm.map(|p| [p, p]));
    (report, Some(failure))
}

/// `is` to the request's rounding plus the mesh's resolution, which the
/// snapshot's size is measured on; `max` as a box the part must fit in.
fn judge_size(check: &Check, snapshot: &EvaluationSnapshot) -> Option<FailedCheck> {
    let size = check.size.as_ref().expect("size");
    let mut wrong = Vec::new();
    for axis in Axis::ALL {
        let got = snapshot.size[axis.index()];
        if let Some(want) = size.is.map(|is| is[axis.index()]).filter(|want| (got - want).abs() > MATCH_MM + snapshot.resolution_mm) {
            wrong.push(format!("{} is {got}, not {want}", axis.name()));
        }
        if let Some(limit) = size.max.map(|max| max[axis.index()]).filter(|limit| got > limit + 1e-6) {
            wrong.push(format!("{} is {got}, over {limit}", axis.name()));
        }
    }
    (!wrong.is_empty()).then(|| {
        let mut f = FailedCheck::of(check);
        f.measured = Some(serde_json::json!(snapshot.size));
        f.mismatch = Some(wrong.join("; "));
        f
    })
}

/// A failure lists at most this many holes; a plate of 200 is not a reply.
const MAX_HOLES_LISTED: usize = 16;

/// The holes of the check's diameter along its axis: how many, whether each
/// goes through, and whether one stands at every place it names. A failure
/// lists every hole the part has, so a Ø12 read for a Ø6 is in front of the
/// reader rather than a count of zero.
fn judge_holes(check: &Check, found: &[HoleMeasure]) -> Option<FailedCheck> {
    let want = check.holes.as_ref().expect("holes");
    let axis = want.axis();
    let matching: Vec<&HoleMeasure> =
        found.iter().filter(|h| runs_along(h, axis) && (h.diameter_mm - want.diameter).abs() <= MATCH_MM).collect();
    let mut wrong = Vec::new();
    match want.wanted() {
        Some(n) if matching.len() != n => wrong.push(format!(
            "{} Ø{} hole{} along {}, not {n}",
            matching.len(),
            want.diameter,
            if matching.len() == 1 { "" } else { "s" },
            axis.name()
        )),
        None if matching.is_empty() => wrong.push(format!("no Ø{} hole along {}", want.diameter, axis.name())),
        _ => {}
    }
    if let Some(through) = want.through {
        for h in matching.iter().filter(|h| h.through != Some(through)) {
            let [a, b] = axis.across(h.center).map(crate::round_mm);
            let end = match h.through {
                Some(true) => "goes through",
                Some(false) => "is blind",
                None => "has one circular rim, its other end on a slanted or curved face, so through is not measured",
            };
            wrong.push(format!("the one at ({a}, {b}) {end}"));
        }
    }
    for [a, b] in &want.at {
        let here = |h: &HoleMeasure| {
            let [x, y] = axis.across(h.center);
            (x - a).hypot(y - b) <= MATCH_MM
        };
        if !matching.iter().any(|h| here(h)) {
            wrong.push(format!("none at ({a}, {b})"));
        }
    }
    if wrong.is_empty() {
        return None;
    }
    let mut f = FailedCheck::of(check);
    f.measured = Some(if found.is_empty() {
        serde_json::json!("no round hole: none of the part's circular edges is the rim of one")
    } else {
        serde_json::Value::Array(found.iter().take(MAX_HOLES_LISTED).map(described).collect())
    });
    f.mismatch = Some(wrong.join("; "));
    Some(f)
}

/// Whether a hole's unit axis is this one, either way along it.
fn runs_along(h: &HoleMeasure, axis: Axis) -> bool {
    h.axis[axis.index()].abs() >= 1.0 - 1e-6
}

/// One hole as a failure lists it: where it stands across its axis when
/// that is a model axis, its centre and direction otherwise.
fn described(h: &HoleMeasure) -> serde_json::Value {
    let mut out = serde_json::json!({ "diameter": crate::round_mm(h.diameter_mm) });
    match Axis::ALL.into_iter().find(|axis| runs_along(h, *axis)) {
        Some(axis) => {
            out["along"] = serde_json::json!(axis.name());
            out["at"] = serde_json::json!(axis.across(h.center).map(crate::round_mm));
        }
        None => {
            out["along"] = serde_json::json!(crate::round_dir(h.axis));
            out["center"] = serde_json::json!(crate::round_point(h.center));
        }
    }
    out["through"] = serde_json::json!(h.through);
    out["length_mm"] = serde_json::json!(crate::round_mm(h.length_mm));
    if let Some(body) = &h.body {
        out["body"] = serde_json::json!(body);
    }
    out
}

/// The tag's own box in the finished part against the size and centre asked.
fn judge_feature(check: &Check, snapshot: &EvaluationSnapshot) -> Option<FailedCheck> {
    let want = check.feature.as_ref().expect("feature");
    let mut f = FailedCheck::of(check);
    let Some(extent) = snapshot.tag_extents.iter().find(|e| e.tag == want.tag) else {
        f.measured = Some(serde_json::json!(format!(
            "no face of the finished part carries {}: what it made was cut away, or was itself a cut that removed nothing",
            want.tag
        )));
        f.mismatch = Some(format!("{} is not in the part", want.tag));
        return Some(f);
    };
    let off = |got: [f64; 3], asked: [f64; 3]| got.iter().zip(asked).any(|(g, a)| (g - a).abs() > MATCH_MM);
    let mut wrong = Vec::new();
    if let Some([x, y, z]) = want.size.filter(|size| off(extent.size, *size)) {
        wrong.push(format!("size is {}, not {x}×{y}×{z}", dimensions(extent.size)));
    }
    if let Some([x, y, z]) = want.center.filter(|center| off(extent.center, *center)) {
        let [gx, gy, gz] = extent.center;
        wrong.push(format!("center is ({gx}, {gy}, {gz}), not ({x}, {y}, {z})"));
    }
    (!wrong.is_empty()).then(|| {
        f.measured = Some(serde_json::json!({
            "size": extent.size,
            "center": extent.center,
            "bounds_min": extent.bounds_min,
            "bounds_max": extent.bounds_max,
        }));
        f.mismatch = Some(wrong.join("; "));
        f
    })
}

/// A check on a pair, or for a group on every pair it stands for: one failure,
/// the worst pair's, naming it and how many others fail beside it.
fn judge_pairs(check: &Check, kind: CheckKind, names: &Names, snapshot: &EvaluationSnapshot) -> Option<FailedCheck> {
    let pairs = check.pairs(names);
    if let [pair] = pairs.as_slice() {
        let named = check.pair() == Some(pair);
        return judge_pair(check, kind, pair, snapshot).map(|mut f| {
            f.between = (!named).then(|| pair.clone());
            f
        });
    }
    // Clearest last: the deepest overlap, then a touch, then the least gap.
    let badness = |f: &FailedCheck| f.measured_mm3.unwrap_or(0.0) - f.measured_mm.unwrap_or(0.0);
    let failed: Vec<([String; 2], FailedCheck)> =
        pairs.iter().filter_map(|pair| judge_pair(check, kind, pair, snapshot).map(|f| (pair.clone(), f))).collect();
    let more = failed.len().saturating_sub(1);
    let of = pairs.len();
    let (pair, mut worst) = failed.into_iter().max_by(|(_, a), (_, b)| badness(a).total_cmp(&badness(b)))?;
    if more > 0 {
        worst.also_failing = Some(format!("{more} more of the {of} pairs"));
    }
    worst.between = Some(pair);
    Some(worst)
}

fn judge_pair(check: &Check, kind: CheckKind, [a, b]: &[String; 2], snapshot: &EvaluationSnapshot) -> Option<FailedCheck> {
    let fit: Option<&BodyFit> = snapshot
        .between_bodies
        .iter()
        .find(|fit| (&fit.a == a && &fit.b == b) || (&fit.a == b && &fit.b == a));
    let Some(fit) = fit else {
        let mut f = FailedCheck::of(check);
        f.measured = Some(serde_json::json!(format!("no measurement between {a} and {b} on this build")));
        return Some(f);
    };
    let least = check.at_least.unwrap_or(0.0);
    let deep_enough = |fit: &BodyFit| match check.deeper_than {
        Some(want) => fit.depth_mm.is_some_and(|deep| deep >= want),
        None => true,
    };
    let wide_enough = |fit: &BodyFit| match check.contact_at_least {
        Some(want) => fit.contact_mm2.is_some_and(|area| area >= want),
        None => true,
    };
    let asks_gap = check.gap_at_least.is_some() || check.gap_at_most.is_some();
    let gap_held = |fit: &BodyFit| match fit.gap_mm {
        Some(gap) => check.gap_at_least.is_none_or(|least| gap >= least) && check.gap_at_most.is_none_or(|most| gap <= most),
        None => !asks_gap,
    };
    let holds = match kind {
        CheckKind::Clear => fit.verdict == "clear" && fit.clearance_mm.unwrap_or(0.0) >= least,
        CheckKind::Interferes => fit.verdict == "interfering" && fit.interference_mm3 >= least && deep_enough(fit),
        CheckKind::Touching => fit.verdict == "touching" && wide_enough(fit) && gap_held(fit),
        _ => unreachable!("not a pair check"),
    };
    if holds {
        return None;
    }
    let mut f = FailedCheck::of(check);
    match kind {
        CheckKind::Interferes => {
            f.measured_mm3 = Some(fit.interference_mm3);
            // A depth the check asked for and did not get is the measurement
            // it failed on; the volume beside it is the one that misled.
            f.measured_mm = fit.depth_mm.filter(|_| check.deeper_than.is_some());
            if fit.verdict != "interfering" {
                f.measured = Some(serde_json::json!(fit.verdict));
                f.measured_mm = fit.clearance_mm;
            }
        }
        _ => {
            if fit.verdict == "interfering" {
                f.measured_mm3 = Some(fit.interference_mm3);
                f.measured = Some(serde_json::json!(fit.verdict));
            } else if kind == CheckKind::Touching && fit.verdict == "touching" && wide_enough(fit) {
                // The contact held, so the gap beside it is what failed.
                f.measured_mm = fit.gap_mm;
                f.measured = Some(serde_json::json!(match fit.gap_mm {
                    Some(gap) => format!("touching, {gap} mm apart beside the contact"),
                    None => "touching, and no gap was found beside the contact: no faces of the two look at each other within 5 mm".to_owned(),
                }));
                f.at = fit.gap_at_mm;
                return Some(f);
            } else if kind == CheckKind::Touching && fit.verdict == "touching" {
                f.measured_mm2 = fit.contact_mm2;
                f.measured = Some(serde_json::json!(format!(
                    "touching over {} mm² in {} patch(es)",
                    fit.contact_mm2.unwrap_or(0.0),
                    fit.contact_patches.unwrap_or(0)
                )));
            } else {
                f.measured_mm = Some(fit.clearance_mm.unwrap_or(0.0));
                if kind == CheckKind::Touching {
                    f.measured = Some(serde_json::json!(fit.verdict));
                }
            }
        }
    }
    f.at = fit.closest_mm;
    Some(f)
}

#[cfg(test)]
#[path = "checks_tests.rs"]
pub(crate) mod tests;
