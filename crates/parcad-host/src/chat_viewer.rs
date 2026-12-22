//! Where a chat client draws the part: the MCP Apps page `ui://parcad/viewer`,
//! and the keys each client reads to place it.
//!
//! The extension draws a view in the conversation, where it scrolls away with
//! the text. A client with a panel beside the chat reads a key of its own:
//! Claude reads `preferredDisplayMode` on the resource, and its `fullscreen` is
//! that panel; Antigravity reads an `aux_pane` entrypoint on the tool.

/// The in-chat viewer: an MCP Apps page a client renders beside `open_project`.
pub(crate) const VIEWER_URI: &str = "ui://parcad/viewer";
pub(crate) const VIEWER_MIME: &str = "text/html;profile=mcp-app";

/// What a tool carries for the viewer, or `None` for a tool it is not drawn beside.
pub(crate) fn tool_meta(tool: &str) -> Option<serde_json::Value> {
    match tool {
        // `ui/resourceUri` is the key hosts read before the extension was final.
        "open_project" => Some(serde_json::json!({
            "ui": { "resourceUri": VIEWER_URI },
            "ui/resourceUri": VIEWER_URI,
            "com.google.antigravity/ui": { "entrypoints": [{ "type": "aux_pane", "title": "ParCAD" }] },
        })),
        "view_part" => {
            Some(serde_json::json!({ "ui": { "resourceUri": VIEWER_URI, "visibility": ["app"] } }))
        }
        _ => None,
    }
}

/// What the viewer page itself carries, on its `resources/read` content.
pub(crate) fn resource_meta() -> serde_json::Value {
    serde_json::json!({ "ui": { "prefersBorder": false, "preferredDisplayMode": "fullscreen" } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_opens_beside_the_chat_where_the_client_has_a_panel() {
        assert_eq!(
            resource_meta()["ui"]["preferredDisplayMode"],
            "fullscreen",
            "Claude's side panel"
        );
        let open = tool_meta("open_project").unwrap();
        assert_eq!(
            open["com.google.antigravity/ui"]["entrypoints"][0]["type"], "aux_pane",
            "Antigravity's side pane"
        );
        assert!(
            tool_meta("evaluate_part").is_none(),
            "a draft is not drawn beside the chat"
        );
    }
}
