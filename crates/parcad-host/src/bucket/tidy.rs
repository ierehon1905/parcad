//! What no head names any more is deleted, what a head names and storage lost is sent again, and an account is taken out whole.

use super::{blocking, silent, Bucket, Place, Unkept};
use crate::limits::unix_now;
use crate::tenant::TenantId;
use futures_util::TryStreamExt;
use object_store::ObjectStoreExt;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const DAY_S: u64 = 86_400;
/// How long a content nobody names stays: a save under way has sent its own and not yet named them.
const UNNAMED_FOR: u64 = DAY_S;
/// How long an account's folder that storage had newer is kept aside.
const ASIDE_FOR: u64 = 7 * DAY_S;

/// What storage has against this disk.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Compared {
    pub same: usize,
    pub files: usize,
    /// Each with what is wrong with it.
    pub different: Vec<String>,
}

impl Bucket {
    /// Once a day, by the clock and not by how long this server has run.
    pub(super) async fn tidy_when_due(self: &Arc<Self>) {
        let at = self.notes().join("tidied");
        let last = std::fs::read_to_string(&at).ok().and_then(|text| text.trim().parse::<u64>().ok());
        self.health.lock().unwrap_or_else(|e| e.into_inner()).tidied = last;
        if last.is_some_and(|last| unix_now() < last + DAY_S) {
            return;
        }
        match self.tidy(unix_now()).await {
            Ok((dropped, again)) => {
                eprintln!("parcad: storage tidied: {dropped} contents no part has any more deleted, {again} sent again");
                if let Err(e) = super::write_whole(&at, unix_now().to_string().as_bytes()) {
                    eprintln!("parcad: {e}");
                }
            }
            Err(e) => eprintln!("parcad: storage was not tidied: {e}"),
        }
    }

    pub(super) async fn tidy(self: &Arc<Self>, now: u64) -> Result<(usize, usize), Unkept> {
        let (mut dropped, mut again) = (0, 0);
        for place in self.places()? {
            // Nobody sends or names anything here meanwhile.
            let _turn = self.turn(&place).await?;
            let at = place.clone();
            let notes = blocking(move || {
                drop_aside(&at, now);
                Ok(at.read_notes())
            })
            .await?;
            if notes.version.is_none() || notes.begun.is_some() {
                continue;
            }
            // Behind another server, what these notes do not name may be what that one has just saved.
            if self.head(&place).await?.map(|(_, version)| version) != notes.version {
                continue;
            }
            let there = self.blobs_there(&place).await?;
            let named: BTreeMap<&str, &String> = notes.head.files.iter().map(|(path, entry)| (entry.blob.as_str(), path)).collect();
            for (name, _) in there.iter().filter(|(name, came)| !named.contains_key(name.as_str()) && **came + UNNAMED_FOR < now) {
                self.store.delete(&place.blob(name)).await.map_err(silent)?;
                dropped += 1;
            }
            let mut lost = Vec::new();
            for (name, path) in named.into_iter().filter(|(name, _)| !there.contains_key(*name)) {
                match std::fs::read(place.folder.join(path)).ok().filter(|bytes| self.seal.name(&place.name, bytes) == name) {
                    Some(bytes) => lost.push((name.to_string(), bytes)),
                    None => eprintln!("parcad: {} names {path}, which is not in storage, and this disk has another by now", place.name),
                }
            }
            again += lost.len();
            self.put_blobs(&place, lost).await?;
        }
        Ok((dropped, again))
    }

    /// Read every account out of storage and hold it to this disk, file by file.
    pub async fn compare(self: &Arc<Self>) -> Result<Compared, Unkept> {
        let mut compared = Compared::default();
        let mut places = self.places()?;
        let here: BTreeSet<String> = places.iter().map(|place| place.name.clone()).collect();
        places.extend(self.accounts_there().await?.iter().map(|id| self.account(id)).filter(|place| !here.contains(&place.name)));
        for place in places {
            let _turn = self.turn(&place).await?;
            match self.compare_one(&place).await {
                Ok(files) => {
                    compared.same += 1;
                    compared.files += files;
                }
                Err(Unkept::Broken(why)) => compared.different.push(format!("{}: {why}", place.name)),
                Err(e) => return Err(e),
            }
        }
        Ok(compared)
    }

    async fn compare_one(self: &Arc<Self>, place: &Place) -> Result<usize, Unkept> {
        let broken = |why: &str| Unkept::Broken(why.to_string());
        let (head, _) = self.head(place).await?.ok_or_else(|| broken("not in storage"))?;
        if !place.folder.is_dir() {
            return Err(broken("in storage and not on this disk"));
        }
        let out = place.notes.join("compared");
        self.fetch(place, &head, &out).await?;
        let place = place.clone();
        blocking(move || {
            let seen = super::folder::look(&place.folder).map_err(Unkept::Broken)?;
            let weighty = |paths: Vec<&String>| paths.into_iter().filter(|path| !super::folder::follows(path)).cloned().collect::<BTreeSet<_>>();
            let (there, here) = (weighty(head.files.keys().collect()), weighty(seen.files.keys().collect()));
            let mut wrong: Vec<String> = there.symmetric_difference(&here).map(|path| format!("{path} is on one side only")).collect();
            wrong.extend(there.intersection(&here).filter(|path| std::fs::read(place.folder.join(path)).ok() != std::fs::read(out.join(path)).ok()).map(|path| format!("{path} reads otherwise")));
            let _ = std::fs::remove_dir_all(&out);
            if wrong.is_empty() { Ok(head.files.len()) } else { Err(Unkept::Broken(wrong.join("; "))) }
        })
        .await
    }

    /// Take an account out for good, on this disk and in storage. Whether there was one.
    pub async fn delete(self: &Arc<Self>, id: &TenantId) -> Result<bool, Unkept> {
        let place = self.account(id);
        let turn = self.turn(&place).await?;
        let gone = |at: &std::path::Path| match std::fs::remove_dir_all(at) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(Unkept::Broken(format!("deleting {}: {e}", at.display()))),
        };
        // The folder first: with it gone nothing here sends the account again.
        let mut was = gone(&place.folder)?;
        // Everything under the account's name, the head that does not open among them.
        let under = object_store::path::Path::from(place.name.as_str());
        let mut objects: Vec<_> = self.store.list(Some(&under)).map_ok(|object| object.location).try_collect().await.map_err(silent)?;
        // The head first: contents without one are nobody's account.
        objects.sort_by_key(|at| *at != place.head());
        for at in objects {
            self.store.delete(&at).await.map_err(silent)?;
            was = true;
        }
        gone(&place.notes)?;
        drop(turn);
        Ok(was)
    }
}

fn drop_aside(place: &Place, now: u64) {
    for entry in std::fs::read_dir(&place.notes).into_iter().flatten().filter_map(Result::ok) {
        let put = entry.file_name().to_str().and_then(|name| name.strip_prefix("aside-")?.split('-').next()?.parse::<u64>().ok());
        if put.is_some_and(|put| put + ASIDE_FOR < now) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}
