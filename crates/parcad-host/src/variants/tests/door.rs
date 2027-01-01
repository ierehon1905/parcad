//! What a sweep refuses, keeps and says while some of its variants are not judged.

use super::*;

/// Out of time is not judged, and what is not judged never leaves as a
/// file, whatever reason comes with it. The text is kept, naming it.
#[test]
fn a_variant_there_was_no_time_for_is_named_and_lets_no_file_be_written() {
    // A width of its own, so no other test has judged these graphs.
    let source = sent(&board_box().replace("width: 80", "width: 83.7").replace("width: 65", "width: 66.1"));
    let declared = declared(&source, script::BACKSTOP).unwrap().unwrap();
    let swept = sweep(&source, declared.clone(), &Which::Every, no_builds()).unwrap();
    assert_eq!(swept.pending(), ["usual", "open", "narrow"]);
    let report = swept.report();
    assert_eq!((&report["verdict"], &report["judged"]), (&json!("unfinished"), &json!("0 of 3")));
    assert_eq!(report["rows"][1]["verdict"], "not judged");
    assert!(report["next"].as_str().unwrap().contains("call evaluate_part again with the same arguments"), "{report}");
    let kept = swept.keep(None, "save_project").unwrap();
    assert_eq!(kept.waiting, ["3 of the part's 3 variants are not judged yet: \"usual\" (not built), \"open\" (not built), \"narrow\" (not built)"]);
    assert!(kept.not_measured.is_empty(), "another call measures all of it: {kept:?}");
    let mut many = sweep(&source, declared.clone(), &Which::Every, no_builds()).unwrap();
    while many.rows.len() < 32 {
        many.rows.append(&mut sweep(&source, declared.clone(), &Which::Every, no_builds()).unwrap().rows);
    }
    many.rows.truncate(32);
    many.rows.iter_mut().for_each(|row| row.standing = Standing::Pending("the geometry kernel was stopped ".repeat(20)));
    let said = many.keep(None, "edit_part").unwrap().waiting.remove(0);
    assert!(said.len() < 1200 && said.ends_with("and 24 more"), "{said}");
    let refused = swept.pass(Some("the user accepts it"), "export_part").unwrap_err();
    assert!(refused.starts_with("export_part refused: 3 of the part's 3 variants are not judged yet: \"usual\" (not built), "), "{refused}");

    // The scripts are on the same clock.
    let unrun = sweep(&source, declared, &Which::Every, Within { scripts: Duration::ZERO, ..no_builds() }).unwrap();
    assert_eq!(unrun.report()["rows"][2]["so_far"], "its script was not run");
    assert_eq!(unrun.report()["same_in_every"], json!(null), "nobody knows what those state");
}

/// One motion pair longer than the host gives any call leaves a variant
/// unjudged however often it is asked. That shuts no part in for good: the
/// user's reason writes it, and what is written says "not measured".
#[test]
fn a_variant_no_call_can_judge_is_the_users_to_accept_and_is_never_called_passed() {
    let source = sent(&board_box().replace("width: 80", "width: 84.1").replace("width: 65", "width: 66.3"));
    let declared = declared(&source, script::BACKSTOP).unwrap().unwrap();
    let within = no_builds();
    let mut rows = rows_of(&source, &declared, &declared.names(), within);
    for (row, stuck) in rows.iter_mut().zip([false, true, false]) {
        let ready = row.ready.as_ref().unwrap();
        if stuck {
            let stopped = parcad_evaluation::Pending::motion_pairs(parcad_occt::protocol::MotionsLeft { swept: 3, of: 40, stalled: true }, 600);
            held(&STUCK).put(ready.key.clone(), Arc::new(how_far(&[stopped], true)), 0);
        } else {
            let door = Door { verdicts: Default::default(), measuring: Vec::new() };
            keep(ready.judged.clone(), Arc::new(Judged { door, shapes: Vec::new(), bodies: 4, size: [84.1, 40.0, 22.2], volume_mm3: None }));
        }
    }
    judge_rows(&mut rows, within);
    let swept = finish(declared, rows);
    let report = swept.report();
    assert_eq!((&report["verdict"], &report["pending"]), (&json!("unfinished"), &json!(["open"])));
    assert_eq!(report["rows"][1]["so_far"], "3 of 40 motion pairs swept; the next takes more than 600 s, all this host gives a call");
    assert!(report["next"].as_str().unwrap().contains("another call gets no further"), "{report}");

    let refused = swept.pass(None, "export_part").unwrap_err();
    assert!(refused.starts_with("export_part refused: not measured, so neither passed nor failed: variant \"open\": 3 of 40 motion pairs swept"), "{refused}");
    assert!(refused.contains("pass allow_failing only with the reason they give you"), "{refused}");
    let passed = swept.pass(Some("it turned freely on the last print"), "export_part").unwrap();
    assert_eq!(passed.allow_failing.as_deref(), Some("it turned freely on the last print"));
    assert!(passed.not_measured[0].starts_with("variant \"open\": 3 of 40 motion pairs swept"), "{passed:?}");
    assert!(swept.lines()[1].starts_with("open: not measured, 3 of 40"), "{:?}", swept.lines());
}

/// A variant that fails before all of it is measured counts as failing, is
/// refused by that failure, and still lets no file go before the rest is in.
#[test]
fn a_variant_that_fails_already_is_named_with_what_it_fails() {
    let source = sent(&board_box().replace("width: 80", "width: 85.3").replace("width: 65", "width: 67.9"));
    let declared = declared(&source, script::BACKSTOP).unwrap().unwrap();
    let mut rows = rows_of(&source, &declared, &declared.names(), no_builds());
    let failed = parcad_evaluation::FailedCheck {
        check: "turns lid clearOf hinge".into(),
        measured_mm: Some(0.12),
        measured_mm3: None,
        measured_mm2: None,
        measured: None,
        mismatch: None,
        between: None,
        also_failing: None,
        at: None,
        surface_of: None,
        opposite_surface_of: None,
        why: None,
    };
    let failing = parcad_evaluation::ChecksReport {
        verdict: "failed",
        passed: 1,
        failed: vec![failed],
        so_far: Some("found with 3 of 40 motion pairs measured".into()),
        motions: Vec::new(),
        mechanism: Vec::new(),
    };
    for (row, checks) in rows.iter_mut().zip([None, Some(failing), None]) {
        let left = parcad_evaluation::Pending::motion_pairs(parcad_occt::protocol::MotionsLeft { swept: 3, of: 40, stalled: false }, 20);
        let measuring = checks.iter().map(|_| left.clone()).collect();
        let door = Door { verdicts: parcad_evaluation::Verdicts { checks, ..Default::default() }, measuring };
        row.standing = Standing::Judged(Arc::new(Judged { door, shapes: Vec::new(), bodies: 4, size: [85.3, 40.0, 22.2], volume_mm3: None }));
    }
    let swept = finish(declared, rows);
    let report = swept.report();
    assert_eq!((&report["verdict"], &report["failed"], &report["pending"]), (&json!("failed"), &json!(["open"]), &json!(null)));
    assert_eq!(report["rows"][1]["so_far"], "found with 3 of 40 motion pairs measured");
    for refused in [swept.keep(None, "edit_part").unwrap_err(), swept.pass(None, "export_part").unwrap_err()] {
        assert!(refused.contains("in variant \"open\", 1 of the part's own check fails — turns lid clearOf hinge measured 0.12 mm"), "{refused}");
    }
    let kept = swept.keep(Some("a mock-up"), "edit_part").unwrap();
    assert_eq!(kept.waiting, ["1 of the part's 3 variants is not judged yet: \"open\" (fails, with 3 of 40 motion pairs swept)"]);
    assert!(swept.pass(Some("a mock-up"), "export_part").unwrap_err().contains("not judged yet: \"open\""));
}
