//! What a sweep keeps between calls, and under which key.

use crate::service;
use parcad_evaluation::SizedHole;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// What is kept between calls, by a part's graph, newest first. Every account
/// on a host shares it, so it is bounded by what it weighs as well as by count:
/// a large assembly's faces are a megabyte a variant.
pub(super) struct Kept<T>(VecDeque<(String, Arc<T>, usize)>);

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Kept(VecDeque::new())
    }
}

const KEPT: usize = 128;
const KEPT_BYTES: usize = 64 << 20;

impl<T> Kept<T> {
    pub(super) fn get(&mut self, key: &str) -> Option<Arc<T>> {
        self.find(|k| k == key)
    }

    pub(super) fn find(&mut self, is: impl Fn(&str) -> bool) -> Option<Arc<T>> {
        let at = self.0.iter().position(|(k, _, _)| is(k))?;
        let found = self.0.remove(at)?;
        let value = found.1.clone();
        self.0.push_front(found);
        Some(value)
    }

    /// The newest stays whatever it weighs: the call that made it reads it next.
    pub(super) fn put(&mut self, key: String, value: Arc<T>, bytes: usize) {
        self.0.retain(|(k, _, _)| *k != key);
        self.0.push_front((key, value, bytes));
        self.0.truncate(KEPT);
        while self.0.len() > 1 && self.0.iter().map(|(_, _, bytes)| bytes).sum::<usize>() > KEPT_BYTES {
            self.0.pop_back();
        }
    }
}

pub(super) fn held<T>(kept: &Mutex<Kept<T>>) -> std::sync::MutexGuard<'_, Kept<T>> {
    kept.lock().unwrap_or_else(|e| e.into_inner())
}

/// A graph's key, and the holes the script's helpers sized in it: `openings`
/// reads those, and a hole drawn by a helper or by hand is one graph.
pub(super) fn judged_key(graph: &str, sized: &[SizedHole]) -> String {
    if sized.is_empty() {
        return graph.to_string();
    }
    format!("{graph} {}", service::script_sha256(&serde_json::to_string(sized).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_kept_is_bounded_by_weight_and_the_newest_stays() {
        let mut kept = Kept::default();
        for i in 0..4 {
            kept.put(format!("part {i}"), Arc::new(i), KEPT_BYTES / 3);
        }
        assert!(kept.get("part 0").is_none() && kept.get("part 1").is_some() && kept.get("part 3").is_some());
        kept.put("a very large one".into(), Arc::new(9), KEPT_BYTES * 2);
        assert_eq!((kept.0.len(), kept.get("a very large one").map(|v| *v)), (1, Some(9)));
    }

    /// A 5.5 mm hole drawn by hand and by a helper are one graph, and only the first is unread.
    #[test]
    fn verdicts_are_kept_with_the_holes_a_helper_sized() {
        let helper: SizedHole = serde_json::from_value(json!({
            "hole": "M5 normal", "nominal_mm": 5.5, "standard": "ISO 273", "drawn_mm": 5.5, "from": "uncalibrated", "nodes": [1]
        }))
        .unwrap();
        let by_helper = judged_key("graph", &[helper]);
        assert_eq!(judged_key("graph", &[]), "graph");
        assert!(by_helper != "graph" && by_helper.starts_with("graph"), "one shape, so `drawn` finds it: {by_helper}");
    }
}
