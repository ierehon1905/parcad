//! Another server on the same storage: a spare that stands in when this one cannot be reached, and this one after it.
//!
//! An account is asked after before each request of its own, so whoever answers next has what the other
//! one saved. What belongs to nobody's request, a link to a shared part, follows within two minutes.

use super::{blocking, silent, Bucket, Place, Unkept};
use crate::tenant::{Mode, Tenant};
use futures_util::TryStreamExt;
use object_store::{GetOptions, ObjectStoreExt};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long an answer about an account holds: a window asks for many things at once.
const HOLDS: Duration = Duration::from_secs(2);
/// How long a request waits to hear whether its account changed elsewhere.
const PATIENCE: Duration = Duration::from_secs(3);
/// Where each server says that it has changed something.
const CHANGED: &str = "server/changed";

/// When each account was last asked after; one request asks and those beside it wait for its answer.
pub(super) type Asked = std::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<Option<Instant>>>>>;

/// What each of the others last said, by the version of its word.
pub(super) type Said = BTreeMap<String, String>;

/// Have the account as storage has it before `tenant`'s request runs.
pub async fn caught_up(tenant: &Tenant) {
    if let Some(bucket) = tenant.bucket.as_ref().filter(|_| tenant.mode == Mode::Hosted && !tenant.id.is_visitor()) {
        bucket.catch_up(&bucket.account(&tenant.id)).await;
    }
}

/// Send what `tenant`'s account has now, which nobody waits for and another server may be asked for in the next second.
pub fn send_soon(tenant: &Tenant) {
    let Some(bucket) = tenant.bucket.clone().filter(|_| tenant.mode == Mode::Hosted && !tenant.id.is_visitor()) else { return };
    let place = bucket.account(&tenant.id);
    // What does not get there now goes with the minute's look over everything.
    tokio::spawn(async move { bucket.keep(&place, super::keep::What::Everything).await });
}

impl Bucket {
    pub(super) async fn catch_up(self: &Arc<Self>, place: &Place) {
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner()).entry(place.name.clone()).or_default().clone();
        let mut asked = asked.lock().await;
        // While storage is silent here, what this disk has is the best there is.
        if asked.is_some_and(|at| at.elapsed() < HOLDS) || self.failing() {
            return;
        }
        match tokio::time::timeout(PATIENCE, self.is_behind(place)).await {
            Ok(Ok(false)) => {}
            Ok(Ok(true)) => match self.arrive(place).await {
                Ok(_) => {}
                Err(e) => eprintln!("parcad: {} was changed by another server and did not come: {e}", place.name),
            },
            Ok(Err(e)) => eprintln!("parcad: whether {} changed elsewhere is not known: {e}", place.name),
            Err(_) => eprintln!("parcad: whether {} changed elsewhere is not known: no answer in {} s", place.name, PATIENCE.as_secs()),
        }
        *asked = Some(Instant::now());
    }

    /// Whether storage has another head of `place` than the one known here.
    async fn is_behind(&self, place: &Place) -> Result<bool, Unkept> {
        let read = place.clone();
        let version = blocking(move || Ok(read.read_notes().version)).await?;
        let known = version.is_some();
        match self.store.get_opts(&place.head(), GetOptions { if_none_match: version, head: !known, ..Default::default() }).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotModified { .. }) => Ok(false),
            // Deleted by the server a spare stands in for.
            Err(object_store::Error::NotFound { .. }) => Ok(known && self.is_spare()),
            Err(e) => Err(silent(e)),
        }
    }

    /// Say that this server changed something, if it did, and bring what the others say they changed.
    pub(super) async fn hear_the_others(self: &Arc<Self>) -> Result<(), Unkept> {
        let own = self.own_word();
        if self.changed.swap(false, std::sync::atomic::Ordering::Relaxed) {
            if let Err(e) = self.store.put(&own, crate::limits::unix_now().to_string().into()).await {
                self.changed.store(true, std::sync::atomic::Ordering::Relaxed);
                return Err(silent(e));
            }
        }
        if self.others_say().await? != *self.others.lock().unwrap_or_else(|e| e.into_inner()) {
            let arrived = self.arrive_all().await?;
            eprintln!("parcad: another server changed accounts; {} came", arrived.fetched);
        }
        Ok(())
    }

    fn own_word(&self) -> object_store::path::Path {
        format!("{CHANGED}/{}", self.name).into()
    }

    pub(super) async fn others_say(&self) -> Result<Said, Unkept> {
        let own = self.own_word();
        let said: Vec<_> = self.store.list(Some(&CHANGED.into())).try_collect().await.map_err(silent)?;
        Ok(said.into_iter().filter(|word| word.location != own).map(|word| (word.location.to_string(), word.e_tag.unwrap_or_else(|| word.last_modified.to_string()))).collect())
    }
}
