//! Noticing an account that asks for the same thing over and over, for the totals an alert is read from.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// When each call was first asked for, and how often since.
#[derive(Default)]
pub struct Loops(Mutex<HashMap<[u8; 32], (Instant, u32)>>);

/// How long the same call is counted for, by [`loop_after`].
const LOOP_WINDOW: Duration = Duration::from_secs(600);
/// Different calls counted at once for an account, more than its rates let one make in the window.
const SPELLS_KEPT: usize = 1_000;

/// What makes two calls the same call.
pub(super) fn fingerprint(tool: &str, arguments: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    let mut hash = sha2::Sha256::new();
    hash.update(tool.as_bytes());
    hash.update([0]);
    hash.update(arguments);
    hash.finalize().into()
}

/// How often one call may be made in [`LOOP_WINDOW`] before it is taken for a loop. The most of 18 to 26
/// December 2026 for a page's build was 153 in a day, everyone's together; a card asking in circles made 190 in 10 minutes.
/// A page's wait is answered every 12 s, and an account may have 16 at once (`part_watch`): 800 in the window is no fault.
fn loop_after(tool: &str) -> u32 {
    if tool == "watch_part" {
        1_000
    } else {
        60
    }
}

impl Loops {
    /// Whether `tool` with these arguments has just been asked for so often that something is asking in circles: said
    /// once in each [`LOOP_WINDOW`] it goes on. Refuses nothing, and counts what `limits.repeats` leaves alone.
    pub fn goes_round(&self, tool: &str, arguments: &[u8], now: Instant) -> bool {
        let mut spells = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if spells.len() >= SPELLS_KEPT {
            spells.retain(|_, (began, _)| now.duration_since(*began) < LOOP_WINDOW);
            if spells.len() >= SPELLS_KEPT {
                spells.clear();
            }
        }
        let (began, times) = spells.entry(fingerprint(tool, arguments)).or_insert((now, 0));
        if now.duration_since(*began) >= LOOP_WINDOW {
            (*began, *times) = (now, 0);
        }
        *times += 1;
        *times == loop_after(tool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same call often enough is said to go in circles, once for each window it does, whether or not the guard
    /// on repeats counts it: a card that asked for its part 1,700 times was one it leaves alone.
    #[test]
    fn a_call_made_in_circles_is_noticed_once_a_window() {
        let loops = Loops::default();
        let start = Instant::now();
        let noticed = |tool: &str, arguments: &[u8], times: u32, at: Instant| (0..times).filter(|_| loops.goes_round(tool, arguments, at)).count();
        assert_eq!(noticed("view_part", b"bracket", 59, start), 0);
        assert_eq!(noticed("view_part", b"clevis", 59, start), 0, "other arguments are another call");
        assert_eq!(noticed("view_part", b"bracket", 200, start), 1);
        assert_eq!(noticed("view_part", b"bracket", 59, start + LOOP_WINDOW), 0, "a new window counts from nothing");
        assert_eq!(noticed("view_part", b"bracket", 200, start + LOOP_WINDOW), 1, "and says again that it goes on");
        assert_eq!(noticed("watch_part", b"bracket", 800, start), 0, "sixteen cards waiting on one part, each answered every 12 s");
        assert_eq!(noticed("watch_part", b"bracket", 200, start), 1);
        for n in 0..3 * SPELLS_KEPT {
            loops.goes_round("evaluate_part", &n.to_le_bytes(), start);
        }
        assert!(loops.0.lock().unwrap().len() <= SPELLS_KEPT, "calls that never repeat do not pile up");
    }
}
