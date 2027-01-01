//! What a build is told of itself, in the order a reader should meet it.

use super::PrintCheck;
use crate::ChecksReport;
use serde::ser::{SerializeMap, Serializer};
use serde::Serialize;

/// The two verdicts a build carries, in the order a reader should meet
/// them: the author's `checks` first, and `print_check` first only when it
/// alone fails — the failing verdict is the first thing in the reply, and
/// when both fail both are named at the top.
#[derive(Debug, Clone, Default, schemars::JsonSchema)]
pub struct Verdicts {
    /// The part's own checks, judged on this build; absent when the script
    /// carries none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<ChecksReport>,
    /// What the part is for, judged on this build — or, with no `brief` in
    /// the script, the one line saying its size is measured against nothing.
    /// Absent only for a surface, which has neither size nor volume to judge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<crate::BriefReport>,
    /// Whether the part prints; absent for a surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_check: Option<PrintCheck>,
    /// The second task, for a part none of whose edges is finished. Written
    /// only when no verdict above fails: a part that does not yet do its job
    /// is not asked how it looks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<crate::FormReport>,
    /// Whether the halves of a cut along a seam lock. Absent for a part with none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joints: Option<crate::JointsReport>,
    /// The holes and pockets whose size no check reads, measured: what the
    /// verdicts above say nothing about. Absent when every one is read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub openings: Option<crate::OpeningsReport>,
    /// Alike holes that stand unmirrored: flagged until the brief says they
    /// are meant. Absent for a part with none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symmetry: Option<crate::SymmetryReport>,
    /// A pin pressed into a printed bore past what the filament allows.
    /// Written, like `form`, only when no verdict above fails.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub press_fit: Option<crate::PressFitReport>,
}

impl Verdicts {
    /// These for a reader with no part in front of it: each finding without
    /// the faces a window lights.
    pub fn unlit(mut self) -> Self {
        if let Some(print) = &mut self.print_check {
            for finding in print.failed.iter_mut().chain(&mut print.flagged).chain(&mut print.tricks) {
                finding.faces.clear();
            }
        }
        for pair in self.symmetry.iter_mut().flat_map(|symmetry| &mut symmetry.unmirrored) {
            pair.faces.clear();
        }
        self
    }

    /// Every verdict that fails, as one sentence each: the check and its
    /// measurement, or the print finding and where.
    pub fn failing(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .checks
            .iter()
            .flat_map(|report| report.failed.iter().map(|f| f.sentence()))
            .collect();
        out.extend(self.brief.iter().filter(|b| b.failing()).map(|b| b.verdict.clone()));
        out.extend(self.print_check.iter().flat_map(|p| p.failed.iter().map(|f| f.what.clone())));
        out
    }

    pub fn brief_failing(&self) -> bool {
        self.brief.as_ref().is_some_and(crate::BriefReport::failing)
    }

    pub fn checks_failing(&self) -> bool {
        self.checks.as_ref().is_some_and(ChecksReport::failing)
    }

    pub fn print_failing(&self) -> bool {
        self.print_check.as_ref().is_some_and(|p| !p.failed.is_empty())
    }
}

/// A failing verdict is the first thing in the reply, and among those that
/// fail — or those that do not — the order is the one a reader wants: what
/// the author asked of the part, what the part is for, then whether it
/// prints.
impl Serialize for Verdicts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let present: [(&str, bool, bool); 3] = [
            ("checks", self.checks.is_some(), self.checks_failing()),
            ("brief", self.brief.is_some(), self.brief_failing()),
            ("print_check", self.print_check.is_some(), self.print_failing()),
        ];
        let form = self.form.as_ref().filter(|_| self.failing().is_empty());
        let press_fit = self.press_fit.as_ref().filter(|_| self.failing().is_empty());
        let written = present.iter().filter(|(_, here, _)| *here).count()
            + usize::from(self.joints.is_some())
            + usize::from(self.openings.is_some())
            + usize::from(self.symmetry.is_some())
            + usize::from(form.is_some())
            + usize::from(press_fit.is_some());
        let mut map = serializer.serialize_map(Some(written))?;
        for failing in [true, false] {
            for (key, here, fails) in present.iter().filter(|(_, here, fails)| *here && *fails == failing) {
                let _ = (here, fails);
                match *key {
                    "checks" => map.serialize_entry(key, self.checks.as_ref().expect("checks"))?,
                    "brief" => map.serialize_entry(key, self.brief.as_ref().expect("brief"))?,
                    _ => map.serialize_entry(key, self.print_check.as_ref().expect("print_check"))?,
                }
            }
        }
        if let Some(joints) = &self.joints {
            map.serialize_entry("joints", joints)?;
        }
        if let Some(openings) = &self.openings {
            map.serialize_entry("openings", openings)?;
        }
        if let Some(symmetry) = &self.symmetry {
            map.serialize_entry("symmetry", symmetry)?;
        }
        if let Some(form) = form {
            map.serialize_entry("form", form)?;
        }
        if let Some(press_fit) = press_fit {
            map.serialize_entry("press_fit", press_fit)?;
        }
        map.end()
    }
}
