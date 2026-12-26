//! The one background thread that writes entries, in order, newest snapshot only.

use super::entry::write_entry;
use super::CachedBuild;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, LazyLock, Mutex};

static WRITER_STARTED: AtomicBool = AtomicBool::new(false);

/// Wait until every queued write has finished.
pub(super) fn flush() {
    if !WRITER_STARTED.load(Ordering::Acquire) {
        return;
    }
    WRITER.flush();
}

pub(super) struct WriteJob {
    pub dir: PathBuf,
    pub hash: String,
    pub build: CachedBuild,
    pub max_bytes: u64,
    pub max_files: usize,
}

struct WriterState {
    queue: VecDeque<WriteJob>,
    in_flight: bool,
}

struct Writer {
    state: Mutex<WriterState>,
    cvar: Condvar,
}

static WRITER: LazyLock<Writer> = LazyLock::new(|| {
    WRITER_STARTED.store(true, Ordering::Release);
    Writer {
        state: Mutex::new(WriterState { queue: VecDeque::new(), in_flight: false }),
        cvar: Condvar::new(),
    }
});

static WORKER_SPAWNED: std::sync::Once = std::sync::Once::new();

pub(super) fn enqueue(job: WriteJob) {
    let writer = &*WRITER;
    WORKER_SPAWNED.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("parcad-build-cache".to_string())
            .spawn(worker_loop);
    });
    let mut state = writer.state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = state
        .queue
        .iter_mut()
        .find(|q| q.dir == job.dir && q.hash == job.hash)
    {
        *existing = job;
    } else {
        state.queue.push_back(job);
    }
    writer.cvar.notify_all();
}

fn worker_loop() {
    let writer = &*WRITER;
    loop {
        let job = {
            let mut state = writer.state.lock().unwrap_or_else(|e| e.into_inner());
            while state.queue.is_empty() {
                state = writer.cvar.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            let job = state.queue.pop_front().expect("queue is non-empty");
            state.in_flight = true;
            job
        };
        let _ = write_entry(
            &job.dir,
            &job.hash,
            &job.build,
            job.max_bytes,
            job.max_files,
        );
        let mut state = writer.state.lock().unwrap_or_else(|e| e.into_inner());
        state.in_flight = false;
        writer.cvar.notify_all();
    }
}

impl Writer {
    fn flush(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while !state.queue.is_empty() || state.in_flight {
            state = self.cvar.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }
}
