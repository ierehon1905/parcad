//! What a sweep of the variants says at the door before a file and before a text.

use super::*;

/// How many things a refusal over several variants says before it counts the rest.
const NAMED_AT_THE_DOOR: usize = 8;
/// How much of a waiting variant's name and progress a kept text's reply opens with; a kernel's whole message is in its row.
const WAITING_CHARS: usize = 100;

impl Sweep {
    /// The variants another call would judge, or judge the rest of, each with how far it is.
    pub(super) fn waiting(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter_map(|row| match &row.standing {
                Standing::Pending(how_far) => Some(format!("{:?} ({how_far})", row.name)),
                Standing::Judged(judged) => judged.door.waiting().map(|_| format!("{:?} (fails, with {})", row.name, how_far(&judged.door.measuring, false))),
                _ => None,
            })
            .collect()
    }

    /// [`Self::waiting`] in one sentence of bounded length: the rows beside it have the rest.
    fn waiting_in_short(&self) -> Option<String> {
        let waiting = self.waiting();
        let more = waiting.len().saturating_sub(NAMED_AT_THE_DOOR);
        let mut named: Vec<String> = waiting
            .iter()
            .take(NAMED_AT_THE_DOOR)
            .map(|variant| match variant.char_indices().nth(WAITING_CHARS) {
                Some((end, _)) => format!("{}…)", &variant[..end]),
                None => variant.clone(),
            })
            .collect();
        if more > 0 {
            named.push(format!("and {more} more"));
        }
        let are = if waiting.len() == 1 { "is" } else { "are" };
        (!waiting.is_empty()).then(|| format!("{} of the part's {} variants {are} not judged yet: {}", waiting.len(), self.rows.len(), named.join(", ")))
    }

    /// The variants no call of this host's can judge, and what that leaves uncompared.
    pub(super) fn not_measured(&self) -> Vec<String> {
        let mut not_measured: Vec<String> = self
            .rows
            .iter()
            .filter_map(|row| match &row.standing {
                Standing::Stuck(how_far) => Some(format!("variant {:?}: {how_far}", row.name)),
                Standing::Judged(judged) => judged.door.not_measured().map(|what| format!("variant {:?}: {what}", row.name)),
                _ => None,
            })
            .collect();
        if self.same.waiting > 0 && !not_measured.is_empty() {
            not_measured.push("what sameInEvery states of those".to_string());
        }
        not_measured
    }

    /// Each verdict that fails, with the variants it fails in: one failure in
    /// several of them is one thing to fix, said once.
    pub(super) fn named_failures(&self) -> Vec<String> {
        let mut failures: Vec<(String, Vec<&str>)> = Vec::new();
        for row in &self.rows {
            let said = match &row.standing {
                Standing::Judged(judged) => judged.door.named_failures().join("; and "),
                Standing::Refused(why) => format!("the part does not build — {why}"),
                Standing::Pending(_) | Standing::Stuck(_) => continue,
            };
            match failures.iter_mut().find(|(known, _)| *known == said) {
                _ if said.is_empty() => {}
                Some((_, variants)) => variants.push(&row.name),
                None => failures.push((said, vec![&row.name])),
            }
        }
        let mut named: Vec<String> = failures
            .into_iter()
            .map(|(said, variants)| format!("in variant{} {}, {said}", if variants.len() == 1 { "" } else { "s" }, quoted(&variants)))
            .collect();
        named.extend(self.same.unequal.iter().cloned());
        if named.len() > NAMED_AT_THE_DOOR {
            let left = named.len() - NAMED_AT_THE_DOOR;
            named.truncate(NAMED_AT_THE_DOOR);
            named.push(format!("{left} more, which evaluate_part with variant: \"all\" lists"));
        }
        named
    }

    /// Whether `action` may write a file of the part: every variant it declares
    /// judged and none failing, or `allow_failing` the user's reason, returned to be
    /// kept. A variant another call would judge refuses whatever the reason:
    /// nobody knows yet what it would be a reason for. One that no call of this
    /// host's can judge is the user's to accept, and is returned as not measured.
    pub fn pass(&self, allow_failing: Option<&str>, action: &str) -> Result<Passed, String> {
        let waiting = self.waiting();
        let not_measured = if waiting.is_empty() { self.not_measured() } else { Vec::new() };
        let passed = service::pass_or_refuse(self.named_failures(), not_measured, allow_failing, action)?;
        if !waiting.is_empty() {
            return Err(format!(
                "{action} refused: {} of the part's {} variants {} not judged yet: {}. Call {action} again with the same \
                 arguments: each call judges more of them and keeps what it has; a larger timeout_s judges more at a time.",
                waiting.len(),
                self.rows.len(),
                if waiting.len() == 1 { "is" } else { "are" },
                waiting.join(", ")
            ));
        }
        Ok(passed)
    }

    /// Whether `action` may keep the part's text, as [`service::Door::keep`] says:
    /// a variant that fails refuses, and one not judged yet is returned to be said.
    pub fn keep(&self, allow_failing: Option<&str>, action: &str) -> Result<Passed, String> {
        let passed = service::pass_or_refuse(self.named_failures(), Vec::new(), allow_failing, action)?;
        Ok(Passed { not_measured: self.not_measured(), waiting: self.waiting_in_short().into_iter().collect(), ..passed })
    }
}
