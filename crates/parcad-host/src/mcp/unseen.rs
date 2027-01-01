//! What a reply says of whether the user sees the part: in the chat's 3D view, or in a chat that draws no MCP Apps,
//! with no window showing it, as a picture to paste.

use super::*;

/// How wide the picture is that stands in for the 3D view.
const PASTED_WIDTH: u32 = 960;

/// The saved part as a picture to paste. open_project makes it itself: told to ask another tool for one, a model
/// did in 7 trials of 16 (eval/field/show-it-where-nothing-draws.md).
pub(super) fn picture_to_paste(project: &str) -> Result<String, String> {
    let budget = service::budget(Some(VIEWER_KERNEL_S));
    let source = service::resolve_script(None, Some(project), &[], None)?;
    let built = source.build(budget.script)?;
    // Named by the graph: the script alone misses a change in a module it imports, and an earlier reply's link would show the new part.
    let stem = render_stem(&built.graph.to_string(), PASTED_WIDTH, false, true);
    let doc = service::parse_graph(built.graph.clone())?;
    let evaluated = service::evaluate_to_view(&doc, budget.kernel).map_err(|e| located(&built, &doc, e))?;
    let png = service::card(&evaluated, PASTED_WIDTH)?;
    let kept = service::keep_export(&format!("renders/{stem}-shown.png"), &png)?;
    Ok(markdown_image("part", kept.reference()))
}

/// `shown` with the picture, or why there is none, and either way where the user can turn the part.
pub(super) fn said(shown: OnScreen, host: service::Capability, drawn: Result<String, String>) -> OnScreen {
    let (markdown, first) = match drawn {
        Ok(markdown) => (
            Some(markdown),
            "this chat draws no 3D view and no parcad window is showing the part, so the user has seen nothing yet. Paste \
             `markdown`, the part's picture, in your reply: that is what they see."
                .to_string(),
        ),
        Err(why) => (None, format!("the user has seen nothing: this chat draws no 3D view, and no picture was made of the part: {why}")),
    };
    OnScreen { not_in_chat: Some(first + &to_turn(host)), markdown, ..shown }
}

fn to_turn(host: service::Capability) -> String {
    match (host.window, host.sharing) {
        (Some(window), true) => format!(
            " To turn it in 3D they open {window}, signed in to this same account; share_part makes a public page \
             instead, which needs their yes first."
        ),
        (Some(window), false) => format!(" To turn it in 3D they open {window}, signed in to this same account."),
        (None, true) => " To turn it in 3D: share_part makes a public page, which needs their yes first.".into(),
        (None, false) if host.hosted => String::new(),
        (None, false) => " To turn it in 3D they open the parcad app.".into(),
    }
}

/// What a write's reply tells the model about the chat's 3D view of the part, in a chat that draws one: a view still
/// open redraws by itself, and only a part with none open needs open_project, so a chat gains one card when it lost its view and none otherwise.
pub(super) fn chat_view(project: &str, connection: &str, draws: bool) -> Option<&'static str> {
    draws.then(|| {
        if crate::part_watch::watched(project, connection) {
            "the 3D view of this part open in the chat redraws by itself with this change; do not open the part again"
        } else {
            "no 3D view of this part is open in the chat any more: open_project it to show this change"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a picture or without, the reply names only what this host lists, and a public page only with the user's yes.
    #[test]
    fn a_part_nobody_sees_is_shown_by_what_this_host_has() {
        for hosted in [true, false] {
            for sharing in [true, false] {
                for window in [None, Some("https://parcad.dev/app")] {
                    for drawn in [Ok("![part view](x.png)".to_string()), Err("too slow".to_string())] {
                        let host = service::Capability { sharing, window, ..service::capability(hosted) };
                        let reply = said(identified(session::get(), Vec::new(), false), host, drawn.clone());
                        let why = reply.not_in_chat.expect("it says why");
                        let listed = Parcad::new().with_capability(host).tool_router;
                        assert_eq!(why.contains(share::NAME), listed.has_route(share::NAME), "{why}");
                        assert_eq!(why.contains(share::NAME), why.contains("needs their yes first"), "{why}");
                        assert_eq!(why.contains("parcad.dev/app"), window.is_some(), "{why}");
                        assert_eq!(why.contains("`markdown`"), drawn.is_ok(), "{why}");
                        assert_eq!(why.contains("too slow"), drawn.is_err(), "{why}");
                        assert_eq!(reply.markdown, drawn.ok());
                    }
                }
            }
        }
    }

    /// Two projects with one `part.js` and different modules are two pictures.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_changed_module_makes_another_picture() {
        let stand = crate::shared::tests::Stand::new("unseen-module");
        tenant::tests::as_build(stand.account("acme"), || {
            projects::write("Block", "import { size } from './lib.js'; return box(size, 1, 1);").unwrap();
            let folder = tenant::current().root.join("Block.parcad");
            let drawn = |size: u32| {
                std::fs::write(folder.join("lib.js"), format!("export const size = {size};")).unwrap();
                picture_to_paste("Block").unwrap()
            };
            let name = |line: &str| line.split('?').next().unwrap().to_string();
            assert_ne!(name(&drawn(2)), name(&drawn(5)));
        });
    }
}
