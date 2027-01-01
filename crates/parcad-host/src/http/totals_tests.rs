//! The daily totals, read back after calls over HTTP.

use std::sync::Arc;

use super::tests::{call_tool, on_a_spare_port};
use crate::tenant::tests::links;
use crate::tenant::{self, TenantId};

/// The daily totals count calls by tool, refusals by limit and failures
/// by kind, and hold nothing that names an account, a token or a part
/// (`stats.rs`).
#[test]
fn the_daily_totals_count_calls_and_name_no_one() {
    let dir = crate::tenant::tests::fresh_root("totals");
    let file = dir.join("tokens");
    let acme = tenant::issue(TenantId::new("acme").unwrap(), &file).unwrap();
    let bolt = tenant::issue(TenantId::new("bolt").unwrap(), &file).unwrap();
    let mut limits = crate::limits::Limits::hosted();
    limits.repeats = Some(1);
    let totals = dir.join("stats");
    let policy = tenant::Policy {
        limits,
        server: Arc::new(crate::limits::Gate::new(Some(4))),
        shipped: None,
        stats: Some(Arc::new(crate::stats::Stats::open(&totals).unwrap())),
        ..tenant::Policy::hosted()
    };
    let accounts = tenant::Accounts::read(&file, &dir.join("tenants"), links()).unwrap().governed(policy);
    let port = on_a_spare_port(Some(accounts));
    for token in [&acme, &acme, &bolt] {
        assert_eq!(call_tool(port, token, "read_docs", serde_json::json!({ "topic": "gaps" })).status, 200);
    }
    let thrown = call_tool(port, &bolt, "evaluate_part", serde_json::json!({ "script": "throw new Error('gizmo-arm-left')" }));
    assert!(thrown.body.contains("gizmo-arm-left"), "the script ran and threw: {}", thrown.body);
    let misnamed = call_tool(port, &bolt, "evaluate_part", serde_json::json!({ "script": "return box(1, 1, 1);", "gizmo_depth": 1 }));
    assert!(misnamed.body.contains("gizmo_depth"), "the argument was refused by name: {}", misnamed.body);
    let missing = call_tool(port, &acme, "evaluate_part", serde_json::json!({ "project": "gizmo-shelf" }));
    assert!(missing.body.contains("no project at"), "the part was looked for: {}", missing.body);
    for (token, angle) in [(&acme, 1), (&acme, 2), (&bolt, 3)] {
        call_tool(port, token, "evaluate_part", serde_json::json!({ "script": format!("const gizmo = box(1, 1, 1);\nreturn gizmo.rotate([{angle}, 0, 0]);") }));
    }

    let day = crate::stats::read(&totals).unwrap().pop().expect("today's totals");
    assert_eq!(day.calls["read_docs"], 3, "{day:?}");
    assert_eq!(day.calls["evaluate_part"], 6, "{day:?}");
    assert_eq!(day.limited["same_call"], 1, "{day:?}");
    assert_eq!(day.limited_by_tool["read_docs"]["same_call"], 1, "{day:?}");
    assert_eq!(serde_json::json!(day.failed), serde_json::json!({ "invalid_request": 2, "script": 4 }), "nothing here is the server's fault");
    assert_eq!(day.ended_by_client["other"].get("broke"), None, "{day:?}");
    let causes = &day.failed_by_tool["evaluate_part"];
    assert_eq!((causes["script"], causes["arguments"], causes["not_found"]), (4, 1, 1), "{day:?}");
    assert_eq!(serde_json::json!([day.mistakes, day.people_by_mistake]), serde_json::json!([{ "arguments": 1, "other": 1, "rotate": 3 }, { "arguments": 1, "other": 1, "rotate": 2 }]));
    assert_eq!(day.starts, 1, "{day:?}");
    let written = std::fs::read_to_string(totals.join("today.json")).unwrap();
    for name in ["acme", "bolt", "gizmo", "shelf", &acme, &bolt] {
        assert!(!written.contains(name), "{name:?} is in the totals: {written}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What an alert is read from: who met which trouble, how the calls of each client ended, and a call made in
/// circles, the page's own that no other total counts included. None of it names anyone.
#[test]
fn the_daily_totals_show_trouble_by_people_and_by_client() {
    let dir = crate::tenant::tests::fresh_root("trouble");
    let file = dir.join("tokens");
    let acme = tenant::issue(TenantId::new("acme").unwrap(), &file).unwrap();
    let bolt = tenant::issue(TenantId::new("bolt").unwrap(), &file).unwrap();
    let mut limits = crate::limits::Limits::hosted();
    limits.build_seconds_per_day = Some(0);
    limits.page_seconds_per_day = Some(0);
    limits.calls_per_minute = None;
    let totals = dir.join("stats");
    let policy = tenant::Policy {
        limits,
        shipped: None,
        stats: Some(Arc::new(crate::stats::Stats::open(&totals).unwrap())),
        ..tenant::Policy::hosted()
    };
    let accounts = tenant::Accounts::read(&file, &dir.join("tenants"), links()).unwrap().governed(policy);
    let port = on_a_spare_port(Some(accounts));
    let project = dir.join("tenants/acme/gizmo.parcad");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("part.js"), "return box(1, 1, 1);").unwrap();

    for _ in 0..61 {
        call_tool(port, &acme, "view_part", serde_json::json!({ "project": "gizmo" }));
    }
    for _ in 0..1_001 {
        call_tool(port, &acme, "watch_part", serde_json::json!({ "project": "gizmo", "after": "an older one" }));
    }
    call_tool(port, &acme, "view_part", serde_json::json!({ "draw": ["gizmo"] }));
    for token in [&acme, &acme, &bolt] {
        call_tool(port, token, "evaluate_part", serde_json::json!({ "script": "return box(1, 1, 1);" }));
    }
    call_tool(port, &bolt, "read_docs", serde_json::json!({ "topic": "gaps" }));

    let day = crate::stats::read(&totals).unwrap().pop().expect("today's totals");
    let shown = serde_json::json!([day.people_by_trouble, day.loops, day.ended_by_client]);
    assert_eq!(
        shown,
        serde_json::json!([
            { "build_seconds_per_day": 2, "loop": 1, "page_seconds_per_day": 1 },
            { "view_part": { "other": 1 }, "watch_part": { "other": 1 } },
            { "other": { "answered": 1, "limited": 64 } },
        ])
    );
    let written = std::fs::read_to_string(totals.join("today.json")).unwrap();
    for name in ["acme", "bolt", "gizmo"] {
        assert!(!written.contains(name), "{name:?} is in the totals: {written}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
