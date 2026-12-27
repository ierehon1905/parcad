//! What a worker says on stderr: what it is doing, before it does it, and what it has ready.

/// Marker the worker prints to stderr before each risky step.
///
/// When OCCT takes the process down there is no error value to return, so the
/// last breadcrumb is the only evidence of what it was doing. Turning "the
/// kernel died" into "the kernel died filleting node 3 at radius 6" is the
/// difference between an agent that can recover and one that is stuck.
pub const BREADCRUMB: &str = "@stage ";

/// Marker of a breadcrumb from one of several threads building at once,
/// followed by the thread's number and what it is doing, or by the number
/// alone once it is done.
pub const THREAD_BREADCRUMB: &str = "@thread ";

/// Marker of something found on the way, not begun: read with the breadcrumbs, and never what a stopped worker is
/// said to have been on.
pub const NOTE: &str = "@note ";

/// What a serving worker prints to stderr, followed by the reply path, once
/// the reply is on disk. The host reads stderr anyway, for breadcrumbs, and
/// stdout is OCCT's.
pub const REPLY: &str = "@reply ";

/// What a serving worker prints to stderr before each `@reply`, followed by
/// the kilobytes it still holds now the request is answered (`resident`), so
/// the host can decide whether to keep it without a syscall of its own.
pub const RESIDENT: &str = "@resident ";

/// Marker of a body drawn before the part is whole, followed by the file it is in ([`super::Request::drawn_to`]).
pub const DRAWN: &str = "@drawn ";

thread_local! {
    static THREAD: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Run `work` with this thread's breadcrumbs told apart from the other threads'.
pub fn on_thread<T>(work: impl FnOnce() -> T) -> T {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    THREAD.set(Some(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let out = work();
    thread_waits();
    THREAD.set(None);
    out
}

/// Say that this thread has nothing of its own under way, done or waiting for others.
pub fn thread_waits() {
    if let Some(number) = THREAD.get() {
        eprintln!("{THREAD_BREADCRUMB}{number}");
    }
}

/// Say what was measured or decided. The breadcrumb before it still names the work under way.
pub fn note(found: &str) {
    eprintln!("{NOTE}{found}");
}

/// Say what is about to be done. A stage names its node, or opens with a phase `stopped.rs` counts.
pub fn breadcrumb(stage: &str) {
    match THREAD.get() {
        Some(number) => eprintln!("{THREAD_BREADCRUMB}{number} {stage}"),
        None => eprintln!("{BREADCRUMB}{stage}"),
    }
}
