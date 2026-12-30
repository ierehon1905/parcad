//! A saved part's changes, for whoever is waiting on one: the chat viewer
//! asks to be told when the part it drew is saved again, and is told the
//! moment the save lands, whichever tool or window made it.
//!
//! A wait is keyed by the account, the client connection it came through and
//! the project's folder: two spellings of one project meet, two accounts'
//! projects of one name never do, and a view open in one chat client is not
//! taken for one open in another, where the model asking cannot see it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use crate::tenant::{self, TenantId};

// The first two required, so that a chat which drops one is refused rather than taken to ask for something else.
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WatchRequest {
    pub project: String,
    // The `version` the viewer drew.
    pub after: String,
    // The `sharing` of the last answer: where it is something else by now, this one comes at once.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub known: Option<serde_json::Value>,
}

/// How long one wait is held before it answers "unchanged" and is asked again:
/// under the time a chat client gives a tool call it relays from a page.
/// Short, too: a view that closes without a word is still counted as watching until its wait ends.
pub const WAIT: Duration = Duration::from_secs(12);

/// Waits one account may hold at once: a viewer per open chat, with room to spare.
const MOST_WAITS_PER_ACCOUNT: usize = 16;

type Key = (TenantId, String, PathBuf);

#[derive(Default)]
struct Watch {
    saved: tokio::sync::Notify,
    waiting: AtomicUsize,
}

static WATCHES: LazyLock<Mutex<HashMap<Key, Arc<Watch>>>> = LazyLock::new(Default::default);
/// When each project was last waited on: a viewer that has just been woken asks again a moment later, and is still watching in between.
static SEEN: LazyLock<Mutex<HashMap<Key, std::time::Instant>>> = LazyLock::new(Default::default);
/// How long after its last wait a project still counts as watched.
const STILL_WATCHING: Duration = Duration::from_secs(4);

fn key(path: &str, connection: &str) -> Option<Key> {
    Some((tenant::current().id.clone(), connection.to_string(), crate::projects::root_of(path)?))
}

/// A project was written, or its link changed: wake every wait on it, through whichever connection.
pub fn saved(path: &str) {
    let Some((owner, _, root)) = key(path, "") else { return };
    for ((tenant, _, folder), watch) in WATCHES.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        if *tenant == owner && *folder == root {
            watch.saved.notify_waiters();
        }
    }
}

/// Whether a chat viewer is waiting on this project now, so a reply can say the change is already on its way to it.
pub fn watched(path: &str, connection: &str) -> bool {
    let Some(key) = key(path, connection) else { return false };
    let waiting = WATCHES.lock().unwrap_or_else(|e| e.into_inner()).get(&key).is_some_and(|watch| watch.waiting.load(Ordering::Relaxed) > 0);
    waiting || SEEN.lock().unwrap_or_else(|e| e.into_inner()).get(&key).is_some_and(|at| at.elapsed() < STILL_WATCHING)
}

fn seen(key: &Key) {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.retain(|_, at| at.elapsed() < STILL_WATCHING);
    seen.insert(key.clone(), std::time::Instant::now());
}

/// Wait until the project's digest is no longer `drawn`, `otherwise` says that something else about it changed, or
/// `within` runs out. Gives the new digest, or `None` when the script is the one drawn.
pub async fn changed(path: &str, connection: &str, drawn: &str, otherwise: impl Fn() -> bool, within: Duration) -> Result<Option<String>, String> {
    let key = key(path, connection).ok_or_else(|| format!("{path:?} is not a saved project"))?;
    let watch = {
        let mut watches = WATCHES.lock().unwrap_or_else(|e| e.into_inner());
        let held: usize = watches.iter().filter(|((owner, _, _), _)| *owner == key.0).map(|(_, w)| w.waiting.load(Ordering::Relaxed)).sum();
        if held >= MOST_WAITS_PER_ACCOUNT {
            return Err(format!("{held} views are already waiting on this account's parts; close one"));
        }
        watches.entry(key.clone()).or_default().clone()
    };
    let mut waiting = Waiting::start(&key, watch.clone());
    let deadline = tokio::time::Instant::now() + within;
    loop {
        // Armed before the digest is read, so a save between the two still wakes this wait.
        let saved = watch.saved.notified();
        tokio::pin!(saved);
        saved.as_mut().enable();
        let now = crate::projects::digest(path)?;
        if now != drawn {
            waiting.answered = true;
            return Ok(Some(now));
        }
        if otherwise() || tokio::time::timeout_at(deadline, saved).await.is_err() {
            waiting.answered = true;
            return Ok(None);
        }
    }
}

/// One wait counted while it lasts, and its watch dropped with the last one.
/// A wait dropped before it answered was let go by the view, which is no longer
/// looking: it leaves no trace that it was.
struct Waiting {
    key: Key,
    watch: Arc<Watch>,
    answered: bool,
}

impl Waiting {
    fn start(key: &Key, watch: Arc<Watch>) -> Waiting {
        seen(key);
        watch.waiting.fetch_add(1, Ordering::Relaxed);
        Waiting { key: key.clone(), watch, answered: false }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if self.answered {
            seen(&self.key);
        } else {
            SEEN.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
        }
        if self.watch.waiting.fetch_sub(1, Ordering::Relaxed) == 1 {
            let mut watches = WATCHES.lock().unwrap_or_else(|e| e.into_inner());
            if self.watch.waiting.load(Ordering::Relaxed) == 0 {
                watches.remove(&self.key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test's own projects folder, as a tenant of its own.
    async fn in_own_folder<F: std::future::Future>(work: impl FnOnce() -> F) -> F::Output {
        let root = tenant::tests::fresh_root("part-watch");
        let out = tenant::scoped(tenant::tests::local_at(&root), work()).await;
        let _ = std::fs::remove_dir_all(&root);
        out
    }

    #[tokio::test]
    async fn a_wait_answers_the_moment_its_part_is_saved() {
        in_own_folder(|| async {
            crate::projects::create("watched", "return box(10, 10, 10);").unwrap();
            let drawn = crate::projects::digest("watched").unwrap();
            let started = std::time::Instant::now();
            let wait = changed("watched", "chat", &drawn, || false, Duration::from_secs(10));
            let save = async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                assert!(watched("watched", "chat"));
                assert!(!watched("watched", "another chat"));
                crate::projects::write("watched", "return box(20, 10, 10);").unwrap();
            };
            let (answer, ()) = tokio::join!(wait, save);
            assert!(answer.unwrap().is_some());
            assert!(started.elapsed() < Duration::from_secs(2), "answered after {:?}", started.elapsed());
            // Woken, it is about to ask again: still watched until a while passes with no wait.
            assert!(watched("watched", "chat"));
        })
        .await;
    }

    #[tokio::test]
    async fn a_wait_answers_when_what_else_the_page_knows_is_out_of_date() {
        in_own_folder(|| async {
            crate::projects::create("shared", "return box(10, 10, 10);").unwrap();
            let drawn = crate::projects::digest("shared").unwrap();
            let linked = std::sync::atomic::AtomicBool::new(false);
            let started = std::time::Instant::now();
            let wait = changed("shared", "chat", &drawn, || linked.load(Ordering::Relaxed), Duration::from_secs(10));
            let link = async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                linked.store(true, Ordering::Relaxed);
                saved("shared");
            };
            let (answer, ()) = tokio::join!(wait, link);
            assert_eq!(answer.unwrap(), None, "the script is the one drawn");
            assert!(started.elapsed() < Duration::from_secs(2), "answered after {:?}", started.elapsed());
        })
        .await;
    }

    #[tokio::test]
    async fn a_wait_the_view_lets_go_of_leaves_the_part_unwatched() {
        in_own_folder(|| async {
            crate::projects::create("left", "return box(10, 10, 10);").unwrap();
            let drawn = crate::projects::digest("left").unwrap();
            let gone = tokio::time::timeout(Duration::from_millis(100), changed("left", "chat", &drawn, || false, Duration::from_secs(10))).await;
            assert!(gone.is_err());
            assert!(!watched("left", "chat"));
        })
        .await;
    }

    #[tokio::test]
    async fn a_wait_on_an_unchanged_part_answers_unchanged_when_its_time_is_up() {
        in_own_folder(|| async {
            crate::projects::create("still", "return box(10, 10, 10);").unwrap();
            let drawn = crate::projects::digest("still").unwrap();
            assert_eq!(changed("still", "chat", &drawn, || false, Duration::from_millis(50)).await.unwrap(), None);
            assert_eq!(changed("still", "chat", "an older one", || false, Duration::from_secs(5)).await.unwrap(), Some(drawn));
        })
        .await;
    }
}
