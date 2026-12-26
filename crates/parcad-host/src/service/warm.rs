//! A worker given the part a window opened from disk, while the user looks at it.

use parcad_core::graph::Doc;

/// Build `doc` on a worker in the background: read back from disk, a part is
/// held by none, and its first edit would build all of it. One at a time, and
/// what it answers is dropped; a part it cannot build is refused when asked for.
#[cfg(not(target_os = "emscripten"))]
pub(super) fn a_worker_with(doc: &Doc) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WARMING: AtomicBool = AtomicBool::new(false);
    if WARMING.swap(true, Ordering::AcqRel) {
        return;
    }
    let doc = doc.clone();
    let opts = parcad_occt::Options {
        drawing: true,
        omit_mesh: true,
        pairs: parcad_occt::Pairs::Held,
        ..super::pair_options(&doc)
    };
    let started = std::thread::Builder::new().name("parcad-warm-worker".into()).spawn(move || {
        let _ = parcad_occt::evaluate(&doc, &opts);
        WARMING.store(false, Ordering::Release);
    });
    if started.is_err() {
        WARMING.store(false, Ordering::Release);
    }
}

#[cfg(target_os = "emscripten")]
pub(super) fn a_worker_with(_doc: &Doc) {}
