//! `share_part`: a public link to a saved part, for a model whose user asks for one.

use super::*;

/// Listed only where a part can be shared by link, which an operator turns on (`--shared-at`).
pub(super) const NAME: &str = "share_part";

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareRequest {
    /// The saved part, as list_projects spells it.
    pub project: String,
    /// `true` closes the link. Sharing again brings back the same one.
    #[serde(default)]
    pub stop: bool,
    /// Whether search engines may list the page. Off at first. On a part that
    /// is shared already it changes only that: the page keeps its version.
    #[serde(default)]
    pub in_search: Option<bool>,
}

/// What a request does to the link it is about.
enum Change {
    Stop,
    InSearch(bool),
    /// Put the saved part on its link, found by search engines or not from the start.
    Share(Option<bool>),
}

impl ShareRequest {
    fn change(&self) -> Change {
        let open = || crate::shared::link(&self.project).ok().flatten().is_some_and(|link| link.open);
        match self.in_search {
            _ if self.stop => Change::Stop,
            Some(on) if open() => Change::InSearch(on),
            first => Change::Share(first),
        }
    }
}

/// Whether these arguments build the part, which its account may be out of: a link is closed all the same.
pub(crate) fn builds(arguments: &[u8]) -> bool {
    serde_json::from_slice::<ShareRequest>(arguments).map_or(true, |request| matches!(request.change(), Change::Share(_)))
}

/// What share_part answers.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SharedPart {
    /// The part's page, for the user to send.
    url: String,
    /// Whether the page opens now.
    open: bool,
    in_search: bool,
    /// What anyone with the link can do, or that nobody can open it.
    says: &'static str,
    /// Why the page offers no copy of the part, when it does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    no_copy: Option<String>,
    /// The variant the page shows, for a part that has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    variant: Option<String>,
    /// What the part's own checks and the print check find wrong with what was shared.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    failing: Vec<String>,
    /// Which of those have no verdict yet, so nothing is known of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_judged: Vec<String>,
}

const OPEN_TO_ANYONE: &str = "Anyone with the link can view this version, download it and copy it with its script. A later save is not on the page until the part is shared again.";
const OPEN_WITHOUT_A_COPY: &str = "Anyone with the link can view this version and download it. A later save is not on the page until the part is shared again.";
const NOT_OPEN: &str = "The link is closed: whoever opens it reads that the part is no longer shared. Files and copies people already took stay theirs.";

#[tool_router(router = share_router, vis = "pub(super)")]
impl Parcad {
    /// A page of the part that opens without an account.
    #[tool(
        name = "share_part",
        annotations(title = "Share a part by link", read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = true),
        output_schema = reply_schema("share_part"),
        description = "Makes a public link to a saved part, for a user who asks to share it, publish it or send it to someone. The page opens without an account: the part in 3D, its measured size, 3MF, STL and STEP to download, and a button that copies the part with its script. No name or address of its author is on it, and none of their other parts. The page keeps the version shared; calling again with `project` alone puts the saved one on the same link. `stop: true` closes the link, and sharing later brings it back. A file for the user alone is export_part's `url`."
    )]
    async fn share_part(
        &self,
        Parameters(Args(request)): Parameters<Args<ShareRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        if request.stop && request.in_search.is_some() {
            return Err(invalid("`stop` closes the page, so `in_search` has nothing to act on: send one of them"));
        }
        let reply = blocking(move || {
            let project = &request.project;
            let change = request.change();
            let link = match change {
                Change::Stop => crate::shared::stop(project)?,
                Change::InSearch(on) => crate::shared::set_in_search(project, on)?,
                Change::Share(in_search) => crate::shared::share(project, in_search)?,
            };
            let says = match (&link.open, &link.not_copied) {
                (false, _) => NOT_OPEN,
                (true, None) => OPEN_TO_ANYONE,
                (true, Some(_)) => OPEN_WITHOUT_A_COPY,
            };
            // Shared either way: what it cannot measure in time is not a reason to call the link a failure.
            let (failing, not_judged) = if matches!(change, Change::Share(_)) { crate::shared::failing(project).unwrap_or_default() } else { Default::default() };
            Ok(SharedPart { url: link.url, open: link.open, in_search: link.in_search && link.open, says, no_copy: link.not_copied, variant: link.variant, failing, not_judged })
        })
        .await?;
        let reply = serde_json::to_value(reply).map_err(|e| ErrorData::internal_error(format!("serialising the link: {e}"), None))?;
        Ok(rmcp::model::CallToolResult::structured(reply))
    }
}
