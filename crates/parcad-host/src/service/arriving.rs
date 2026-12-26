//! A part's bodies on their way to the window that asked for it, while the
//! rest of it is being built.
//!
//! The window names its request and asks for the bodies drawn so far under
//! that name until the part itself arrives. Nothing here is a measurement:
//! what is on screen once the build ends is the reply's own.

use bytes::Bytes;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// How long one [`next`] waits for a body before it answers with none.
const WAIT: Duration = Duration::from_secs(1);

/// The bodies of each build under way, by account and by the name its window gave it.
static UNDER_WAY: LazyLock<Mutex<HashMap<String, Vec<Bytes>>>> = LazyLock::new(Default::default);
static ANOTHER: Notify = Notify::const_new();

thread_local! {
    static NAMED: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn under_way<T>(work: impl FnOnce(&mut HashMap<String, Vec<Bytes>>) -> T) -> T {
    work(&mut UNDER_WAY.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Run `build` with the bodies it draws kept for [`next`] until it ends.
pub fn watched<T>(name: Option<String>, build: impl FnOnce() -> T) -> T {
    struct Forget(String);
    impl Drop for Forget {
        fn drop(&mut self) {
            NAMED.take();
            under_way(|builds| builds.remove(&self.0));
        }
    }
    let Some(name) = name else { return build() };
    let forget = Forget(crate::tenant::key(&name));
    under_way(|builds| builds.insert(forget.0.clone(), Vec::new()));
    NAMED.replace(Some(forget.0.clone()));
    build()
}

/// What the kernel is to do with each body it draws early, inside [`watched`].
pub(super) fn on_drawn() -> Option<parcad_occt::OnDrawn> {
    let named = NAMED.with_borrow(Clone::clone)?;
    Some(Arc::new(move |body| {
        under_way(|builds| {
            if let Some(bodies) = builds.get_mut(&named) {
                bodies.push(body.into());
            }
        });
        ANOTHER.notify_waiters();
    }))
}

/// The bodies drawn after the first `seen` of the build named `name`, each
/// behind its length as a u32: what is there now, or else the next one, or
/// nothing if none is drawn in [`WAIT`]. Shared with the build and not copied:
/// a hosted server does not count these askings.
pub async fn next(name: &str, seen: usize) -> Vec<Bytes> {
    let key = crate::tenant::key(name);
    let until = tokio::time::Instant::now() + WAIT;
    loop {
        let another = ANOTHER.notified();
        tokio::pin!(another);
        // Listening before looking, or a body drawn in between is not heard of.
        another.as_mut().enable();
        let drawn = under_way(|builds| {
            let bodies = builds.get(&key).map(Vec::as_slice).unwrap_or_default();
            let behind_its_length = |body: &Bytes| [Bytes::copy_from_slice(&(body.len() as u32).to_le_bytes()), body.clone()];
            bodies.iter().skip(seen).flat_map(behind_its_length).collect::<Vec<_>>()
        });
        if !drawn.is_empty() || tokio::time::timeout_at(until, another).await.is_err() {
            return drawn;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_body_is_handed_out_while_the_build_goes_on_and_forgotten_after_it() {
        let (drawn, build) = std::sync::mpsc::channel::<Vec<u8>>();
        let building = tokio::task::spawn_blocking(move || {
            watched(Some("window-1".into()), || {
                let pass_on = on_drawn().expect("a named build is watched");
                build.iter().for_each(|body| pass_on(body));
            });
            assert!(on_drawn().is_none(), "the next build on this thread is nobody's");
        });
        assert!(next("window-1", 0).await.is_empty(), "nothing is drawn yet");

        drawn.send(b"lid!".to_vec()).unwrap();
        assert_eq!(next("window-1", 0).await.concat(), *b"\x04\0\0\0lid!");
        let waiting = tokio::spawn(next("window-1", 1));
        drawn.send(b"base".to_vec()).unwrap();
        assert_eq!(waiting.await.unwrap().concat(), *b"\x04\0\0\0base");
        assert!(next("window-2", 0).await.is_empty(), "another window's name");

        drop(drawn);
        building.await.unwrap();
        assert!(next("window-1", 0).await.is_empty());
        assert!(under_way(|builds| builds.is_empty()));
    }
}
