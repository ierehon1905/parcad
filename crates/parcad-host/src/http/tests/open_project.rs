//! open_project over HTTP, for a client that draws the part in 3D and for one that draws nothing.

use super::*;

/// open_project as a client calls it, with `capabilities` in the request's
/// `_meta` the way claude.ai sends them: the whole result.
fn open_project_for(port: u16, account: &str, name: &str, capabilities: serde_json::Value) -> serde_json::Value {
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {
            "name": "open_project", "arguments": { "name": name, "wait_s": 0 },
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": capabilities,
            },
        },
    });
    let reply = exchange(
        port,
        "POST",
        "/mcp",
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", "open_project"),
            ("Host", PUBLIC_HOST),
            ("Authorization", &bearer(account)),
        ],
        &call.to_string(),
    );
    assert_eq!(reply.status, 200, "{}", reply.body);
    let message: serde_json::Value = serde_json::from_str(&reply.body).expect("a JSON reply");
    message["result"].clone()
}

fn draws_mcp_apps() -> serde_json::Value {
    serde_json::json!({ "extensions": { "io.modelcontextprotocol/ui": { "mimeTypes": ["text/html;profile=mcp-app"] } } })
}

/// The viewer takes the part from open_project's reply, because Claude's
/// Code tab renders it and forwards none of its own tool calls. A part
/// that does not build carries the reason instead, and the model is not
/// told the chat drew it but why it did not. A client that draws nothing is
/// sent no part, and its model hears the same reason.
#[test]
fn open_project_carries_the_reason_a_part_did_not_build_to_the_viewer_and_the_model() {
    let (dir, acme, _, port) = two_accounts();
    let project = dir.join("tenants/acme/bracket.parcad");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("part.js"), "throw new Error('gizmo-arm-left');").unwrap();

    let drawn = open_project_for(port, &acme, "bracket", draws_mcp_apps());
    assert_eq!(drawn["structuredContent"]["name"], "bracket", "{drawn}");
    assert!(drawn["structuredContent"].get("shown_in_chat").is_none(), "nothing was drawn: {drawn}");
    let error = drawn["_meta"]["parcad/viewer"]["error"].as_str().unwrap_or_else(|| panic!("{drawn}"));
    assert!(error.contains("gizmo-arm-left"), "{error}");
    assert_eq!(drawn["structuredContent"]["not_in_chat"], error, "{drawn}");

    let not_drawn = open_project_for(port, &acme, "bracket", serde_json::json!({}));
    assert_eq!(not_drawn["structuredContent"]["name"], "bracket", "{not_drawn}");
    assert!(not_drawn["structuredContent"].get("shown_in_chat").is_none(), "{not_drawn}");
    let why = not_drawn["structuredContent"]["not_in_chat"].as_str().unwrap_or_else(|| panic!("{not_drawn}"));
    assert!(why.contains("gizmo-arm-left"), "{why}");
    assert!(not_drawn["structuredContent"].get("markdown").is_none(), "there is no picture of it: {not_drawn}");
    assert!(not_drawn.get("_meta").is_none(), "a client that draws nothing is sent no part: {not_drawn}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The part itself rides in `_meta`, and only then does the model hear
/// the chat drew it.
#[test]
#[ignore = "needs the kernel worker"]
fn open_project_carries_the_part_to_a_client_that_draws_it() {
    let (dir, acme, _, port) = two_accounts();
    let project = dir.join("tenants/acme/bracket.parcad");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("part.js"), "return box(1, 1, 1);").unwrap();

    let drawn = open_project_for(port, &acme, "bracket", draws_mcp_apps());
    assert_eq!(drawn["structuredContent"]["shown_in_chat"], true, "{drawn}");
    let viewer = &drawn["_meta"]["parcad/drawn"];
    assert!(viewer["format"] == "parcad-mesh/4" && viewer["mesh"].as_str().is_some_and(|mesh| !mesh.is_empty()), "{drawn}");
    assert_eq!(viewer["script_sha256"], drawn["structuredContent"]["script_sha256"]);
    assert!(!drawn["content"][0]["text"].as_str().unwrap().contains("parcad-mesh"), "the mesh stays out of what the model reads");
    assert!(drawn["_meta"].get("parcad/viewer").is_none(), "an older page finds nothing it cannot read, and asks view_part: {drawn}");
    assert!(drawn["structuredContent"].get("markdown").is_none(), "a chat that draws the part needs no picture of it: {drawn}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Kimi's chat draws no MCP Apps, so the reply holds a picture of the part that opens with no bearer.
#[test]
#[ignore = "needs the kernel worker"]
fn open_project_hands_a_picture_to_a_client_that_draws_nothing() {
    let (dir, acme, _, port) = two_accounts();
    let project = dir.join("tenants/acme/bracket.parcad");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("part.js"), "return box(1, 1, 1);").unwrap();

    let opened = open_project_for(port, &acme, "bracket", serde_json::json!({}));
    let said = &opened["structuredContent"];
    assert!(said["not_in_chat"].as_str().is_some_and(|why| why.contains("the user has seen nothing yet")), "{opened}");
    assert!(said.get("shown_in_chat").is_none() && opened.get("_meta").is_none(), "{opened}");
    let line = said["markdown"].as_str().unwrap_or_else(|| panic!("{opened}"));
    let url = line.split_once("](").and_then(|(_, rest)| rest.strip_suffix(')')).unwrap_or_else(|| panic!("{line}"));
    let picture = exchange(port, "GET", route_of(url), &[], "");
    assert_eq!(picture.status, 200, "{line}");
    assert!(picture.bytes.starts_with(b"\x89PNG"), "{line}");
    let _ = std::fs::remove_dir_all(&dir);
}
