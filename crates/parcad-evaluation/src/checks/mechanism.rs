//! The `moves` and `pushes` checks: what each asks of a part's movements, how
//! what was swept is judged, and the movements as a reply carries them.

use super::*;
use parcad_core::mechanism::{JointKind, Linkage, Mechanism};

fn de_mechanism_kind<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    match String::deserialize(d)?.as_str() {
        "moves" => Ok("moves"),
        "pushes" => Ok("pushes"),
        other => Err(serde::de::Error::custom(format!("unknown mechanism kind {other:?}"))),
    }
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
    /// The named movement this was measured over, the rest of the part as
    /// drawn; absent for a mechanism of one drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movement: Option<String>,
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
    /// What the script calls the movement, when the part names several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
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

impl MechanismPath {
    /// A movement as the script declares it, or nothing where it does not resolve.
    pub fn declared(mechanism: &Mechanism) -> Option<Self> {
        mechanism.resolve().ok().map(|linkage| Self::from(&linkage))
    }
}

impl From<&Linkage> for MechanismPath {
    fn from(linkage: &Linkage) -> Self {
        Self {
            name: linkage.name.clone(),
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

/// What the kernel is asked to sweep for a mechanism check over one
/// movement: the pairs a `moves` check reads once the pushed pairs are out,
/// or the pair `pushes` names, each with its limit. `None` for every other
/// kind of check, and for a movement that moves none of its pairs.
pub(super) fn mechanism_check(check: &Check, linkage: &Linkage, names: &Names, checks: &[Check]) -> Option<MechanismCheck> {
    if check.moves.is_some() {
        let pairs: Vec<[String; 2]> = check.moving_pairs(linkage, names, checks).into_iter().map(|[a, b]| [a.to_owned(), b.to_owned()]).collect();
        return (!pairs.is_empty()).then(|| MechanismCheck::Moves { pairs, at_least_mm: check.at_least.unwrap_or(0.0) });
    }
    let pair = check.pushes.clone().filter(|[a, b]| linkage.moves_relative(a, b))?;
    Some(MechanismCheck::Pushes { pair, within_mm: check.within.unwrap_or(0.0) })
}

/// One check over every movement that moves a pair it reads: a report each,
/// the one failure they come to, and whether every movement was measured.
/// `measured` is what the worker answered, movement by movement, each read in
/// the script's order, with none for one still to sweep.
pub(super) fn judge_movements(
    check: &Check,
    linkages: &[Linkage],
    measured: &mut [std::vec::IntoIter<Option<MechanismMeasure>>],
    names: &Names,
    checks: &[Check],
) -> Result<(Vec<MechanismReport>, Option<FailedCheck>, bool), String> {
    let mut whole = true;
    let mut reports = Vec::new();
    let mut failures = Vec::new();
    for (linkage, measured) in linkages.iter().zip(measured) {
        if mechanism_check(check, linkage, names, checks).is_none() {
            continue;
        }
        let measured = measured
            .next()
            .ok_or_else(|| format!("the kernel answered fewer mechanism checks than were asked; none for {}", check.sentence()))?;
        let Some(measured) = measured else {
            whole = false;
            continue;
        };
        let (report, failure) = judge_mechanism(check, linkage, &measured);
        // A bite outranks any gap, and a deeper or narrower one a lesser.
        let badness = report.deepest_mm.unwrap_or_else(|| -report.least_clearance_mm.unwrap_or(f64::INFINITY));
        failures.extend(failure.map(|failure| (badness, failure)));
        reports.push(report);
    }
    let failure = worst_movement(failures, reports.len());
    Ok((reports, failure, whole))
}

/// The one failure a check over several movements is: the worst, the first
/// written of equals, with the others counted as a check on a group does.
fn worst_movement(failures: Vec<(f64, FailedCheck)>, of: usize) -> Option<FailedCheck> {
    let more = failures.len().saturating_sub(1);
    let (_, mut worst) = failures.into_iter().rev().max_by(|(a, _), (b, _)| a.total_cmp(b))?;
    if more > 0 {
        worst.also_failing = Some(format!("{more} more of the {of} movements"));
    }
    Some(worst)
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
    let of_movement = linkage.name.as_ref().map(|name| format!(" of \"{name}\"")).unwrap_or_default();
    let at = |t: f64| format!("drive {}{of_movement}", round_mm(t));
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
        movement: linkage.name.clone(),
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
