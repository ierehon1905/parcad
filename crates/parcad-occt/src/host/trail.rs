//! What a worker last said it was doing, which is all there is to go by when
//! it dies or is stopped.

use std::collections::BTreeMap;
use std::time::Instant;

pub(super) struct Trail {
    latest: String,
    /// What each thread building side by side is on, and since when.
    threads: BTreeMap<usize, (String, Instant)>,
}

impl Trail {
    pub(super) fn new() -> Self {
        Self { latest: "starting up".into(), threads: BTreeMap::new() }
    }

    pub(super) fn stage(&mut self, stage: &str) {
        self.latest = stage.to_owned();
    }

    /// A thread's breadcrumb: its number and its stage, or its number alone once it is done.
    pub(super) fn thread(&mut self, said: &str) {
        let (number, stage) = said.split_once(' ').unwrap_or((said, ""));
        let Ok(number) = number.trim().parse::<usize>() else { return };
        if stage.is_empty() {
            self.threads.remove(&number);
        } else {
            self.threads.insert(number, (stage.to_owned(), Instant::now()));
        }
    }

    /// Whether several threads were building when this was last said: a death
    /// then is any one of theirs.
    pub(super) fn is_side_by_side(&self) -> bool {
        !self.threads.is_empty()
    }

    /// The operation to name: of several at once, the one longest at it.
    pub(super) fn last(&self) -> String {
        self.threads.values().min_by_key(|(_, since)| *since).map_or(&self.latest, |(stage, _)| stage).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thread_longest_at_its_operation_is_the_one_named() {
        let mut trail = Trail::new();
        trail.stage("lowering the graph");
        trail.thread("0 union node 4");
        trail.thread("1 fillet node 9");
        trail.thread("0 body lid (node 7)");
        assert!(trail.is_side_by_side());
        assert_eq!(trail.last(), "fillet node 9");
        trail.thread("1");
        trail.thread("0");
        assert!(!trail.is_side_by_side());
        assert_eq!(trail.last(), "lowering the graph");
    }
}
