//! Work on several threads at once, and which of it may be.
//!
//! OpenCASCADE is safe on two threads only while no shape is reached from
//! both. [`Sets`] finds what has to stay together; [`side_by_side`] does the
//! rest at once. It knows nothing of what a job is, and a job may start more of
//! its own: `backend/ahead.rs` builds bodies, the heavy shapes inside them and
//! their drawings this way. Arithmetic that calls no kernel has
//! [`parcad_core::par`].

use crate::protocol::{on_thread, thread_waits};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A thread's stack: as much as the main thread has, for a graph walked by
/// recursion. A hosted worker's memory cap counts it whole, touched or not.
const STACK_BYTES: usize = 8 << 20;

/// Threads at work now, at every level together.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// How many threads the machine runs at once; one in a browser tab.
pub(crate) fn at_once() -> usize {
    if cfg!(target_family = "wasm") {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Room for some threads among those at work, given back when dropped.
pub(crate) struct Room(usize);

impl Room {
    /// Room for as many of `wanted` as are left: twice the cores in all, since
    /// a thread that has split its own work only waits.
    pub(crate) fn take(wanted: usize) -> Self {
        let most = 2 * at_once();
        let mut got = 0;
        let _ = RUNNING.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |running| {
            got = wanted.min(most.saturating_sub(running));
            Some(running + got)
        });
        Self(got)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        RUNNING.fetch_sub(self.0, Ordering::Relaxed);
    }
}

/// Do each of `jobs`, the last first, on as many threads as there is room for,
/// and return what they came to in no order. A thread takes the next job when
/// it is done with one, so many small jobs share a few threads. One job alone,
/// or any the system gives no thread for, is done on this thread.
pub(crate) fn side_by_side<T: Send, R: Send>(jobs: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let room = Room::take(if jobs.len() < 2 { 0 } else { at_once().min(jobs.len()) });
    let waiting = Mutex::new(jobs);
    let next = || waiting.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let work_through = || std::iter::from_fn(next).map(&work).collect::<Vec<_>>();
    std::thread::scope(|scope| {
        let start = |_| std::thread::Builder::new().stack_size(STACK_BYTES).spawn_scoped(scope, || on_thread(work_through)).ok();
        // The system may refuse a thread; those that started do the work of the rest.
        let threads: Vec<_> = (0..room.0).map_while(start).collect();
        if threads.is_empty() {
            return work_through();
        }
        thread_waits();
        threads.into_iter().flat_map(|thread| thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    })
}

/// Which jobs to do one at a time, each split over every core, and which side
/// by side after them, by their places among `weights`. A job heavier than a
/// core's share of them all would end long after the rest, and fewer jobs than
/// cores would leave some idle: those are done alone.
pub(crate) fn alone_and_beside(weights: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let cores = at_once();
    let whole: usize = weights.iter().sum();
    let (alone, beside): (Vec<_>, Vec<_>) = (0..weights.len()).partition(|&at| weights[at] * cores > whole);
    if beside.len() < cores.max(2) {
        return ((0..weights.len()).collect(), Vec::new());
    }
    (alone, beside)
}

/// Which of some things belong together, each set named by its first.
pub(crate) struct Sets(Vec<usize>);

impl Sets {
    /// `len` things, each on its own.
    pub(crate) fn of(len: usize) -> Self {
        Self((0..len).collect())
    }

    pub(crate) fn root_of(&self, mut at: usize) -> usize {
        while self.0[at] != at {
            at = self.0[at];
        }
        at
    }

    pub(crate) fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root_of(a), self.root_of(b));
        self.0[a.max(b)] = a.min(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_job_is_done_once_and_a_job_may_start_its_own() {
        let mut done = side_by_side((0..40).collect(), |job: usize| side_by_side((0..3).collect(), |part: usize| 3 * job + part)).concat();
        done.sort();
        assert_eq!(done, (0..120).collect::<Vec<_>>());
    }

    #[test]
    fn what_shares_anything_is_one_set() {
        let mut sets = Sets::of(5);
        sets.join(4, 1);
        sets.join(1, 3);
        assert_eq!((0..5).map(|at| sets.root_of(at)).collect::<Vec<_>>(), [0, 1, 2, 1, 1]);
    }
}
