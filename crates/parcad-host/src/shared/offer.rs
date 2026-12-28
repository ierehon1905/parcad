//! The one time a part's owner is told it can have a public link: people work in their own chats, where nothing else says so.

use super::{link, put, writing, Went, FOLDER};
use crate::tenant;
use std::path::Path;

/// The parts a link was offered for, one name on a line, in the account's folder.
pub(crate) const OFFERED: &str = ".shared/offered";

/// Whether the owner should be offered a link to this part now: once in its life, and never for one that had a link.
pub(crate) fn due(project: &str) -> bool {
    if !matches!(link(project), Ok(None)) {
        return false;
    }
    let root = &tenant::current().root;
    let _writing = writing(root);
    let at = root.join(OFFERED);
    let mut offered = std::fs::read_to_string(&at).unwrap_or_default();
    if offered.lines().any(|name| name == project) {
        return false;
    }
    offered.push_str(project);
    offered.push('\n');
    // An offer that cannot be kept would be made with every file.
    std::fs::create_dir_all(root.join(FOLDER)).is_ok() && put(&at, &offered).is_ok()
}

/// Parts were moved `to` another name, or deleted: their offers go with them. The caller holds [`writing`].
pub(super) fn follow(root: &Path, went: &Went, to: Option<&str>) {
    let at = root.join(OFFERED);
    let Ok(offered) = std::fs::read_to_string(&at) else { return };
    let follows = |name: &str| match (went.with(name), to) {
        (Some(rest), Some(to)) => Some(format!("{to}{rest}\n")),
        (Some(_), None) => None,
        (None, _) => Some(format!("{name}\n")),
    };
    let now: String = offered.lines().filter_map(follows).collect();
    if now != offered {
        if let Err(e) = put(&at, &now) {
            eprintln!("parcad: an offer did not follow its part: {e}");
        }
    }
}
