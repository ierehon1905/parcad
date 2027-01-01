//! What a reply says of what is not measured yet, and the call that measures it.

use super::*;

/// What the reply of a part whose text was kept opens with while a verdict waits
/// for more calls: the call that brings it. It takes no edits: they are in the text now.
pub(super) fn not_judged_yet(passed: &service::Passed, project: &str, in_variants: bool) -> Option<String> {
    if passed.waiting.is_empty() {
        return None;
    }
    let every = if in_variants { ", variant: \"all\"" } else { "" };
    let until_then = if passed.allow_failing.is_some() { "" } else { "it has neither passed nor failed, and " };
    Some(format!(
        "Saved, but {}. Call evaluate_part with {{ project: {project:?}{every} }} until the reply has the \
         verdict: each call keeps what it measured and measures more, a larger timeout_s more at a time. Until then \
         {until_then}export_part refuses.",
        passed.waiting.join("; ")
    ))
}

/// Open an edit's reply with `not_judged_yet`, in place of evaluate_part's own
/// words for it, which say to send the edits again.
pub(super) fn open_with_what_waits(measured: &mut serde_json::Value, not_judged_yet: String) {
    if let Some(reply) = measured.as_object_mut() {
        reply.shift_remove("still_to_measure");
    }
    if let Some(variants) = measured.get_mut("variants").and_then(serde_json::Value::as_object_mut) {
        variants.shift_remove("next");
    }
    put_first(measured, "not_judged_yet", serde_json::json!(not_judged_yet));
}

/// What a reply whose kernel time ran out before its body pairs or its
/// motion pairs did leaves out, put first, so a model reads that the reply is
/// unfinished before it reads a part with no `between_bodies` and no `checks`.
pub(super) fn still_to_measure(measured: &mut serde_json::Value, measuring: &[parcad_evaluation::Pending]) {
    let left_out: Vec<&str> = measuring.iter().map(|pending| pending.field).collect();
    let again = "call evaluate_part again on the same part (the same script, or project and edits)";
    let record = if let Some(pairs) = measuring.iter().find(|pending| pending.field == "between_bodies") {
        let (done, of) = (pairs.done.unwrap_or(0), pairs.of.unwrap_or(0));
        let then = if left_out.contains(&"checks") { ", then judges the checks" } else { "" };
        serde_json::json!({
            "pairs_left": of - done,
            "pairs_measured": done,
            "left_out": left_out,
            "next": format!("{again}: it measures the pairs left, keeping these{then}"),
        })
    } else if let Some(motions) = measuring.iter().find(|pending| pending.field == "checks" && pending.done.is_some()) {
        let (done, of) = (motions.done.unwrap_or(0), motions.of.unwrap_or(0));
        let next = match motions.needs_more_than_s {
            _ if measured["checks"]["verdict"] == "failed" => format!(
                "a check fails whatever these measure: change the part. To know how near the others come first, {again}: it keeps these"
            ),
            Some(seconds) if service::all_a_call_has(Duration::from_secs(seconds)) => format!(
                "the checks are not judged, and another call gets no further: the next motion pair takes longer than \
                 {seconds} s, all this host gives a call. Narrow that motion's range, or turn or slide a simpler body for the check"
            ),
            Some(seconds) => format!(
                "{again} with timeout_s above {seconds}: the next motion pair takes longer than that, and is swept \
                 from its start each call"
            ),
            None => format!("{again}: it sweeps the motion pairs left, keeping these, then judges the checks"),
        };
        serde_json::json!({ "motion_pairs_left": of - done, "motion_pairs_swept": done, "left_out": left_out, "next": next })
    } else {
        return;
    };
    let Some(fields) = measured.as_object_mut() else { return };
    let rest = std::mem::take(fields);
    fields.insert("still_to_measure".into(), record);
    fields.extend(rest);
}
