//! The second task: what a part with no finished edge is told once nothing
//! fails. docs/PERCEPTION.md §35.

use parcad_occt::protocol::EdgeFinish;
use serde::Serialize;

/// One sentence, in the place a reader meets first, never a door: the
/// measured fact, the task, and the way out that leaves the choice with the
/// user.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct FormReport {
    /// `plain`, then how many outside edges are sharp and what is asked.
    pub verdict: String,
}

impl FormReport {
    /// The line for a part whose outside edges are all sharp; none for a
    /// part with any finished corner, or with no outside edge to finish.
    pub fn of(finish: EdgeFinish) -> Option<Self> {
        if finish.finished > 0 || finish.sharp_outside == 0 {
            return None;
        }
        let edges = match finish.sharp_outside {
            1 => "its 1 outside edge is sharp".to_string(),
            n => format!("all {n} of its outside edges are sharp"),
        };
        Some(Self {
            verdict: format!(
                "plain: no edge of this part is rounded or chamfered; {edges}. Before saying it is done, make its \
                 exterior form more finished and considered, the way a careful designer would before sign-off, \
                 without changing what it does and without failing or loosening a check; or tell the user it is \
                 left plain."
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_part_with_sharp_outside_edges_and_no_finish_is_plain() {
        let plain = FormReport::of(EdgeFinish { sharp_outside: 12, finished: 0 }).unwrap();
        assert!(plain.verdict.starts_with("plain: no edge of this part is rounded or chamfered; all 12 of its outside edges are sharp."));
        assert!(plain.verdict.ends_with("or tell the user it is left plain."));
        assert!(FormReport::of(EdgeFinish { sharp_outside: 12, finished: 1 }).is_none(), "one round is a finish begun");
        assert!(FormReport::of(EdgeFinish::default()).is_none(), "a sphere, or a part not measured yet");
    }
}
