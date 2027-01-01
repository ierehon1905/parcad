//! Which mistake a failed call was, for a hosted server's daily totals
//! (`stats.rs`): a name from a closed list, read from the refusal this host
//! wrote. The causes in `mcp::cause_of` call everything a script threw
//! `script`; this says which of its lines the author had wrong.
//!
//! A mistake common enough to have a name is in [`NAMED`]. Any other is named
//! by the DSL's own call the refusal is about, `rotate` or `cylinder`, so a
//! new operation is counted without a line here. What a script says itself is
//! read to choose between those names and is never one of them.

use crate::stats::Outcome;
use rmcp::model::CallToolResponse;
use rmcp::ErrorData;
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// A mistake by its name, and what a refusal of it says. The first that fits is counted.
const NAMED: [(&str, &str); 21] = [
    ("ran_too_long", "and was stopped"),
    ("name_hides_a_call", "which hides parcad's"),
    ("checks_called", "checks is not defined"),
    ("name_not_defined", " is not defined"),
    ("name_not_defined", " is not initialized"),
    ("no_such_method", "not a function"),
    ("size_not_listed", "no fastener data for "),
    ("size_not_listed", "no thread data for "),
    ("value_undefined", "of undefined"),
    ("value_undefined", "invalid property access"),
    ("query_form", "edge query"),
    ("query_form", "face query"),
    ("no_selector", " needs a selector; leaving it out"),
    ("not_a_shape", " is not a shape (it is "),
    ("nothing_returned", "the script must return a shape"),
    ("key_as_label", " is a JavaScript label"),
    ("names_no_body", " names a body "),
    ("names_no_tag", " names a tag "),
    ("names_no_tag", "has no tag named "),
    ("nothing_to_probe", "nothing to probe"),
    ("no_session", "no project is open in the session"),
];

/// The keys of an edge or face query, whose refusals open with the key: `role must be "hole" or …`.
const QUERY_KEYS: [&str; 13] = [
    "role",
    "curve",
    "surface",
    "facing",
    "dihedral",
    "parallel",
    "longerThan",
    "adjacentTo",
    "at",
    "band",
    "nearest",
    "on",
    "between",
];

/// Causes that say what the caller wrote, each a name of its own already.
const CAUSES: [&str; 15] = [
    "arguments",
    "argument_missing",
    "edit_not_found",
    "edit_not_unique",
    "edit_empty",
    "no_edits",
    "check_syntax",
    "selector",
    "variant_unknown",
    "bad_path",
    "script_and_project",
    "no_script",
    "no_session",
    "look",
    "docs_not_found",
];

/// Count the mistake behind `replied`, if it is one, when `tenant`'s server keeps totals.
pub(crate) fn count(tenant: &crate::tenant::Tenant, outcome: Outcome, replied: &Result<CallToolResponse, ErrorData>) {
    if let Some(mistake) = of(outcome, said_by(replied)) {
        crate::stats::mistaken(tenant, mistake);
    }
}

/// What a reply says first, which for a refusal is the refusal.
pub(crate) fn said_by(replied: &Result<CallToolResponse, ErrorData>) -> &str {
    let Ok(CallToolResponse::Complete(result)) = replied else { return "" };
    result.content.first().and_then(|block| block.as_text()).map_or("", |text| text.text.as_str())
}

/// The mistake behind a call that ended as `outcome` with `message`, or
/// `None` where nobody miswrote anything: an answer, a limit, a verdict on the
/// part, the kernel refusing a shape it was rightly asked for.
fn of(outcome: Outcome, message: &str) -> Option<&'static str> {
    let Outcome::Failed { cause, .. } = outcome else { return None };
    if let Some(cause) = CAUSES.iter().find(|own| **own == cause) {
        return Some(cause);
    }
    let said = in_our_words(message);
    if said.starts_with("check ") && !matches!(cause, "timeout" | "kernel_crashed" | "out_of_memory") {
        return Some(named(said).unwrap_or("check_syntax"));
    }
    match cause {
        "script" => Some(of_a_script(message, said)),
        "unclassified" => named(said),
        _ => None,
    }
}

fn of_a_script(message: &str, said: &str) -> &'static str {
    if message.starts_with("the script did not parse") {
        return "did_not_parse";
    }
    if let Some(term) = said.strip_prefix("invalid edge-selector term ") {
        return selector_term(term);
    }
    if let Some(name) = named(said) {
        return name;
    }
    let of_a_query = said.contains(" must ") || said.contains(" is an object, ") || said.starts_with("between takes ");
    if of_a_query && QUERY_KEYS.contains(&name_at(said)) {
        return "query_form";
    }
    call_named_in(said).unwrap_or("other")
}

fn named(said: &str) -> Option<&'static str> {
    NAMED.iter().find(|(_, says)| said.contains(says)).map(|(name, _)| *name)
}

/// A selector string asking for either or for all but, which only a query
/// says, against one with a term spelled wrong.
fn selector_term(quoted: &str) -> &'static str {
    let term = quoted.split("; expected ").next().unwrap_or_default().to_ascii_lowercase();
    let in_words = term.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| matches!(word, "or" | "not"));
    if in_words || ["||", "!", ",", "("].iter().any(|sign| term.contains(sign)) {
        "selector_or_not"
    } else {
        "selector_term"
    }
}

/// `message` without its first line's "the script threw at line 3:" and
/// without the line of the script quoted under it.
fn in_our_words(message: &str) -> &str {
    let said = ["the script threw", "the script did not parse", "building the intent graph failed"]
        .iter()
        .find_map(|opening| message.strip_prefix(opening))
        .and_then(|rest| rest.split_once(":\n").or_else(|| rest.split_once(": ")))
        .map_or(message, |(_, said)| said);
    said.split("\n  ").next().unwrap_or(said).trim_start()
}

/// The letters and digits `word` opens with.
fn name_at(word: &str) -> &str {
    let end = word.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(word.len());
    &word[..end]
}

/// The DSL's own call `said` is about: the word it opens with, after an
/// article too, else the first one written as a call.
fn call_named_in(said: &str) -> Option<&'static str> {
    let mut words = said.split_whitespace().take(30).map(|word| (name_at(word.trim_start_matches(['.', '`'])), word.contains('(')));
    let (first, called) = words.next()?;
    let opening = if matches!(first, "a" | "an" | "the") { words.next()? } else { (first, called) };
    std::iter::once((opening.0, true)).chain(words).filter(|(_, called)| *called).find_map(|(name, _)| calls().get(name).copied())
}

/// Every function and method a script can call, by the DSL's own names.
fn calls() -> &'static BTreeSet<&'static str> {
    static CALLS: OnceLock<BTreeSet<&'static str>> = OnceLock::new();
    CALLS.get_or_init(|| {
        let Ok(surface) = crate::script::surface() else { return BTreeSet::new() };
        let names = surface.exports.into_iter().chain(surface.methods.into_values().flatten());
        names.filter(|name| !name.starts_with("__") && name != "constructor").map(|name| &*name.leak()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{invalid, outcome_of, refused_in_the_result};

    /// What `refusal` is counted as.
    fn counted(refusal: &str) -> Option<&'static str> {
        of(outcome_of(&refused_in_the_result(invalid(refusal))), refusal)
    }

    /// Each name is held to a script that makes the mistake, so a refusal
    /// reworded in the DSL turns this red instead of counting as `other`.
    #[test]
    fn a_script_is_counted_under_the_mistake_it_makes() {
        for (script, mistake) in [
            ("return box(1, 2;", "did_not_parse"),
            ("while (true) {}", "ran_too_long"),
            ("const a = clearance('M3');\nconst clearance = 1;\nreturn box(a, 1, 1);", "name_hides_a_call"),
            ("checks([{ size: { is: [1, 1, 1] } }]);\nreturn box(1, 1, 1);", "checks_called"),
            ("return bracket(1);", "name_not_defined"),
            ("return box(a, 1, 1);\nconst a = 1;", "name_not_defined"),
            ("return box(1, 1, 1).hollow(1);", "no_such_method"),
            ("return box(9, 9, 9).cut(holeFor('M7', 3));", "size_not_listed"),
            ("return box(tapDrill('1/4-24'), 1, 1);", "size_not_listed"),
            ("const size = {};\nreturn box(size.base.x, 1, 1);", "value_undefined"),
            ("return box(9, 9, 9).fillet(1, '>Z or <Z');", "selector_or_not"),
            ("return box(9, 9, 9).edges('not |Z').fillet(1);", "selector_or_not"),
            ("return box(9, 9, 9).edges('top').fillet(1);", "selector_term"),
            ("return box(9, 9, 9).edges({ direction: 'z' }).fillet(1);", "query_form"),
            ("return box(9, 9, 9).edges({ role: 'outer' }).fillet(1);", "query_form"),
            ("return box(9, 9, 9).edges({ at: { z: 'top' } }).fillet(1);", "query_form"),
            ("return box(9, 9, 9).edges({ adjacentTo: '+z' }).fillet(1);", "query_form"),
            ("return box(9, 9, 9).faces({ normal: '+z' }).edges().fillet(1);", "query_form"),
            ("return box(9, 9, 9).fillet(1);", "no_selector"),
            ("return { base: box(1, 1, 1), lid: undefined };", "not_a_shape"),
            ("box(1, 1, 1);", "nothing_returned"),
            ("checks: [{ size: { is: [1, 1, 1] } }];\nreturn box(1, 1, 1);", "key_as_label"),
            ("return { base: box(1, 1, 1), checks: [{ clear: ['base', 'lid'], atLeast: 1 }] };", "names_no_body"),
            ("return { base: box(1, 1, 1), checks: [{ sizes: [1, 1, 1] }] };", "check_syntax"),
            ("return cylinder(1, 9).rotate([90, 0, 0]);", "rotate"),
            ("return cylinder(1, 9).rotate(0, 0, 90);", "rotate"),
            ("return cylinder({ r: 1, h: 9 });", "cylinder"),
            ("return box(1, 1, 1).at([1, 2, 3]);", "translate"),
            ("return box(9, 9, 9).faces('>Z').edges().fillet(1);", "faces"),
            ("return extrude([[0, 0], [9, 0], { at: [9, 9], round: -1 }], 3);", "extrude"),
            ("return box(1, 1, 1).expect({ count: 4 });", "expect"),
            ("brief('a shelf');\nreturn box(1, 1, 1);", "brief"),
            ("throw new Error('gizmo');", "other"),
        ] {
            let refusal = crate::script::build(script).err().unwrap_or_else(|| panic!("this builds: {script}"));
            assert_eq!(counted(&refusal), Some(mistake), "{script}\n{refusal}");
        }
    }

    /// Whatever a script says, the totals get a name from the list.
    #[test]
    fn nothing_a_script_says_becomes_a_name() {
        for script in [
            "throw new Error('leon-secret takes one axis');",
            "const rotate_leon = () => { throw new Error('rotate_leon(1) is wrong'); };\nrotate_leon();",
            "return { leon: 1 };",
            "return box(1, 1, 1).edges('leon').fillet(1);",
        ] {
            let refusal = crate::script::build(script).err().unwrap_or_else(|| panic!("this builds: {script}"));
            let name = counted(&refusal).expect("a mistake");
            assert!(["other", "selector_term"].contains(&name) || calls().contains(name) || NAMED.iter().any(|(named, _)| *named == name), "{name}");
            assert!(!name.contains("leon"), "{name}");
        }
    }

    #[test]
    fn a_part_the_kernel_or_a_verdict_refused_is_no_mistake() {
        for refusal in [
            "node 3 (line 5, untagged) chamfers 20 edge(s) by 1.5 mm, and OpenCASCADE could not build it (while lowering the graph)",
            "the geometry kernel was still filleting after 20s and was stopped. Pass timeout_s",
            "save_project refused: print_check fails, nothing prints under 0.3 mm — pass allow_failing only with the reason they give",
        ] {
            assert_eq!(counted(refusal), None, "{refusal}");
        }
        assert_eq!(of(Outcome::Answered, "rotate takes one axis"), None);
        assert_eq!(counted("`old` appears nowhere in the script"), Some("edit_not_found"));
        assert_eq!(counted("this part has no tag named `vent`; its tags are `rim`"), Some("names_no_tag"));
        assert_eq!(counted("nothing to probe; pass points to test for material, or rays to measure along"), Some("nothing_to_probe"));
        assert_eq!(counted("no project is open in the session yet. Call open_project first."), Some("no_session"));
        assert_eq!(counted("check 2 (feature post) says nothing about the feature; give its size (while lowering the graph)"), Some("check_syntax"));
    }
}
