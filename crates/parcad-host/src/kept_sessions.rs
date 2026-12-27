//! What reopens an MCP session on another server than the one that began it.
//!
//! rmcp keeps a session in memory, so a new server knows none of the old one's and a client in the
//! middle of a chat was told its session is gone. What the client said of itself at `initialize` is
//! kept in its account's folder, and rmcp opens the session again from that. Another account naming
//! the same id finds nothing in its own folder. A visitor has no folder, and its session is not kept.

use crate::tenant::{self, Mode};
use rmcp::transport::streamable_http_server::session::{SessionState, SessionStore, SessionStoreError};
use std::path::PathBuf;
use std::time::Duration;

pub(crate) const FOLDER: &str = ".sessions";
/// As long as the edge's access token (`edge/src/index.ts`): a client signs in again by then.
pub(crate) const LIFETIME: Duration = Duration::from_secs(7 * 86_400);

pub(crate) struct KeptSessions;

/// The file of session `id` in the calling account's folder. The id is the client's word, so only
/// the characters of the ids rmcp makes may name a file.
fn file(id: &str) -> Option<PathBuf> {
    let tenant = tenant::current();
    let named = (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (named && tenant.mode == Mode::Hosted && !tenant.id.is_visitor()).then(|| tenant.root.join(FOLDER).join(format!("{id}.json")))
}

#[async_trait::async_trait]
impl SessionStore for KeptSessions {
    async fn load(&self, id: &str) -> Result<Option<SessionState>, SessionStoreError> {
        let Some(text) = file(id).and_then(|file| std::fs::read(file).ok()) else { return Ok(None) };
        Ok(serde_json::from_slice(&text).ok())
    }

    async fn store(&self, id: &str, state: &SessionState) -> Result<(), SessionStoreError> {
        let Some(file) = file(id) else { return Ok(()) };
        std::fs::create_dir_all(file.with_file_name(""))?;
        let partial = file.with_extension("partial");
        std::fs::write(&partial, serde_json::to_vec(state)?)?;
        Ok(std::fs::rename(&partial, &file)?)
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
