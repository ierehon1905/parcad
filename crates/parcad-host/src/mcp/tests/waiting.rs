//! An edit and a save kept while a verdict waits.

use super::*;

/// A text kept before every verdict was in says so first, and how to get
/// the verdict without the edits, which would no longer be found in it.
#[test]
fn a_change_kept_unjudged_opens_with_the_call_that_judges_it() {
    let waiting = vec!["the part's own checks are not judged yet: 36 of the 112 motion pairs they sweep were in within this call's time".to_string()];
    let passed = service::Passed { waiting, ..Default::default() };
    let said = not_judged_yet(&passed, "dial", false).unwrap();
    assert!(said.starts_with("Saved, but the part's own checks are not judged yet: 36 of the 112"), "{said}");
    assert!(said.contains("Call evaluate_part with { project: \"dial\" } until") && said.contains("export_part refuses"), "{said}");
    assert!(not_judged_yet(&passed, "dial", true).unwrap().contains("{ project: \"dial\", variant: \"all\" }"));
    assert_eq!(not_judged_yet(&service::Passed::default(), "dial", true), None, "every verdict is in");

    let mut reply = serde_json::json!({
        "still_to_measure": { "next": "call evaluate_part again on the same part (the same script, or project and edits)" },
        "variants": { "pending": ["small"], "next": "call evaluate_part again with the same arguments" },
        "volume_mm3": 1.0,
    });
    open_with_what_waits(&mut reply, said.clone());
    assert_eq!(reply.as_object().unwrap().keys().collect::<Vec<_>>(), ["not_judged_yet", "variants", "volume_mm3"]);
    assert_eq!((&reply["not_judged_yet"], &reply["variants"]), (&serde_json::json!(said), &serde_json::json!({ "pending": ["small"] })));
}

/// A change whose checks need more calls than one is kept by the first and
/// says so; evaluate_part finishes them, and no file is written until then.
#[test]
#[ignore = "needs the kernel worker"]
fn an_edit_whose_checks_wait_is_kept_and_no_file_is_written_until_they_are_in() {
    projects::tests::scoped(|_| {
        session::tests::scoped(|| {
            // Bodies of this test's own: pairs another test left with the worker never wait.
            let script = "const lid = box(21, 19, 2).at(0, 0, 4.7);\n\
                          return { bodies: { base: box(21, 19, 4), lid, pin: cylinder(2.7, 6).at(31, 0, 0) } };";
            projects::create("tin", script).unwrap();
            let checked = "}, checks: [{ clear: [\"base\", \"lid\"], atLeast: 0.5 }] };";
            let evaluate = || {
                let request = serde_json::from_value(serde_json::json!({ "project": "tin" })).unwrap();
                run(Parcad::new().evaluate_part(Parameters(request))).expect("built").structured_content.unwrap()
            };
            let export = || {
                let request: Args<ExportRequest> = serde_json::from_value(serde_json::json!({ "project": "tin", "format": "stl" })).unwrap();
                run(Parcad::new().export_part(Parameters(request)))
            };

            service::tests::share_for_pairs(Some(0.0));
            let kept = run(Parcad::new().edit_part(edit_request(serde_json::json!({
                "project": "tin", "edits": [{ "old": "} };", "new": checked }],
            }))))
            .expect("a verdict still to come refuses no edit")
            .structured_content
            .unwrap();
            assert_eq!(kept.as_object().unwrap().keys().next().unwrap(), "not_judged_yet", "{kept}");
            let said = kept["not_judged_yet"].as_str().unwrap();
            assert!(said.starts_with("Saved, but ") && said.contains("evaluate_part with { project: \"tin\" }"), "{said}");
            assert!(kept.get("checks").is_none() && kept.get("still_to_measure").is_none(), "{kept}");
            assert!(projects::read("tin").unwrap().contains("atLeast: 0.5"), "written");

            let saved = run(Parcad::new().save_project(Parameters(Args(SaveRequest {
                file: None,
                name: "tin".into(),
                script: projects::read("tin").unwrap(),
                timeout_s: None,
                allow_failing: None,
            }))))
            .expect("nor a save");
            assert!(saved.0.not_judged_yet.is_some(), "two of the three pairs were in");
            let mut calls = 0;
            while evaluate().get("still_to_measure").is_some() {
                calls += 1;
                assert!(calls < 4, "three pairs in all");
            }
            service::tests::share_for_pairs(None);
            assert_eq!(evaluate()["checks"]["verdict"], "passed");
            export().expect("every verdict is in");

            // The same edit judged at once and failing is refused as ever.
            let refused = run(Parcad::new().edit_part(edit_request(serde_json::json!({
                "project": "tin", "edits": [{ "old": "4.7", "new": "3.4" }],
            }))))
            .err()
            .expect("refused");
            assert!(refused.message.starts_with("edit_part refused: 1 of the part's own check fails"), "{}", refused.message);
            assert!(projects::read("tin").unwrap().contains("4.7"), "refused before the write");
        })
    })
}
