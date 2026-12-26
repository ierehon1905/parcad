//! What a reply over its budget keeps of the lists that say what fails.

use super::tests::{listed, reply};
use super::*;

/// A hundred tags and forty notes decide how far everything is halved; the
/// failing checks and the flags of a line each are then all given back.
#[test]
fn what_a_verdict_rests_on_is_not_cut_for_what_stands_beside_it() {
    let failed = |i: usize| json!({ "check": format!("clear body{i}↔lid atLeast 0.4"), "measured_mm": 0.1, "why": "a lid that binds is forced and cracks" });
    let trick = |i: usize| json!({ "kind": "trick", "what": format!("body `key{i}` carries a print trick: .teardropHoles() made 2 faces"), "fix": "f".repeat(260), "body": format!("key{i}") });
    let flag = |i: usize| json!({ "kind": "pieces", "what": format!("body `body{i}` is 3 separate pieces"), "fix": "a cut ran through it, or two parts share one body", "body": format!("body{i}") });
    let mut whole = reply(60);
    for key in ["mechanism", "movements", "views", "unlocated_tags"] {
        whole.as_object_mut().unwrap().remove(key);
    }
    whole["checks"]["failed"] = (0..5).map(failed).collect();
    whole["print_check"]["failed"] = json!([]);
    whole["print_check"]["flagged"] = (0..6).map(flag).collect();
    whole["print_check"]["tricks"] = (0..9).map(trick).collect();
    whole["notes"] = json!({ "source": "from the script, not measured", "values": (0..40).map(|i| json!({ "label": format!("the height of step {i}, mm"), "value": i })).collect::<Vec<_>>() });
    let mut held = whole.clone();
    hold(&mut held, &Focus::default());
    assert!(chars(&held) <= REPLY_BUDGET_CHARS, "{}", chars(&held));
    assert_eq!((listed(&held["checks"], "failed"), listed(&held["print_check"], "flagged")), (5, 6));
    assert_eq!((held["print_check"]["flagged"][0]["fix"].as_str(), held["print_check"]["flagged"][1]["fix"].as_str()),
               (Some("a cut ran through it, or two parts share one body"), Some(AS_ABOVE)), "a fix is given once");
    let tricks = &held["print_check"];
    assert_eq!(listed(tricks, "tricks") + tricks["tricks_unlisted"]["unlisted"].as_u64().unwrap() as usize, 9);
    assert!(held["notes"]["values_unlisted"]["ask"].as_str().unwrap().contains("read_project"));
}

/// A part in many bodies with six long flags, more than the reply has room
/// for: the first are kept, where all six or none left `flagged` with nothing said.
#[test]
fn flags_too_long_to_fit_together_keep_the_first() {
    let long = |kind: &str| json!({ "kind": kind, "what": "w".repeat(700), "fix": format!("{kind}: {}", "f".repeat(900)) });
    let mut whole = reply(12);
    for key in ["mechanism", "movements", "views", "unlocated_tags"] {
        whole.as_object_mut().unwrap().remove(key);
    }
    whole["checks"] = json!({ "verdict": "passed", "passed": 3, "failed": [] });
    whole["print_check"]["failed"] = json!([]);
    whole["print_check"]["flagged"] = ["on_edge", "pieces", "overhang", "thin", "thin", "overhang"].map(long).into();
    let mut held = whole.clone();
    hold(&mut held, &Focus::default());
    assert!(chars(&held) <= REPLY_BUDGET_CHARS, "{}", chars(&held));
    let print = &held["print_check"];
    assert!((1..6).contains(&listed(print, "flagged")), "{} listed", listed(print, "flagged"));
    assert_eq!(print["flagged"][0]["kind"], "on_edge");
    assert_eq!(listed(print, "flagged") + print["flagged_unlisted"]["unlisted"].as_u64().unwrap() as usize, 6);
}
