//! Which worker binary this host runs.

use super::{OcctError, WORKER};
use std::path::PathBuf;
use std::time::SystemTime;

/// The worker as it stands on disk. One put in its place under the same path
/// is another file, and a process of the old one is no longer this kernel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerFile {
    pub path: PathBuf,
    /// Its size and when it was written, or `None` for a name only starting it resolves.
    on_disk: Option<(u64, SystemTime)>,
}

/// The worker a request would start now.
pub fn worker_file() -> Result<WorkerFile, OcctError> {
    Ok(WorkerFile::at(worker_path()?))
}

impl WorkerFile {
    pub(super) fn at(path: PathBuf) -> WorkerFile {
        let on_disk = std::fs::metadata(&path).and_then(|m| Ok((m.len(), m.modified()?))).ok();
        WorkerFile { path, on_disk }
    }
}

/// Where the worker binary lives.
///
/// Beside the current executable in a real install; `PARCAD_OCCT_WORKER`
/// overrides for tests and unusual layouts.
///
/// Two names are tried, and the second one is the whole reason this function is
/// longer than a line. A Tauri `externalBin` is declared under a plain name and
/// the file on disk must carry the target triple —
/// `parcad-occt-worker-aarch64-apple-darwin` — so it is not obvious which name
/// ends up installed. Measured, Tauri 2.11 on macOS strips the suffix again and
/// writes `Contents/MacOS/parcad-occt-worker`, which is why the bare name is
/// first and why a bundle built today never reaches the second candidate. That
/// is bundler behaviour, not a contract: it differs by target and has changed
/// between versions, and getting it wrong ships an app with no kernel at all.
///
/// Resolution learns both names rather than the build installing both, because
/// the second copy would be 26 MB of geometry kernel whose only job is to be
/// found — a thing that can go missing, go stale, or double the bundle. `TRIPLE`
/// comes from `build.rs`, so the suffix looked for is the one this binary was
/// actually built for rather than a string assembled at runtime.
fn worker_path() -> Result<PathBuf, OcctError> {
    const TRIPLE: &str = env!("PARCAD_TARGET_TRIPLE");

    if let Ok(p) = std::env::var("PARCAD_OCCT_WORKER") {
        return Ok(PathBuf::from(p));
    }
    let exe = std::env::current_exe()
        .map_err(|e| OcctError::Host(format!("cannot locate the running executable: {e}")))?;
    let dir = exe
        .parent()
        .ok_or_else(|| OcctError::Host("the running executable has no directory".into()))?;

    let exe_suffix = std::env::consts::EXE_SUFFIX;
    let names = [format!("{WORKER}{exe_suffix}"), format!("{WORKER}-{TRIPLE}{exe_suffix}")];
    if let Some(found) = names.iter().map(|n| dir.join(n)).find(|p| p.exists()) {
        return Ok(found);
    }

    // Which fix to name depends on where the application is running from: a
    // developer needs the worker built, a packaged app needs it bundled, and
    // the two are different commands. `Contents/MacOS` is the only reliable
    // signal on macOS — the bundle is the directory layout, not a flag.
    let bundled = dir.ends_with("Contents/MacOS");
    Err(OcctError::Host(if bundled {
        format!(
            "this build of parcad shipped without its geometry kernel: no {WORKER} \
             beside {}. The bundle should carry one as a Tauri sidecar — rebuild it \
             with `tools/build-worker.sh --release && (cd app && bun run tauri build)`, which \
             stages the worker into app/src-tauri/binaries/ for the `externalBin` \
             entry in tauri.conf.json. To run this copy meanwhile, point \
             PARCAD_OCCT_WORKER at a worker binary.",
            exe.display()
        )
    } else {
        format!(
            "cannot find {WORKER} next to {}; \
             build it with `tools/build-worker.sh` \
             and point PARCAD_OCCT_WORKER at it if it lands elsewhere",
            exe.display()
        )
    }))
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{tests::WORKER_ENV, Worker};
    use super::WorkerFile;
    use std::io::Write;

    /// The caller's next build belongs to the kernel on disk, not to a process of the one it replaced.
    #[test]
    fn a_worker_whose_file_was_replaced_is_not_used_again() {
        let _env = WORKER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let path = std::env::temp_dir().join(format!("parcad-replaced-worker-{}", std::process::id()));
        let newer = path.with_extension("newer");
        std::fs::copy("/bin/cat", &path).unwrap();
        std::fs::copy("/bin/cat", &newer).unwrap();
        std::fs::OpenOptions::new().append(true).open(&newer).unwrap().write_all(b"\n").unwrap();
        let before = WorkerFile::at(path.clone());
        Worker::spawn(&before).unwrap().release();
        // As an installer does it: Linux refuses to write into a file that is running.
        std::fs::rename(&newer, &path).unwrap();
        let after = WorkerFile::at(path.clone());
        assert_ne!(before, after);
        assert!(Worker::take(&after, None).is_none());
        assert!(Worker::take(&before, None).is_none(), "and it was stopped rather than kept for nobody");
        let _ = std::fs::remove_file(&path);
    }
}
