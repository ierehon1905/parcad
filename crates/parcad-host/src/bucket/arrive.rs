//! Fetching: what storage holds, onto a disk that has not got it.

use super::folder;
use super::keep::joined;
use super::{blocking, silent, Bucket, Entry, Head, Notes, Place, Unkept};
use crate::tenant::TenantId;
use futures_util::TryStreamExt;
use object_store::ObjectStoreExt;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

/// There once a whole arrival was finished on this disk.
const WHOLE: &str = "whole";

/// What starting a server on storage came to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Arrived {
    /// Places this disk had already, as storage has them.
    pub here: usize,
    pub fetched: usize,
    /// Places storage has nothing of yet: the first look over sends them.
    pub unsent: usize,
    /// Places that did not come, each with why. They keep nobody else waiting.
    pub broken: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Came {
    Here,
    Fetched,
    Nothing,
}

impl Bucket {
    /// Make this disk whole before anybody is served: every account storage holds is on it, as storage has it.
    pub async fn arrive_all(self: &Arc<Self>) -> Result<Arrived, Unkept> {
        // Read first: what is said while everything comes is heard next time.
        let said = self.others_say().await?;
        let mut places: BTreeMap<String, Place> = self.places()?.into_iter().map(|place| (place.name.clone(), place)).collect();
        for id in self.accounts_there().await? {
            let place = self.account(&id);
            places.entry(place.name.clone()).or_insert(place);
        }
        if let Some(totals) = self.totals() {
            places.entry(totals.name.clone()).or_insert(totals);
        }
        let mut arrived = Arrived::default();
        let mut going = tokio::task::JoinSet::new();
        let mut count = |came: Result<Came, Unkept>| {
            match came {
                Ok(Came::Here) => arrived.here += 1,
                Ok(Came::Fetched) => arrived.fetched += 1,
                Ok(Came::Nothing) => arrived.unsent += 1,
                Err(Unkept::Silent(why)) => return Err(Unkept::Silent(why)),
                Err(why) => arrived.broken.push(why.to_string()),
            }
            Ok(())
        };
        for place in places.into_values() {
            if going.len() >= super::AT_ONCE {
                count(done(going.join_next().await))?;
            }
            let bucket = self.clone();
            going.spawn(async move {
                bucket.arrive(&place).await.map_err(|why| match why {
                    Unkept::Broken(why) => Unkept::Broken(format!("{}: {why}", place.name)),
                    why => why,
                })
            });
        }
        while let Some(one) = going.join_next().await {
            count(done(Some(one)))?;
        }
        blocking({
            let notes = self.notes();
            move || std::fs::create_dir_all(&notes).map_err(|e| Unkept::Broken(format!("creating {}: {e}", notes.display()))).and_then(|()| super::write_whole(&notes.join(WHOLE), b""))
        })
        .await?;
        *self.others.lock().unwrap_or_else(|e| e.into_inner()) = said;
        self.arrived.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(arrived)
    }

    /// The accounts storage has a folder of.
    pub(super) async fn accounts_there(&self) -> Result<BTreeSet<TenantId>, Unkept> {
        let listed = self.store.list_with_delimiter(Some(&"accounts".into())).await.map_err(silent)?;
        Ok(listed.common_prefixes.iter().filter_map(|at| TenantId::new(at.filename()?).ok()).collect())
    }

    /// Whether everything storage held came to this disk once, and is there. Otherwise a server that storage does
    /// not answer would show somebody an empty account.
    pub fn is_whole(&self) -> bool {
        self.notes().join(WHOLE).exists() && self.places().is_ok_and(|places| places.iter().any(|place| place.name.starts_with("accounts/")))
    }

    /// Bring one folder to what storage has. What was here and storage does not have is put aside, not deleted.
    pub(super) async fn arrive(self: &Arc<Self>, place: &Place) -> Result<Came, Unkept> {
        let _turn = self.turn(place).await?;
        let read = place.clone();
        let (notes, here) = blocking(move || Ok((read.read_notes(), read.folder.is_dir()))).await?;
        let Some((head, version)) = self.head(place).await? else {
            // All a spare has came from storage: what is there no more was deleted, and is not sent again.
            if notes.version.is_some() && self.is_spare() {
                let gone = place.clone();
                blocking(move || {
                    std::fs::remove_dir_all(&gone.folder).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(|e| Unkept::Broken(format!("deleting {}: {e}", gone.folder.display())))?;
                    gone.write_notes(&Notes::default())
                })
                .await?;
                self.count_replaced(place);
            } else if notes.version.is_some() {
                eprintln!("parcad: {} was in storage and is not any more; it is sent again from this disk", place.name);
                let place = place.clone();
                blocking(move || place.write_notes(&Notes::default())).await?;
            }
            return Ok(Came::Nothing);
        };
        if here && notes.version.as_ref() == Some(&version) {
            return Ok(Came::Here);
        }
        if here && (notes.begun.as_ref() == Some(&head.write) || self.holds(place, &head).await?) {
            self.bring_sessions(place, &head).await?;
            let place = place.clone();
            blocking(move || place.write_notes(&Notes { version: Some(version), head, ..Notes::default() })).await?;
            return Ok(Came::Here);
        }
        let arriving = place.notes.join("arriving");
        self.fetch(place, &head, &arriving).await?;
        let (at, tenants, bucket) = (place.clone(), self.tenants.clone(), self.clone());
        let lost = blocking(move || {
            let place = at;
            let moved = |from: &Path, to: &Path| std::fs::rename(from, to).map_err(|e| Unkept::Broken(format!("moving {} to {}: {e}", from.display(), to.display())));
            let put_aside = place.folder.exists().then(|| aside(&place.notes));
            if let Some(aside) = &put_aside {
                eprintln!("parcad: {} is newer in storage; what was on this disk is in {}", place.name, aside.display());
                moved(&place.folder, aside)?;
            }
            // Only what storage never had is lost to whoever is changing the account now.
            let lost = put_aside.as_ref().is_some_and(|aside| {
                folder::difference(aside, &place.name, &bucket.seal, &notes.head.files, &notes.head.folders, &notes.known).map_or(true, |unsent| unsent.weighty)
            });
            moved(&arriving, &place.folder)?;
            for stays in put_aside.iter().flat_map(|aside| folder::STAYS.iter().map(move |name| (aside.join(name), name))).filter(|(from, _)| from.exists()) {
                moved(&stays.0, &place.folder.join(stays.1))?;
            }
            if let Some(id) = place.name.strip_prefix("accounts/").and_then(|id| TenantId::new(id).ok()) {
                crate::shared::point_again(&tenants, &id).map_err(Unkept::Broken)?;
            }
            place.write_notes(&Notes { version: Some(version), head, ..Notes::default() }).map(|()| lost)
        })
        .await?;
        if lost {
            self.count_replaced(place);
        }
        Ok(Came::Fetched)
    }

    fn count_replaced(&self, place: &Place) {
        *self.replaced.lock().unwrap_or_else(|e| e.into_inner()).entry(place.name.clone()).or_default() += 1;
    }

    /// Bring the chats begun on another server to a folder that is otherwise as storage has it.
    async fn bring_sessions(self: &Arc<Self>, place: &Place, head: &Head) -> Result<(), Unkept> {
        for (path, entry) in head.files.iter().filter(|(path, _)| folder::is_session(path)) {
            let at = inside(&place.folder, path)?;
            if at.exists() {
                continue;
            }
            let (bytes, modified) = (self.blob(place, entry).await?, entry.modified);
            blocking(move || {
                let partial = at.with_extension("partial");
                let written = std::fs::create_dir_all(at.with_file_name("")).and_then(|()| write_file(&partial, &bytes, modified)).and_then(|()| std::fs::rename(&partial, &at));
                written.map_err(|e| Unkept::Broken(format!("writing {}: {e}", at.display())))
            })
            .await?;
        }
        Ok(())
    }

    /// Whether the folder has just what `head` names, counts aside.
    async fn holds(self: &Arc<Self>, place: &Place, head: &Head) -> Result<bool, Unkept> {
        let (bucket, place, head) = (self.clone(), place.clone(), head.clone());
        blocking(move || {
            folder::difference(&place.folder, &place.name, &bucket.seal, &head.files, &head.folders, &BTreeMap::new())
                .map(|now| !now.weighty)
                .map_err(Unkept::Broken)
        })
        .await
    }

    /// Write what `head` names into `into`, which is made anew.
    pub(super) async fn fetch(self: &Arc<Self>, place: &Place, head: &Head, into: &Path) -> Result<(), Unkept> {
        let (root, folders) = (into.to_path_buf(), head.folders.keys().cloned().collect::<Vec<_>>());
        blocking(move || {
            let failed = |e: std::io::Error| Unkept::Broken(format!("making {}: {e}", root.display()));
            if root.exists() {
                std::fs::remove_dir_all(&root).map_err(failed)?;
            }
            std::fs::create_dir_all(&root).map_err(failed)?;
            folders.iter().try_for_each(|folder| std::fs::create_dir_all(inside(&root, folder)?).map_err(failed))
        })
        .await?;
        let mut going = tokio::task::JoinSet::new();
        for (path, entry) in &head.files {
            if going.len() >= super::AT_ONCE {
                joined(going.join_next().await)?;
            }
            let (bucket, place, entry, at) = (self.clone(), place.clone(), entry.clone(), inside(into, path)?);
            going.spawn(async move {
                let bytes = bucket.blob(&place, &entry).await?;
                blocking(move || write_file(&at, &bytes, entry.modified).map_err(|e| Unkept::Broken(format!("writing {}: {e}", at.display())))).await
            });
        }
        while let Some(one) = going.join_next().await {
            joined(Some(one))?;
        }
        let (root, folders) = (into.to_path_buf(), head.folders.clone());
        blocking(move || folder::set_times(&root, &folders).map_err(|e| Unkept::Broken(format!("the times of the folders in {}: {e}", root.display())))).await
    }

    /// One content, opened and held to its name.
    pub(super) async fn blob(&self, place: &Place, entry: &Entry) -> Result<Vec<u8>, Unkept> {
        let at = place.blob(&entry.blob);
        let closed = match self.store.get(&at).await {
            Ok(got) => got.bytes().await.map_err(silent)?,
            Err(object_store::Error::NotFound { .. }) => return Err(Unkept::Broken(format!("{at} is named by its account and is not in storage"))),
            Err(e) => return Err(silent(e)),
        };
        let bytes = self.seal.open(at.as_ref(), &closed).map_err(Unkept::Broken)?;
        if self.seal.name(&place.name, &bytes) != entry.blob {
            return Err(Unkept::Broken(format!("{at} in storage is not what its name says")));
        }
        Ok(bytes)
    }

    /// Every content of a place that storage holds, named by a head or not, with the time it came.
    pub(super) async fn blobs_there(&self, place: &Place) -> Result<BTreeMap<String, u64>, Unkept> {
        let under = object_store::path::Path::from(format!("{}/blobs", place.name));
        let listed: Vec<_> = self.store.list(Some(&under)).try_collect().await.map_err(silent)?;
        Ok(listed.into_iter().filter_map(|object| Some((object.location.filename()?.to_string(), u64::try_from(object.last_modified.timestamp()).unwrap_or(0)))).collect())
    }
}

fn done(one: Option<Result<Result<Came, Unkept>, tokio::task::JoinError>>) -> Result<Came, Unkept> {
    one.unwrap_or(Ok(Ok(Came::Nothing))).map_err(|e| Unkept::Broken(format!("fetching an account did not finish: {e}")))?
}

/// A name for what is put aside, which nothing has yet.
fn aside(notes: &Path) -> PathBuf {
    let now = crate::limits::unix_now();
    (0..).map(|nth| notes.join(format!("aside-{now}-{nth}"))).find(|at| !at.exists()).unwrap_or_else(|| notes.join("aside"))
}

/// `path` under `root`, and nowhere else.
fn inside(root: &Path, path: &str) -> Result<PathBuf, Unkept> {
    if path.is_empty() || path.split('/').any(|name| matches!(name, "" | "." | "..") || name.contains(['\\', '\0'])) {
        return Err(Unkept::Broken(format!("{path:?} in storage is not a path inside an account")));
    }
    Ok(root.join(path))
}

fn write_file(at: &Path, bytes: &[u8], modified: u64) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(at)?;
    file.write_all(bytes)?;
    file.set_modified(UNIX_EPOCH + Duration::from_nanos(modified))?;
    file.sync_all()
}
