//! One writer at a time in a folder, across processes.
//!
//! While a hosted server is replaced, the old one ends its calls beside the new one and both write
//! the same volume (docs/HOSTING.md, "Upgrading"). Whoever reads a file, changes it and writes it
//! back whole holds its folder meanwhile, or one server puts back what the other has just changed.
//! An account's folder before the totals' folder, where both are held.

use std::fs::File;
use std::path::Path;

/// Hold `folder` until what this returns is dropped. `None` where a folder cannot be locked, as on
/// Windows: only a server on Unix ever has another beside it.
pub(crate) fn hold(folder: &Path) -> Option<File> {
    let folder = File::open(folder).ok()?;
    folder.lock().ok()?;
    Some(folder)
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn a_held_folder_makes_the_next_one_wait() {
        let dir = crate::tenant::tests::fresh_root("folder-lock");
        let held = super::hold(&dir).expect("a folder can be held");
        assert!(std::fs::File::open(&dir).unwrap().try_lock().is_err(), "another handle is another process");
        drop(held);
        assert!(std::fs::File::open(&dir).unwrap().try_lock().is_ok());
        assert!(super::hold(&dir.join("absent")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
