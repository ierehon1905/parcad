//! Sending: a folder's new contents, then the head that names them.

use super::folder::{self, Difference};
use super::{blocking, silent, Bucket, Head, Notes, Place, Unkept, PATIENCE};
use object_store::{ObjectStoreExt, PutMode, PutOptions, UpdateVersion};
use std::sync::Arc;
use std::time::Duration;

/// How often everything is looked over for what no save has sent.
const EVERY: Duration = Duration::from_secs(60);
/// The same while storage is failing, and how soon after it began to.
const FAILING_EVERY: Duration = Duration::from_secs(5);
/// How long a server told to stop goes on sending.
const LAST: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    /// Only if there is something a person would miss.
    Saves,
    Everything,
}

impl Bucket {
    /// Bring storage up to what the folder holds. Whether anything was sent.
    pub(super) async fn keep(self: &Arc<Self>, place: &Place, what: What) -> Result<bool, Unkept> {
        for _ in 0..3 {
            if let Some(sent) = self.keep_once(place, what).await? {
                return Ok(sent);
            }
            // Storage has another head than the one known here: another server's, or none where one was.
            if self.arrive(place).await? == super::arrive::Came::Fetched {
                return Err(Unkept::Elsewhere);
            }
        }
        Err(Unkept::Silent(format!("{} changed in storage at every try", place.name)))
    }

    /// `None` where storage has another head than the one known here.
    async fn keep_once(self: &Arc<Self>, place: &Place, what: What) -> Result<Option<bool>, Unkept> {
        let _turn = self.turn(place).await?;
        let read = place.clone();
        let mut notes = blocking(move || Ok(read.read_notes())).await?;
        if notes.begun.is_some() && !self.heard_of(place, &mut notes).await? {
            return Ok(None);
        }
        let (bucket, at, before) = (self.clone(), place.clone(), notes.clone());
        let now = blocking(move || {
            if !at.folder.is_dir() {
                return Ok(None);
            }
            // Whoever changes a file in several steps holds the folder meanwhile.
            let _held = crate::folder_lock::hold(&at.folder);
            folder::difference(&at.folder, &at.name, &bucket.seal, &before.head.files, &before.head.folders, &before.known).map(Some).map_err(Unkept::Broken)
        })
        .await?;
        // A folder that is not there was not emptied by its owner: `parcad bucket delete` is how an account goes.
        let Some(now) = now else { return Ok(Some(false)) };
        let wanted = match what {
            What::Saves => now.weighty,
            What::Everything => now.any || notes.version.is_none(),
        };
        if !wanted {
            // Read again, found the same, and settled by now: not to be read a third time.
            if what == What::Everything && now.known != notes.known {
                notes.known = now.known;
                self.write_notes(place, notes).await?;
            }
            return Ok(Some(false));
        }
        let Difference { files, folders, known, unsent, .. } = now;
        self.put_blobs(place, unsent).await?;

        let mut write = [0; 16];
        getrandom::fill(&mut write).map_err(|e| Unkept::Broken(format!("no random bytes: {e}")))?;
        let write: String = write.iter().map(|byte| format!("{byte:02x}")).collect();
        let head = Head { place: place.name.clone(), write: write.clone(), at: crate::limits::unix_now(), files, folders };
        notes.begun = Some(write);
        let notes = self.write_notes(place, notes).await?;
        let text = serde_json::to_vec(&head).map_err(|e| Unkept::Broken(e.to_string()))?;
        let closed = self.seal.close(place.head().as_ref(), &text).map_err(Unkept::Broken)?;
        let mode = match notes.version.clone() {
            Some(version) => PutMode::Update(UpdateVersion { e_tag: Some(version), version: None }),
            None => PutMode::Create,
        };
        let version = match self.store.put_opts(&place.head(), closed.into(), PutOptions { mode, ..Default::default() }).await {
            Ok(put) => put.e_tag,
            Err(refused) => {
                // Refused because another wrote, or taken with its answer lost: the head there says which.
                let mut asked = notes.clone();
                if !self.heard_of(place, &mut asked).await? {
                    return Ok(None);
                }
                if asked.head.write != head.write {
                    return Err(silent(refused));
                }
                asked.version
            }
        };
        let version = version.ok_or_else(|| Unkept::Broken("storage names no version (ETag) of what it took, and one is needed".to_string()))?;
        self.write_notes(place, Notes { version: Some(version), head, known, begun: None }).await?;
        self.changed.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(Some(true))
    }

    async fn write_notes(&self, place: &Place, notes: Notes) -> Result<Notes, Unkept> {
        let place = place.clone();
        blocking(move || place.write_notes(&notes).map(|()| notes)).await
    }

    /// Settle a write that was begun and not heard of: `notes` say afterwards what storage has. False where
    /// what it has is another server's.
    async fn heard_of(&self, place: &Place, notes: &mut Notes) -> Result<bool, Unkept> {
        let there = self.head(place).await?;
        match there {
            Some((head, version)) if notes.begun.as_ref() == Some(&head.write) => {
                notes.known.clear();
                notes.head = head;
                notes.version = Some(version);
            }
            there if there.as_ref().map(|(_, version)| version) == notes.version.as_ref() => {}
            _ => return Ok(false),
        }
        notes.begun = None;
        Ok(true)
    }

    pub(super) async fn put_blobs(self: &Arc<Self>, place: &Place, blobs: impl IntoIterator<Item = (String, Vec<u8>)>) -> Result<(), Unkept> {
        let mut going = tokio::task::JoinSet::new();
        for (name, bytes) in blobs {
            if going.len() >= super::AT_ONCE {
                joined(going.join_next().await)?;
            }
            let (bucket, at) = (self.clone(), place.blob(&name));
            going.spawn(async move {
                let closed = bucket.seal.close(at.as_ref(), &bytes).map_err(Unkept::Broken)?;
                bucket.store.put(&at, closed.into()).await.map(|_| ()).map_err(silent)
            });
        }
        while let Some(done) = going.join_next().await {
            joined(Some(done))?;
        }
        Ok(())
    }

    /// Send everything a save did not: counts, times, what a sweep deleted, and what storage could not take before.
    /// How many places had something to send. One place's trouble does not keep the others waiting; storage's own does.
    pub(super) async fn look_over(self: &Arc<Self>) -> Result<usize, Unkept> {
        let mut sent = 0;
        let mut broken = None;
        for place in self.places()? {
            let (folder, notes) = (place.folder.clone(), place.clone());
            // Its names and times alone, before anything is held or read.
            let same = blocking(move || {
                let notes = notes.read_notes();
                Ok(notes.version.is_some() && notes.begun.is_none() && folder::look(&folder).is_ok_and(|seen| folder::is_known(&seen, &notes.head.folders, &notes.known)))
            })
            .await?;
            if same {
                continue;
            }
            match self.keep(&place, What::Everything).await {
                Ok(kept) => sent += usize::from(kept),
                Err(Unkept::Elsewhere) => eprintln!("parcad: {} was changed by another server, and is as that one left it", place.name),
                Err(Unkept::Broken(why)) => broken = Some(Unkept::Broken(format!("{}: {why}", place.name))),
                Err(silent) => return Err(silent),
            }
        }
        broken.map_or(Ok(sent), Err)
    }

    /// Look everything over for as long as the server runs.
    pub fn keep_up(self: &Arc<Self>) {
        let bucket = self.clone();
        tokio::spawn(async move {
            loop {
                bucket.keep_up_once().await;
                let wait = if bucket.failing() { FAILING_EVERY } else { EVERY };
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    () = bucket.failed.notified() => tokio::time::sleep(FAILING_EVERY).await,
                }
            }
        });
    }

    pub(super) async fn keep_up_once(self: &Arc<Self>) {
        let mut done = match self.arrived.load(std::sync::atomic::Ordering::Relaxed) {
            true => self.look_over().await,
            false => match self.arrive_all().await {
                Ok(_) => self.look_over().await,
                Err(e) => Err(e),
            },
        };
        if done == Ok(0) && self.failing() {
            // Nothing waits, so whether storage takes anything again is asked with a word of its own.
            let at = object_store::path::Path::from("server/heard");
            done = self.store.put(&at, crate::limits::unix_now().to_string().into()).await.map(|_| 0).map_err(silent);
        }
        if done.is_ok() {
            done = self.hear_the_others().await.and(done);
            done = self.mind_the_doors().await.and(done);
        }
        if !matches!(done, Err(Unkept::Silent(_))) {
            if let Some((since, _)) = self.health.lock().unwrap_or_else(|e| e.into_inner()).failing.take() {
                eprintln!("parcad: storage takes parts again, after {} s", crate::limits::unix_now().saturating_sub(since));
            }
            // A spare's disk is new at every start, and the server it stands in for tidies.
            if !self.is_spare() {
                self.tidy_when_due().await;
            }
        }
        self.health.lock().unwrap_or_else(|e| e.into_inner()).broken = None;
        self.heard(&done.map(|_| true));
        self.say_health();
    }

    /// The last look before the server stops.
    pub async fn finish(self: &Arc<Self>) {
        match tokio::time::timeout(LAST, self.look_over()).await {
            Ok(Ok(_)) => drop(tokio::time::timeout(PATIENCE, self.hear_the_others()).await),
            Ok(Err(e)) => eprintln!("parcad: stopping with something not in storage: {e}. The next server on this disk sends it"),
            Err(_) => eprintln!("parcad: stopping with something not in storage after {} s. The next server on this disk sends it", LAST.as_secs()),
        }
    }

    pub(super) fn waited(&self, wait: Duration) {
        let mut health = self.health.lock().unwrap_or_else(|e| e.into_inner());
        health.saves += 1;
        if health.waits.len() == 500 {
            health.waits.pop_front();
        }
        health.waits.push_back(wait.as_millis() as u64);
    }

    /// What a watcher of the server reads: `stored/health.json` beside the accounts.
    fn say_health(&self) {
        let said = {
            let health = self.health.lock().unwrap_or_else(|e| e.into_inner());
            let mut waits: Vec<u64> = health.waits.iter().copied().collect();
            waits.sort_unstable();
            let at = |share: usize| waits.get((waits.len() * share / 100).min(waits.len().saturating_sub(1))).copied();
            serde_json::json!({
                "at": crate::limits::unix_now(),
                "first": self.first,
                "failing_since": health.failing.as_ref().map(|(since, _)| since),
                "why": health.failing.as_ref().map(|(_, why)| why),
                "broken": health.broken,
                "tidied": health.tidied,
                "saves": health.saves,
                "wait_ms": { "half": at(50), "most": at(95), "longest": waits.last() },
            })
        };
        if let Err(e) = super::write_whole(&self.notes().join("health.json"), said.to_string().as_bytes()) {
            eprintln!("parcad: {e}");
        }
    }
}

pub(super) fn joined<T>(done: Option<Result<Result<T, Unkept>, tokio::task::JoinError>>) -> Result<(), Unkept> {
    match done {
        None | Some(Ok(Ok(_))) => Ok(()),
        Some(Ok(Err(e))) => Err(e),
        Some(Err(e)) => Err(Unkept::Broken(format!("work on storage did not finish: {e}"))),
    }
}
