//! One request to a kernel worker, and what comes of it.

use super::*;

/// Send one request to a kernel worker and return its raw reply.
///
/// The worker is taken from a small pool of warm ones, or started; a worker
/// that answers goes back to the pool, and one that dies or is stopped does
/// not. Every outcome still arrives as a value: the process boundary is
/// unchanged, only crossed less often.
///
/// A worker that dies while several threads build is asked again, one body at
/// a time, within the same deadline: whatever was wrong is then named by the
/// one operation that was running, and a fault of the threads' own is not the
/// part's to answer for.
pub(super) fn run_process(request: Request, opts: &Options) -> Result<Response, OcctError> {
    let deadline = std::time::Instant::now() + opts.timeout;
    let first = match send_and_wait(request, &Waiting { timeout: opts.timeout, on_drawn: opts.on_drawn.as_ref() }) {
        Ok(response) => return Ok(response),
        Err(unanswered) => unanswered,
    };
    let Some(request) = first.side_by_side else { return Err(first.error) };
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    match send_and_wait(Request { one_at_a_time: true, ..*request }, &Waiting { timeout: left, on_drawn: None }) {
        Ok(response) => Ok(response),
        Err(Unanswered { error: OcctError::TimedOut { .. }, .. }) => Err(first.error),
        Err(again) => Err(again.error),
    }
}

/// How a request is waited for.
pub(super) struct Waiting<'a> {
    pub timeout: Duration,
    pub on_drawn: Option<&'a OnDrawn>,
}

impl Waiting<'_> {
    /// Give a body of the request answered at `reply` to whoever asked for them, and remove its file.
    pub(super) fn pass_on(&self, reply: &std::path::Path, body: &std::path::Path) {
        // One of an earlier, abandoned request has another name, and nobody waiting.
        if body.file_stem() == reply.file_stem() {
            if let (Some(on_drawn), Ok(drawn)) = (self.on_drawn, std::fs::read(body)) {
                on_drawn(drawn);
            }
        }
        let _ = std::fs::remove_file(body);
    }
}

/// A request with no reply to it.
struct Unanswered {
    error: OcctError,
    /// The request, where the worker died with several threads building.
    side_by_side: Option<Box<Request>>,
}

impl From<OcctError> for Unanswered {
    fn from(error: OcctError) -> Self {
        Self { error, side_by_side: None }
    }
}

fn send_and_wait(mut request: Request, waiting: &Waiting) -> Result<Response, Unanswered> {
    let file = worker_file()?;
    let reply_path = std::env::temp_dir().join(format!(
        "parcad-occt-{}-{}.json",
        std::process::id(),
        REPLY_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let builds = request.doc.as_ref().filter(|_| !request.uncached).map(document_digest);
    request.drawn_to = waiting.on_drawn.map(|_| reply_path.clone());
    let framed = Frame { reply: reply_path.to_string_lossy().into_owned(), request, build: BuildId::this_build() };
    let frame = serde_json::to_vec(&framed).map_err(|e| OcctError::Host(format!("cannot encode the request: {e}")))?;

    // A pooled worker can have died since it was last used, and its stdin is
    // the first thing to notice. One fresh start covers that; a fresh worker
    // that will not take a request is the host's problem to report.
    let pooled = Worker::take(&file, builds).and_then(|mut worker| worker.send(&frame).is_ok().then_some(worker));
    let mut worker = match pooled {
        Some(worker) => worker,
        None => {
            let mut worker = Worker::spawn(&file)?;
            worker
                .send(&frame)
                .map_err(|e| OcctError::Host(format!("cannot send work to the kernel: {e}")))?;
            worker
        }
    };

    let raw = match worker.wait_for_reply(&reply_path, waiting) {
        Ok(raw) => raw,
        Err(error) => {
            let died = matches!(error, OcctError::Crashed { .. } | OcctError::OutOfMemory { .. });
            let side_by_side = (died && worker.died_side_by_side()).then(|| Box::new(framed.request));
            return Err(Unanswered { error, side_by_side });
        }
    };
    worker.holds = builds.or(worker.holds);
    worker.release();
    let _ = std::fs::remove_file(&reply_path);
    Ok(decode_reply(&raw)?)
}

static REPLY_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Which document a request builds, for sending it to the worker that built it last.
fn document_digest(doc: &Doc) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(doc).unwrap_or_default().hash(&mut hasher);
    hasher.finish()
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::tests::{shim, unit_cube, WORKER_ENV};
    use super::*;

    /// A shim that dies on two threads and answers when asked for one body at a time.
    #[test]
    fn a_death_side_by_side_is_asked_again_one_body_at_a_time() {
        let _env = WORKER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let shim = shim(
            "side-by-side",
            &format!(
                "read -r line\ncase \"$line\" in *one_at_a_time*) ;; *)\n\
                 echo '{THREAD_BREADCRUMB}0 union node 1' >&2\necho '{THREAD_BREADCRUMB}1 fillet node 2' >&2\nkill -SEGV $$ ;; esac\n\
                 reply=$(printf '%s' \"$line\" | sed -E 's/^\\{{\"reply\":\"([^\"]+)\".*/\\1/')\n\
                 printf '{{\"status\":\"error\",\"stage\":\"filleting\",\"message\":\"one body at a time\"}}' > \"$reply\"\n\
                 echo '{REPLY}'\"$reply\" >&2\n"
            ),
        );
        std::env::set_var("PARCAD_OCCT_WORKER", &shim);
        let outcome = evaluate(&unit_cube(), &Options::default());
        IDLE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        std::env::remove_var("PARCAD_OCCT_WORKER");
        let _ = std::fs::remove_file(&shim);
        let said = outcome.unwrap_err().to_string();
        assert!(said.contains("one body at a time"), "{said}");
    }

    /// A body announced before the reply reaches whoever asked, and leaves no file.
    #[test]
    fn a_body_drawn_early_is_passed_on_while_the_rest_is_built() {
        let _env = WORKER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let shim = shim(
            "drawn-early",
            &format!(
                "read -r line\nreply=$(printf '%s' \"$line\" | sed -E 's/^\\{{\"reply\":\"([^\"]+)\".*/\\1/')\n\
                 printf 'a body' > \"${{reply%.json}}.3\"\necho '{DRAWN}'\"${{reply%.json}}.3\" >&2\n\
                 printf '{{\"status\":\"error\",\"stage\":\"filleting\",\"message\":\"the rest\"}}' > \"$reply\"\n\
                 echo '{REPLY}'\"$reply\" >&2\n"
            ),
        );
        std::env::set_var("PARCAD_OCCT_WORKER", &shim);
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let kept = bodies.clone();
        let opts = Options { on_drawn: Some(Arc::new(move |body| kept.lock().unwrap().push(body))), ..Options::default() };
        let outcome = evaluate(&unit_cube(), &opts);
        IDLE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        std::env::remove_var("PARCAD_OCCT_WORKER");
        let _ = std::fs::remove_file(&shim);
        assert!(outcome.unwrap_err().to_string().contains("the rest"));
        assert_eq!(*bodies.lock().unwrap(), [b"a body".to_vec()]);
    }
}
