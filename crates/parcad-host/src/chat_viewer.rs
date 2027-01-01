//! Where a chat client draws the part: the MCP Apps page `ui://parcad/viewer`,
//! and the keys each client reads to place it.
//!
//! The extension draws a view in the conversation, where it scrolls away with
//! the text. A client with a panel beside the chat reads a key of its own:
//! Claude reads `preferredDisplayMode` on the resource, and its `fullscreen` is
//! that panel; Antigravity reads an `aux_pane` entrypoint on the tool.

/// The in-chat viewer: an MCP Apps page a client renders beside `open_project`.
///
/// Numbered: ChatGPT keeps the page it last reviewed under an address, so a page
/// that reads a reply the last one could not needs a new one. The tools still
/// under review there name the old address, which serves today's page too.
pub(crate) const VIEWER_URI: &str = "ui://parcad/viewer/2";
pub(crate) const VIEWER_URI_BEFORE: &str = "ui://parcad/viewer";
pub(crate) const VIEWER_MIME: &str = "text/html;profile=mcp-app";

/// ParCAD's mark for a client's own title bar and tabs. Inline, because Claude fetches no icon by
/// address: a PNG of 64 to 128 px under 10 KB, or it draws the site's favicon and says nothing.
pub(crate) fn icon() -> rmcp::model::Icon {
    let png = include_bytes!("../../../app/public/favicon-96.png");
    let inline = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png);
    rmcp::model::Icon::new(format!("data:image/png;base64,{inline}"))
        .with_mime_type("image/png")
        .with_sizes(vec!["96x96".to_string()])
}

/// The tools as `client` (`stats::client_of`) lists them. OpenAI's sidebar draws lines, so My parts goes there as one:
/// a tool's own icon comes before the mark, which Claude and the rest keep.
pub(crate) fn listed_for(client: &str, mut tools: Vec<rmcp::model::Tool>) -> Vec<rmcp::model::Tool> {
    if !matches!(client, "chatgpt" | "codex") {
        return tools;
    }
    if let Some(tool) = tools.iter_mut().find(|tool| tool.name == "my_parts") {
        tool.icons = Some(vec![line_icon()]);
        let style = ("openai/iconStyle".to_string(), serde_json::json!("monochrome"));
        tool.meta.get_or_insert_default().0.extend([style]);
    }
    tools
}

fn line_icon() -> rmcp::model::Icon {
    let inline = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, include_bytes!("menu-icon.svg"));
    rmcp::model::Icon::new(format!("data:image/svg+xml;base64,{inline}"))
        .with_mime_type("image/svg+xml")
        .with_sizes(vec!["any".to_string()])
}

/// What a tool carries for the viewer, or `None` for a tool it is not drawn beside.
pub(crate) fn tool_meta(tool: &str) -> Option<serde_json::Value> {
    match tool {
        // `ui/resourceUri` is the key hosts read before the extension was final.
        "open_project" => Some(serde_json::json!({
            "ui": { "resourceUri": VIEWER_URI },
            "ui/resourceUri": VIEWER_URI,
            "com.google.antigravity/ui": { "entrypoints": [{ "type": "aux_pane", "title": "ParCAD" }] },
        })),
        // Opened by the person from the chat's sidebar (ChatGPT) or its Artifacts page (Claude), with no arguments.
        // No `visibility`: Claude opens only a tool its model may call too.
        "my_parts" => Some(serde_json::json!({
            "ui": { "resourceUri": VIEWER_URI },
            "ui/resourceUri": VIEWER_URI,
            "openai/ui": { "entrypoints": [{ "type": "global" }] },
        })),
        "view_part" | "watch_part" | "parts_page" => {
            // No page of its own: Claude's directory adds up the pages tools name, against 2 MB in all.
            Some(serde_json::json!({ "ui": { "visibility": ["app"] } }))
        }
        // The page's Share button calls it as well as the model.
        "share_part" => Some(serde_json::json!({ "ui": { "visibility": ["model", "app"] } })),
        _ => None,
    }
}

/// What the viewer page itself carries, on its `resources/read` content.
pub(crate) fn resource_meta() -> serde_json::Value {
    // Copying a part's link: a client that grants nothing still shows it to select by hand.
    let permissions = serde_json::json!({ "clipboardWrite": {} });
    serde_json::json!({ "ui": { "prefersBorder": false, "preferredDisplayMode": "fullscreen", "permissions": permissions } })
}

/// What the viewer may report of how it was used: daily totals under these
/// names and nothing else, so no part, account or chat reaches the totals.
pub(crate) const TALLIED: &[&str] = &[
    // Drawn at all, and drawn straight into a pane beside the chat rather than in it.
    "drawn",
    "drawn_beside",
    // The card said why it could not draw the part.
    "not_drawn",
    // Turned, slid or zoomed by hand, once for each part drawn.
    "turned",
    // Drawn again in place after the part was saved, without a second view.
    "redrawn_live",
    "expanded",
    "back_to_chat",
    "print_view",
    "section",
    "body_hidden",
    "motion_played",
    // A spot pinned and an area drawn; `face_marked` is what 0.0.71's viewer, still cached in some chats, sends for a pin.
    "pin_placed",
    "area_drawn",
    // The pencil taken by its button; an area drawn without one was drawn with Shift held.
    "pencil_taken",
    "face_marked",
    "marks_cleared",
    // Marks handed to the model with the user's next message.
    "marks_told",
    // My parts drawn, a part opened from it, the way back to it taken, and a ready request sent to the chat.
    "parts_listed",
    "part_picked",
    "back_to_parts",
    "request_sent",
    // The Share button's panel opened, the part's link copied from it, and the link closed.
    "share_opened",
    "link_copied",
    "link_closed",
    // Sign in pressed by a person who has not, which asks the chat for it.
    "sign_in_asked",
    "theme_light",
    "theme_dark",
];

/// More of one thing in one report than a person does in a session is not a person.
const MOST_PER_REPORT: u32 = 200;

/// What the viewer sends `view_part` of its use: counts by name since its last report, and its chat.
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tally {
    /// The chat's name for itself.
    #[serde(default)]
    pub host: Option<String>,
    /// Times each thing happened since the last report.
    pub counts: std::collections::BTreeMap<String, u32>,
}

impl Tally {
    /// The counts under names the totals keep, each held to what a session can do.
    pub(crate) fn kept(&self) -> Vec<(&'static str, u64)> {
        TALLIED
            .iter()
            .filter_map(|name| self.counts.get(*name).filter(|n| **n > 0).map(|n| (*name, u64::from((*n).min(MOST_PER_REPORT)))))
            .collect()
    }

    /// The chat as one word of a closed set: nothing the viewer was told reaches the totals but this.
    pub(crate) fn host(&self) -> &'static str {
        let name = self.host.as_deref().unwrap_or_default().to_ascii_lowercase();
        let named = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if named(&["antigravity"]) {
            "antigravity"
        } else if named(&["chatgpt", "openai"]) {
            "chatgpt"
        } else if named(&["claude"]) {
            "claude"
        } else if named(&["code", "vscode"]) {
            "vscode"
        } else {
            "other"
        }
    }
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

    /// Claude drops the whole of `serverInfo` past about 16,000 characters, and an icon past its limits.
    #[test]
    fn the_icon_is_one_claude_draws() {
        use rmcp::ServerHandler as _;
        let server = crate::mcp::Parcad::new().get_info().server_info;
        assert!(serde_json::to_string(&server).unwrap().len() < 16_000);
        let icons = server.icons.expect("the server declares an icon");
        let inline = icons[0].src.strip_prefix("data:image/png;base64,").expect("an inline PNG");
        let png = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, inline).unwrap();
        assert!(png.len() < 10_000, "{} bytes", png.len());
        let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        assert_eq!((side(16), side(20)), (96, 96), "the size the icon states is the PNG's own");
    }

    /// Only the closed set is kept, each count capped, and a chat is one word of its own set.
    #[test]
    fn a_tally_keeps_only_its_own_names() {
        let tally: Tally = serde_json::from_value(serde_json::json!({
            "host": "Claude Desktop 1.2 (leon@example.com)",
            "counts": { "drawn": 1, "face_marked": 5000, "part:secret-widget": 3, "section": 0 }
        }))
        .unwrap();
        assert_eq!(tally.kept(), vec![("drawn", 1), ("face_marked", u64::from(MOST_PER_REPORT))]);
        assert_eq!(tally.host(), "claude");
        let other: Tally = serde_json::from_value(serde_json::json!({ "counts": {} })).unwrap();
        assert_eq!(other.host(), "other");
    }

    #[test]
    fn my_parts_is_a_line_icon_in_openais_menu_and_the_mark_elsewhere() {
        let listed = |client: &str| {
            let tools = ["my_parts", "open_project"].map(|name| {
                let mut tool = rmcp::model::Tool::new(name, "", serde_json::Map::new());
                tool.meta = Some(rmcp::model::MetaObject(tool_meta(name).unwrap().as_object().unwrap().clone()));
                tool
            });
            serde_json::to_value(listed_for(client, tools.into())).unwrap()
        };
        let [mine, open] = [0, 1].map(|at| listed("chatgpt")[at].clone());
        assert!(mine["icons"][0]["src"].as_str().unwrap().starts_with("data:image/svg+xml;base64,"));
        assert_eq!(mine["_meta"]["openai/iconStyle"], "monochrome");
        assert_eq!(mine["_meta"]["openai/ui"]["entrypoints"][0]["type"], "global", "what was there stays");
        assert!(open["icons"].is_null());
        assert!(listed("claude")[0]["icons"].is_null(), "Claude takes a tool's icon before the server's mark, and draws no SVG");
    }
}
