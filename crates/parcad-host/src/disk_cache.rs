//! Builds kept on disk, so a part opened after a restart, or after the few
//! builds in memory have moved on, is read back rather than built.
//!
//! An entry holds what `service::Build` holds: the mesh, its
//! [`parcad_evaluation::MeshMeasures`], the body pairs, the author's checks and
//! the print check. It is found by everything that decides those (`key.rs`).
//!
//! Only on somebody's own computer: a hosted server's accounts have folders
//! that expire and are deleted whole, and a copy kept here would outlive both.
//!
//! Best effort throughout: a write that fails is dropped, and a file that does
//! not read back whole is a miss.
//!
//! docs/ARCHITECTURE.md, "One worker serves many requests".

mod entry;
mod key;
#[cfg(test)]
pub(crate) mod tests;
mod writer;

use crate::tenant::Mode;
use entry::{entry_path, read_entry, touch_mtime};
pub use key::MadeBy;
use key::{cache_hash, DeflectionKey};
use parcad_evaluation::checks::ChecksReport;
use parcad_evaluation::{MeshMeasures, PrintCheck};
use parcad_occt::protocol::MeshFor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Past either, the oldest entries go until four fifths of it is left.
const DEFAULT_MAX_BYTES: u64 = 512 * 1024 * 1024;
const DEFAULT_MAX_FILES: usize = 128;

/// A snapshot of a [`crate::service`] build ready to persist to disk.
#[derive(Clone)]
pub struct CachedBuild {
    pub success: Arc<parcad_occt::Success>,
    pub measures: Option<Arc<MeshMeasures>>,
    pub checks: Option<ChecksReport>,
    pub print_check: Option<Option<PrintCheck>>,
    pub wall_ms: u64,
}

/// A build restored from disk, ready to insert into the in-memory `BUILDS` cache.
pub struct LoadedBuild {
    pub success: parcad_occt::Success,
    pub measures: Option<MeshMeasures>,
    pub checks: Option<ChecksReport>,
    pub print_check: Option<Option<PrintCheck>>,
    pub wall_ms: u64,
}

#[cfg(test)]
thread_local! {
    static TEST_CACHE_DIR: std::cell::RefCell<Option<Option<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

/// Temporarily override the disk cache directory on the current thread during a test.
#[cfg(test)]
pub(crate) fn with_dir<T>(dir: Option<PathBuf>, work: impl FnOnce() -> T) -> T {
    struct Guard(Option<Option<PathBuf>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            TEST_CACHE_DIR.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let prev = TEST_CACHE_DIR.with(|slot| slot.borrow_mut().replace(dir));
    let _guard = Guard(prev);
    work()
}

/// Where the current caller's builds are kept, or `None` when they are not:
/// for a hosted account always, and wherever `PARCAD_BUILD_CACHE_DIR` is empty.
pub fn cache_dir() -> Option<PathBuf> {
    if crate::tenant::current().mode == Mode::Hosted {
        return None;
    }
    #[cfg(test)]
    {
        TEST_CACHE_DIR.with(|slot| slot.borrow().clone()).flatten()
    }
    #[cfg(not(test))]
    match std::env::var_os("PARCAD_BUILD_CACHE_DIR") {
        Some(dir) if dir.to_string_lossy().trim().is_empty() => None,
        Some(dir) => Some(PathBuf::from(dir)),
        None => default_cache_dir(),
    }
}

#[cfg(not(test))]
fn default_cache_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(dirs::cache_dir)
            .map(|p| p.join("parcad").join("builds"))
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(xdg).join("parcad").join("builds"));
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join(".cache").join("parcad").join("builds"))
    }
}

/// The build kept for `service_key`, its mesh fine enough for `mesh_for`.
pub fn load(made_by: &MadeBy, service_key: &str, mesh_for: MeshFor, shown_deflection: f64) -> Option<LoadedBuild> {
    load_from(&cache_dir()?, made_by, service_key, mesh_for, shown_deflection)
}

/// A mesh fine enough to show also serves an overview, so that is looked for first.
fn load_from(
    dir: &Path,
    made_by: &MadeBy,
    service_key: &str,
    mesh_for: MeshFor,
    shown_deflection: f64,
) -> Option<LoadedBuild> {
    let showing = DeflectionKey::Showing(shown_deflection.to_bits());
    let candidates: &[DeflectionKey] = match mesh_for {
        MeshFor::Showing => &[showing],
        MeshFor::Overview => &[showing, DeflectionKey::Overview],
        // Never kept: made for one reply.
        MeshFor::Glance => &[],
    };
    candidates.iter().find_map(|&key| {
        let path = entry_path(dir, &cache_hash(made_by, service_key, key));
        let loaded = read_entry(&path)?;
        if mesh_for == MeshFor::Showing && loaded.success.deflection_mm > shown_deflection {
            return None;
        }
        touch_mtime(&path);
        Some(loaded)
    })
}

/// Queue `build` to be written; one still waiting under the same key is replaced.
/// `made_by` is what built it, which may no longer be what is installed.
pub fn save_async(made_by: &MadeBy, service_key: &str, shown_deflection: f64, build: CachedBuild) {
    let Some(dir) = cache_dir() else {
        return;
    };
    let deflection = DeflectionKey::for_save(build.success.deflection_mm, shown_deflection);
    writer::enqueue(writer::WriteJob {
        dir,
        hash: cache_hash(made_by, service_key, deflection),
        build,
        max_bytes: DEFAULT_MAX_BYTES,
        max_files: DEFAULT_MAX_FILES,
    });
}

/// Wait until every queued write has finished.
pub fn flush() {
    writer::flush();
}
