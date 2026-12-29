//! What stands between a built part and a file. Every verdict a build carries
//! is judged on the way to `export_part`, `save_project` and a writing
//! `edit_part`, and a failing one refuses the write unless the caller gives a
//! reason. One door, with a slot per verdict: today the author's `checks`;
//! `print_check` (docs/PERCEPTION.md, "The print-check round") slots in beside it without a second
//! argument or a second refusal. evaluate_part never refuses over any of
//! them: a model exploring a change needs the picture of the part that failed.

use super::*;

/// Every verdict a build carries, read off its snapshot: the author's
/// `checks` and the `print_check`, in the one slot each, and what the build
/// has not measured yet that one of them reads.
#[derive(Debug, Clone, Default)]
pub struct Door {
    pub verdicts: parcad_evaluation::Verdicts,
    pub measuring: Vec<parcad_evaluation::Pending>,
}

impl Door {
    pub fn of(evaluated: &Evaluated) -> Self {
        Self { verdicts: evaluated.snapshot.verdicts.clone().unlit(), measuring: evaluated.measuring.clone() }
    }

    /// Which verdict of the part is not judged yet and how far it is, waiting
    /// for pairs this build has not measured, then the kernel seconds its next
    /// one takes more than, where another call needs a larger timeout_s.
    pub(crate) fn waiting(&self) -> Option<(String, Option<u64>)> {
        let waits = |field: &str| self.measuring.iter().any(|pending| pending.field == field);
        if self.not_measured().is_some() || (!waits("checks") && !waits("print_check")) {
            return None;
        }
        let motions = self.measuring.iter().find(|pending| pending.field == "checks" && pending.done.is_some());
        if let Some(motions) = motions {
            let (done, of) = (motions.done.unwrap_or(0), motions.of.unwrap_or(0));
            let so_far = format!("the part's own checks are not judged yet: {done} of the {of} motion pairs they sweep");
            return Some(match motions.needs_more_than_s {
                Some(seconds) => (format!("{so_far} are in, and the next needs a timeout_s above this call's {seconds} s"), Some(seconds)),
                None => (format!("{so_far} were in within this call's time"), None),
            });
        }
        let pairs = self.measuring.iter().find(|pending| pending.field == "between_bodies");
        let so_far = match pairs.and_then(|p| p.done.zip(p.of)) {
            Some((done, of)) => format!(", and {done} of its {of} body pairs were measured in this call's time"),
            None => String::new(),
        };
        Some((format!("the part's own checks are not judged yet: they read the body pairs{so_far}"), None))
    }

    /// Why `action` cannot judge the part yet, and the call that gets further.
    fn unjudged(&self, action: &str) -> Option<String> {
        let (so_far, needs_more_than_s) = self.waiting()?;
        Some(match needs_more_than_s {
            Some(_) => format!("{action} refused: {so_far}. Build the part with evaluate_part and a larger timeout_s, then call {action} again."),
            None => format!(
                "{action} refused: {so_far}. Call {action} again with the same arguments: each call measures more pairs \
                 and keeps them, and the checks are judged once every pair is in."
            ),
        })
    }

    /// What no call of this host's can judge, where the part is that: one
    /// motion pair needs more time than it gives any, and is swept from its
    /// start each time. Not a failure and never a pass, so it is said and not counted.
    pub fn not_measured(&self) -> Option<String> {
        let motions = self.measuring.iter().find(|pending| pending.field == "checks")?;
        let seconds = motions.needs_more_than_s.filter(|&seconds| all_a_call_has(Duration::from_secs(seconds)))?;
        Some(format!(
            "the part's own checks: {} of the {} motion pairs they sweep are in, and the next takes more than {seconds} s, all this host gives a call",
            motions.done.unwrap_or(0),
            motions.of.unwrap_or(0)
        ))
    }

    /// What has no verdict yet, or can have none on this host.
    pub fn unjudged_so_far(&self) -> Vec<String> {
        self.waiting().map(|(so_far, _)| so_far).into_iter().chain(self.not_measured().map(|what| format!("not measured: {what}"))).collect()
    }

    /// Each verdict that fails, as one sentence naming the check and what
    /// was measured, or the print finding and where.
    pub fn failing(&self) -> Vec<String> {
        self.verdicts.failing()
    }

    /// Whether `action` may write: nothing fails, or `allow_failing` gives a
    /// reason, which is returned to be echoed in the reply. A refusal names
    /// every failing verdict with its measurement and the one argument that
    /// opens the door for both. The same argument opens it over what this host
    /// cannot measure, which would otherwise shut it for good, and never over
    /// what another call would measure: nobody has a reason for that yet.
    pub fn pass(&self, allow_failing: Option<&str>, action: &str) -> Result<Passed, String> {
        // The brief is a verdict but never a door: a part over its envelope still saves.
        let passed = pass_or_refuse(self.named_failures(), self.not_measured().into_iter().collect(), allow_failing, action)?;
        self.unjudged(action).map_or(Ok(passed), Err)
    }

    /// Whether `action` may keep the part's text, which prints nothing: only
    /// what is judged and fails refuses, and what waits for more calls is
    /// returned to be said. [`Door::pass`] holds export_part until it is judged.
    pub fn keep(&self, allow_failing: Option<&str>, action: &str) -> Result<Passed, String> {
        let passed = pass_or_refuse(self.named_failures(), Vec::new(), allow_failing, action)?;
        Ok(Passed { not_measured: self.not_measured().into_iter().collect(), waiting: self.waiting().map(|(so_far, _)| so_far).into_iter().collect(), ..passed })
    }

    /// Each verdict that shuts the door, named with what was measured.
    pub fn named_failures(&self) -> Vec<String> {
        let mut named = Vec::new();
        if let Some(checks) = self.verdicts.checks.as_ref().filter(|c| c.failing()) {
            let count = checks.failed.len();
            let fail = if count == 1 { "check fails" } else { "checks fail" };
            let sentences: Vec<String> = checks.failed.iter().map(|f| f.sentence()).collect();
            let so_far = checks.so_far.as_ref().map(|so_far| format!(" ({so_far})")).unwrap_or_default();
            named.push(format!("{count} of the part's own {fail} — {}{so_far}", sentences.join("; ")));
        }
        if let Some(print) = self.verdicts.print_check.as_ref().filter(|p| !p.failed.is_empty()) {
            let sentences: Vec<String> = print.failed.iter().map(|f| f.what.clone()).collect();
            // The floor is the rule behind a thin finding; a part in pieces has none.
            let floor = if print.failed[0].kind == "thin" { format!(", nothing prints under {} mm", print.floor_mm) } else { String::new() };
            named.push(format!("print_check fails{floor} — {}", sentences.join("; ")));
        }
        named
    }
}

/// What a write went through the door with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Passed {
    /// The user's reason, where something had to be accepted.
    pub allow_failing: Option<String>,
    /// What was written unmeasured, which the reply says in those words.
    pub not_measured: Vec<String>,
    /// What another call would judge: only [`Door::keep`] lets it by.
    pub waiting: Vec<String>,
}

/// Whether `budget` is about all the kernel time this host gives any call, so
/// what did not finish in it will not finish here.
pub fn all_a_call_has(budget: Duration) -> bool {
    budget >= tenant::current().limits.kernel_timeout_max.mul_f64(0.9)
}

/// Whether `action` may write over `failures` and what is `not_measured`:
/// there is neither, or `allow_failing` gives the user's reason, which is
/// returned to be kept.
pub(crate) fn pass_or_refuse(failures: Vec<String>, not_measured: Vec<String>, allow_failing: Option<&str>, action: &str) -> Result<Passed, String> {
    if failures.is_empty() && not_measured.is_empty() {
        return Ok(Passed::default());
    }
    if let Some(reason) = allow_failing.map(str::trim).filter(|r| !r.is_empty()) {
        return Ok(Passed { allow_failing: Some(reason.to_string()), not_measured, waiting: Vec::new() });
    }
    let unmeasured = format!("not measured, so neither passed nor failed: {}", not_measured.join("; "));
    if failures.is_empty() {
        return Err(format!(
            "{action} refused: {unmeasured}. Calling again gets no further: narrow the range of the motion it stops at, \
             or turn or slide a simpler body for the check. Writing it unmeasured is the user's decision, not yours: \
             tell them what was not measured, and pass allow_failing only with the reason they give you."
        ));
    }
    // Phrased so a model reads it as a question for the user: told only how to
    // open the door, three models on the competitor bench wrote their own reason.
    let mut named = failures;
    if !not_measured.is_empty() {
        named.push(unmeasured);
    }
    Err(format!(
        "{action} refused: {}. Fix the part and call again. Writing it anyway is the user's \
         decision, not yours: tell them what fails, and pass allow_failing only with the reason \
         they give you.",
        named.join("; and ")
    ))
}
