//! evaluate_part's answer about a script that does not build.
//!
//! The tool is asked whether a script builds, so "no, at line 3, and here is
//! the fix" is its answer: `{ built: false, error }`, an ordinary result.
//! `isError` is kept for a call that did not do its job — a bad argument, a
//! limit, a timeout, a kernel that crashed or built a shape it had to throw
//! away — and for every tool that writes, since nothing was written.
//! docs/DEV_GOTCHAS.md, "A script that does not build is an answer", says what
//! each client does with the two.

use crate::stats::Outcome;
use rmcp::model::{CallToolResponse, CallToolResult, ContentBlock};
use rmcp::ErrorData;

/// How `script.rs` opens the refusal of a script the clock stopped.
pub(crate) const RAN_PAST_THE_CLOCK: &str = "the script ran for more than";

/// `replied`, as an answer where `tool` was asked to judge a script and the
/// script is what the refusal is about. `outcome` is how the totals counted
/// the call, which this does not change.
pub(crate) fn answered(
    tool: &str,
    outcome: Outcome,
    replied: Result<CallToolResponse, ErrorData>,
) -> Result<CallToolResponse, ErrorData> {
    if tool != "evaluate_part" || !blames_the_script(outcome) {
        return replied;
    }
    let Ok(CallToolResponse::Complete(refused)) = replied else {
        return replied;
    };
    let error = refused.content.first().and_then(|block| block.as_text()).map(|text| text.text.clone()).unwrap_or_default();
    if thrown_away_by_the_mesher(&refused) || stopped_by_the_clock(&error) {
        return Ok(refused.into());
    }
    let answer = serde_json::json!({ "built": false, "error": error });
    let mut result = CallToolResult::success(vec![ContentBlock::text(answer.to_string())]);
    result.structured_content = Some(answer);
    result.meta = refused.meta;
    Ok(result.into())
}

/// Open a refused build's reply with a line for the user, in a block of its
/// own. The structured answer goes: Claude Code shows a model that alone when
/// there is one, and the text holds the same (docs/DEV_GOTCHAS.md).
pub(crate) fn open_with(result: &mut CallToolResult, line: String) {
    result.structured_content = None;
    result.content.insert(0, ContentBlock::text(line));
}

/// Whether the refusal is the script's: it threw, the kernel refused an
/// operation in it, or a selector or a check in it could not be read.
fn blames_the_script(outcome: Outcome) -> bool {
    let Outcome::Failed { cause, .. } = outcome else { return false };
    matches!(cause, "script" | "refused" | "selector" | "check_syntax" | "argument_missing")
}

/// Whether the script ran out of seconds, which judges nothing of it: a busy
/// machine or a larger `timeout_s` ends otherwise. A spent work budget is
/// counted, so it ends the same way every time and is the script's.
fn stopped_by_the_clock(error: &str) -> bool {
    error.starts_with(RAN_PAST_THE_CLOCK)
}

/// Whether the kernel built a solid and then refused its own work: every
/// refusal at the meshing stage is the mesher failing or one of `parcad_occt::backstop`.
fn thrown_away_by_the_mesher(refused: &CallToolResult) -> bool {
    let stage = refused
        .meta
        .as_ref()
        .and_then(|meta| meta.0.get("parcad/refusal"))
        .and_then(|refusal| refusal.get("stage"))
        .and_then(|stage| stage.as_str());
    stage.and_then(crate::stopped::phase_of) == Some("meshing")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{invalid, outcome_of, refused_in_the_result, stuck};

    /// The reply `tool` gives to `refusal`, and how the totals count it.
    fn told(tool: &str, refusal: &str) -> (CallToolResult, Outcome) {
        let replied = refused_in_the_result(invalid(refusal));
        let outcome = outcome_of(&replied);
        let Ok(CallToolResponse::Complete(result)) = answered(tool, outcome, replied) else { panic!("a result") };
        (result, outcome)
    }

    #[test]
    fn a_script_that_does_not_build_is_an_answer_and_still_counted() {
        for refusal in [
            "the script threw at line 3:\nnope is not defined\n  3 | nope();",
            "node 2 (line 5, untagged) subtracts node 1, which removes nothing (while lowering the graph)",
            "node 2 (line 5, untagged) selector \">Z\" matched 4 edge(s), expected 1 (while lowering the graph)",
        ] {
            let (result, outcome) = told("evaluate_part", refusal);
            assert_ne!(result.is_error, Some(true), "{refusal}");
            let answer = result.structured_content.expect("the answer");
            assert_eq!(answer, serde_json::json!({ "built": false, "error": refusal }));
            assert_eq!(result.content[0].as_text().unwrap().text, answer.to_string(), "a client that shows only the text shows the same");
            assert!(result.meta.expect("what a program reads").0.contains_key("parcad/refusal"), "{refusal}");
            assert!(matches!(outcome, Outcome::Failed { .. }), "{refusal}");
        }
    }

    /// The kernel's own sentences, each naming the operation it blames as the worker sends them.
    #[test]
    fn every_backstop_behind_meshing_stays_an_error() {
        use parcad_occt::backstop::{self, Backstop};
        let refusals = [
            backstop::open("", 4, 96),
            backstop::broken("", "face 18: BRepCheck_UnorientableShape", 42),
            backstop::touching("", &[[[10.0, 0.0, -15.0], [10.0, 0.0, 15.0]]]),
            backstop::cracked("", 20.0, 25.0),
            backstop::inside_out("", 1, 1, -1000.0, false),
            backstop::faces_missing("", 6, 5),
            backstop::volume_off("", 4188.8, 727.7, 25.1, 0.01),
        ];
        assert_eq!(refusals.len(), Backstop::ALL.len());
        for refusal in refusals {
            let refusal = format!("{} (while tessellating)", backstop::made_at(&refusal, 3, "bore"));
            assert_eq!(told("evaluate_part", &refusal).0.is_error, Some(true), "{refusal}");
        }
    }

    #[test]
    fn a_call_that_did_not_do_its_job_stays_an_error() {
        for refusal in [
            "no project at bracket; list_projects names the ones there are",
            "`old` appears nowhere in the script",
            "failed to deserialize parameters: unknown field `scrpt`",
            "the kernel ran past 20 s and was stopped (while measuring overhang)",
            &format!("{} 30 s by the clock, inside its work budget, and was stopped", RAN_PAST_THE_CLOCK),
            "the geometry kernel crashed (while fillet node 3)",
            "the kernel built a shape whose surface does not close: node 2 (while tessellating)",
        ] {
            assert_eq!(told("evaluate_part", refusal).0.is_error, Some(true), "{refusal}");
        }
    }

    #[test]
    fn a_tool_that_wrote_nothing_says_so_as_an_error() {
        for tool in ["edit_part", "save_project", "export_part"] {
            let (result, _) = told(tool, "the script threw at line 3:\nnope is not defined\n  3 | nope();");
            assert_eq!(result.is_error, Some(true), "{tool}");
        }
    }

    /// Claude Code shows a model an ordinary result's structured content and
    /// none of its text, so the offer goes without one.
    #[test]
    fn a_line_for_the_user_opens_the_answer_where_every_client_shows_it() {
        let account = crate::limits::Account::new(&crate::limits::Limits::hosted());
        let refused = || {
            let (result, outcome) = told("evaluate_part", "node 2 (line 5, untagged) subtracts node 1 (while lowering the graph)");
            let Ok(CallToolResponse::Complete(result)) = stuck(&account, "evaluate_part", outcome, true, Ok(result.into()), || {}) else {
                panic!("a result")
            };
            result
        };
        assert!(refused().structured_content.is_some() && refused().structured_content.is_some(), "two refusals offer nothing");
        let third = refused();
        let texts: Vec<&str> = third.content.iter().filter_map(|block| block.as_text()).map(|text| text.text.as_str()).collect();
        assert!(third.structured_content.is_none() && third.is_error != Some(true), "{third:?}");
        assert!(texts[0].contains("send_feedback") && texts[1].starts_with("{\"built\":false"), "{texts:?}");
    }
}
