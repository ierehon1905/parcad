//! What reopens an MCP session on another server than the one that began it.
//!
//! rmcp keeps a session in memory, so a new server knows none of the old one's and a client in the
//! middle of a chat was told its session is gone. What the client said of itself at `initialize` is
//! kept in its account's folder, and rmcp opens the session again from that. Another account naming
//! the same id finds nothing in its own folder. A visitor has no folder, and its session is not kept.

use crate::tenant::{self, Mode};
use rmcp::transport::streamable_http_server::session::{SessionState, SessionStore, SessionStoreError};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) const FOLDER: &str = ".sessions";
/// As long as the edge's access token (`edge/src/index.ts`): a client signs in again by then.
pub(crate) const LIFETIME: Duration = Duration::from_secs(7 * 86_400);

/// What a client says of itself is under 2 KB; a record is in no quota, so a longer one is not kept.
const LONGEST: usize = 16 * 1024;
/// An account's newest sessions kept, for the same reason.
const MOST: usize = 100;

pub(crate) struct KeptSessions;

/// The file of session `id` in the calling account's folder. The id is the client's word, so only
/// the characters of the ids rmcp makes may name a file.
fn file(id: &str) -> Option<PathBuf> {
    let tenant = tenant::current();
    let named = (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (named && tenant.mode == Mode::Hosted && !tenant.id.is_visitor()).then(|| tenant.root.join(FOLDER).join(format!("{id}.json")))
}

fn drop_oldest(folder: &Path) {
    let entries = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok);
    let mut kept: Vec<_> = entries.filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path()))).collect();
    kept.sort();
    for (_, oldest) in kept.iter().take(kept.len().saturating_sub(MOST)) {
        let _ = std::fs::remove_file(oldest);
    }
}

#[async_trait::async_trait]
impl SessionStore for KeptSessions {
    async fn load(&self, id: &str) -> Result<Option<SessionState>, SessionStoreError> {
        let Some(text) = file(id).and_then(|file| std::fs::read(file).ok()) else { return Ok(None) };
        Ok(serde_json::from_slice(&text).ok())
    }

    async fn store(&self, id: &str, state: &SessionState) -> Result<(), SessionStoreError> {
        let Some(file) = file(id) else { return Ok(()) };
        let said = serde_json::to_vec(state)?;
        if said.len() > LONGEST {
            return Ok(());
        }
        let folder = file.with_file_name("");
        std::fs::create_dir_all(&folder)?;
        let partial = file.with_extension("partial");
        std::fs::write(&partial, said)?;
        std::fs::rename(&partial, &file)?;
        drop_oldest(&folder);
        // The chat's next call may be answered by the spare.
        crate::bucket::send_soon(&tenant::current());
        Ok(())
    }

    async fn delete(&self, id: &str) -> Result<(), SessionStoreError> {
        if let Some(file) = file(id) {
            let _ = std::fs::remove_file(file);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tenant::tests::{fresh_root, hosted_at};

    fn said() -> SessionState {
        serde_json::from_str(r#"{"initialize_params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"c","version":"0"}}}"#).unwrap()
    }

    #[tokio::test]
    async fn a_session_is_found_by_its_own_account_until_it_ends() {
        let tenants = fresh_root("sessions");
        let (acme, bolt) = (hosted_at("acme", &tenants), hosted_at("bolt", &tenants));
        let id = "6f0e8a52-0b1c-4d35-9a51-0f7f6b7b1c11";
        tenant::scoped(acme.clone(), async { KeptSessions.store(id, &said()).await.unwrap() }).await;
        assert!(tenant::scoped(acme.clone(), KeptSessions.load(id)).await.unwrap().is_some());
        assert!(tenant::scoped(bolt.clone(), KeptSessions.load(id)).await.unwrap().is_none(), "another account's");
        tenant::scoped(bolt, KeptSessions.delete(id)).await.unwrap();
        assert!(tenant::scoped(acme.clone(), KeptSessions.load(id)).await.unwrap().is_some());
        assert_eq!(crate::storage::usage(&acme.root).files, 0, "not counted against the account");
        tenant::scoped(acme.clone(), KeptSessions.delete(id)).await.unwrap();
        assert!(tenant::scoped(acme, KeptSessions.load(id)).await.unwrap().is_none());
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[tokio::test]
    async fn an_account_cannot_fill_the_disk_with_sessions() {
        let tenants = fresh_root("sessions");
        tenant::scoped(hosted_at("acme", &tenants), async {
            for n in 0..MOST + 5 {
                KeptSessions.store(&format!("s-{n}"), &said()).await.unwrap();
            }
            assert!(KeptSessions.load(&format!("s-{}", MOST + 4)).await.unwrap().is_some(), "the newest is kept");
            let long = serde_json::to_string(&said()).unwrap().replace("\"c\"", &format!("\"{}\"", "c".repeat(LONGEST)));
            KeptSessions.store("long", &serde_json::from_str(&long).unwrap()).await.unwrap();
            assert!(KeptSessions.load("long").await.unwrap().is_none());
        })
        .await;
        assert_eq!(std::fs::read_dir(tenants.join("acme").join(FOLDER)).unwrap().count(), MOST);
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[tokio::test]
    async fn an_id_that_is_a_path_names_no_file() {
        let tenants = fresh_root("sessions");
        let acme = hosted_at("acme", &tenants);
        tenant::scoped(acme, async {
            for id in ["", "../tokens", "a/b", "a.b", &"a".repeat(65)] {
                assert!(file(id).is_none(), "{id:?}");
                KeptSessions.store(id, &said()).await.unwrap();
                assert!(KeptSessions.load(id).await.unwrap().is_none(), "{id:?}");
            }
        })
        .await;
        assert_eq!(std::fs::read_dir(tenants.join("acme")).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&tenants);
    }
}
