//! The one time a part's owner is told it can have a public link: people work in their own chats, where nothing else says so.

use super::{link, put, writing, FOLDER};
use crate::tenant;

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
