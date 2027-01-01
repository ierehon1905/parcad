//! Who may come in, as the server a spare stands in for has it: kept in storage, so that a token or an
//! account taken away there is refused by the spare too.

use super::{silent, Bucket, Unkept};
use crate::tenant::TenantId;
use object_store::ObjectStoreExt;
use serde::{Deserialize, Serialize};

const AT: &str = "server/doors";

/// The text of the tokens file, which holds hashes, and the accounts refused however they arrive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doors {
    pub tokens: String,
    pub revoked: Vec<String>,
}

impl Doors {
    pub fn new(tokens: String, revoked: &[TenantId]) -> Doors {
        Doors { tokens, revoked: revoked.iter().map(|id| id.as_str().to_string()).collect() }
    }
}

impl Bucket {
    /// What this server opens to: the keeper puts it in storage, or on a spare watches it for changes.
    pub fn opens_to(&self, doors: Doors) {
        *self.doors.lock().unwrap_or_else(|e| e.into_inner()) = Some(doors);
    }

    /// What the server this one stands in for opens to.
    pub async fn doors(&self) -> Result<Doors, String> {
        let there = self.doors_there().await.map_err(|e| e.to_string())?;
        there.ok_or_else(|| "storage does not say who may come in: the server this one stands in for writes that when it starts, from 0.0.95 on".to_string())
    }

    async fn doors_there(&self) -> Result<Option<Doors>, Unkept> {
        let got = match self.store.get(&AT.into()).await {
            Ok(got) => got,
            Err(object_store::Error::NotFound { .. }) => return Ok(None),
            Err(e) => return Err(silent(e)),
        };
        let bytes = got.bytes().await.map_err(silent)?;
        let text = self.seal.open(AT, &bytes).map_err(Unkept::Broken)?;
        serde_json::from_slice(&text).map(Some).map_err(|e| Unkept::Broken(format!("{AT} in storage does not read: {e}")))
    }

    pub(super) async fn mind_the_doors(&self) -> Result<(), Unkept> {
        let Some(ours) = self.doors.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return Ok(()) };
        if self.doors_there().await?.as_ref() == Some(&ours) {
            return Ok(());
        }
        if self.is_spare() {
            eprintln!("parcad: who may come in has changed; this spare stops, and the next one starts with that");
            self.doors_moved.notify_one();
            return Ok(());
        }
        let text = serde_json::to_vec(&ours).map_err(|e| Unkept::Broken(e.to_string()))?;
        let closed = self.seal.close(AT, &text).map_err(Unkept::Broken)?;
        self.store.put(&AT.into(), closed.into()).await.map(|_| ()).map_err(silent)
    }

    /// Ends once this spare opens to somebody it should not, or not to somebody it should.
    pub async fn doors_moved(&self) {
        self.doors_moved.notified().await;
    }
}
