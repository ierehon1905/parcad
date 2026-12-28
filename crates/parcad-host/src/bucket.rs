//! Every account in object storage, and this server's disk a copy of it that is always whole.
//!
//! What a person was told is saved is in storage before they are told ([`Before::settled`]), so a
//! lost server loses nothing anybody was promised. An account is one head and its blobs:
//! `accounts/<id>/head` lists the folder's files by content, `accounts/<id>/blobs/<name>` holds each
//! content once. The head is written last and only over the one this server knows (`If-Match`), so
//! an account in storage is always one whole state of its folder, and two servers cannot write over
//! each other. Everything is closed with the operator's key first (`seal.rs`).
//!
//! No write in this crate knows of it. A request's folder is looked at before and after; what differs is
//! sent. What nobody waits for, the counts of a call and the time a part was last read, goes within a minute.
//!
//! docs/HOSTING.md, "Parts in storage".

mod arrive;
mod beside;
mod doors;
mod folder;
mod keep;
mod seal;
#[cfg(test)]
pub(crate) mod tests;
mod tidy;

use crate::tenant::{Mode, Tenant, TenantId};
pub use beside::{caught_up, send_soon};
pub use doors::Doors;
use folder::{Entry, Known, Seen};
use object_store::path::Path as At;
use object_store::{ObjectStore, ObjectStoreExt};
use seal::Seal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long a person's save waits for storage before it is told it is not safe yet.
const PATIENCE: Duration = Duration::from_secs(10);
/// How many objects of one account are on their way at once, and how many of all.
const AT_ONCE: usize = 16;
const IN_ALL: usize = 64;
/// The folder beside the accounts where this server keeps what it knows of storage.
const NOTES: &str = "stored";

/// Why something is not in storage, or did not come from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unkept {
    /// Storage did not answer, or not in time.
    Silent(String),
    /// Another server changed the account first; its state is on this disk now.
    Elsewhere,
    /// Something here or there is not as it must be.
    Broken(String),
}

impl std::fmt::Display for Unkept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unkept::Silent(why) => write!(f, "storage did not answer: {why}"),
            Unkept::Elsewhere => f.write_str("another server changed the account first"),
            Unkept::Broken(why) => f.write_str(why),
        }
    }
}

impl Unkept {
    /// The same for whoever made the change.
    fn told(&self) -> String {
        match self {
            Unkept::Elsewhere => "this account was changed through another server while this call ran, and that change was \
                 kept in place of this one. Read the part again (read_project), then make the change once more."
                .to_string(),
            Unkept::Silent(_) | Unkept::Broken(_) => "the change is made on this server but is not safe yet: the storage that keeps every part \
                 did not take it. Do not make it again: the server goes on sending it by itself. Tell the user. \
                 The next save that answers normally has stored this change too."
                .to_string(),
        }
    }
}

const PAUSED: &str = "saving is paused: the storage that keeps every part is not answering, and nothing was changed. \
     Building, measuring and exporting work. Tell the user, and save again in a few minutes.";

/// An account's folder as storage holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Head {
    /// The place it is of, so that one never passes for another's.
    place: String,
    /// Different at every write: how a write whose answer was lost is known again.
    write: String,
    /// Seconds since 1970.
    at: u64,
    files: BTreeMap<String, Entry>,
    folders: BTreeMap<String, u64>,
}

/// What this server knows of one place in storage, kept beside the accounts so that the server that
/// takes this one's place knows it too.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Notes {
    /// The head's version as storage names it; `None` while there is none.
    version: Option<String>,
    head: Head,
    known: BTreeMap<String, Known>,
    /// A write that was begun and not heard of.
    begun: Option<String>,
}

/// One folder and where it goes.
#[derive(Debug, Clone)]
struct Place {
    /// `accounts/<id>`, or `server/totals`.
    name: String,
    folder: PathBuf,
    notes: PathBuf,
}

impl Place {
    fn head(&self) -> At {
        At::from(format!("{}/head", self.name))
    }

    fn blob(&self, name: &str) -> At {
        At::from(format!("{}/blobs/{name}", self.name))
    }

    fn read_notes(&self) -> Notes {
        std::fs::read(self.notes.join("notes.json")).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    fn write_notes(&self, notes: &Notes) -> Result<(), Unkept> {
        write_whole(&self.notes.join("notes.json"), &serde_json::to_vec(notes).map_err(|e| Unkept::Broken(e.to_string()))?)
    }
}

/// Beside itself, onto the disk, then into place.
fn write_whole(at: &Path, bytes: &[u8]) -> Result<(), Unkept> {
    use std::io::Write;
    let beside = at.with_extension("partial");
    std::fs::File::create(&beside)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&beside, at))
        .and_then(|()| at.parent().filter(|_| cfg!(unix)).map_or(Ok(()), |folder| std::fs::File::open(folder)?.sync_all()))
        .map_err(|e| Unkept::Broken(format!("writing {}: {e}", at.display())))
}

/// How long saves have waited, and whether storage answers.
#[derive(Debug, Default)]
struct Health {
    failing: Option<(u64, String)>,
    /// What is wrong with one place alone, which stops nobody else.
    broken: Option<String>,
    /// When storage was last cleared of what no head names.
    tidied: Option<u64>,
    /// The last waits of a person for a save, in milliseconds.
    waits: std::collections::VecDeque<u64>,
    saves: u64,
}

/// The storage of a hosted server.
#[derive(Debug)]
pub struct Bucket {
    store: Arc<dyn ObjectStore>,
    seal: Seal,
    tenants: PathBuf,
    /// The totals' folder, which is kept as an account is.
    totals: Option<PathBuf>,
    /// Whether a save that did not reach storage is refused; without it storage only follows the disk.
    first: bool,
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    health: Mutex<Health>,
    /// Whether this disk was held against storage since the start. Without it, an older disk would go unnoticed.
    arrived: std::sync::atomic::AtomicBool,
    /// Wakes the keeper once storage fails.
    failed: tokio::sync::Notify,
    /// What this server is called among those on this storage: `server`, or `spare`.
    name: &'static str,
    asked: beside::Asked,
    /// As it was before everything last came.
    others: Mutex<beside::Said>,
    /// Whether this server wrote a head since it last said so.
    changed: std::sync::atomic::AtomicBool,
    /// What this server opens to, once it is known.
    doors: Mutex<Option<Doors>>,
    doors_moved: tokio::sync::Notify,
    /// How many times each place was replaced with something in it that storage never had.
    replaced: Mutex<HashMap<String, u64>>,
}

/// Where storage is and how to open it, as the environment says.
#[derive(Clone)]
pub struct Settings {
    pub bucket: String,
    pub endpoint: Option<String>,
    pub region: String,
    pub key: String,
    pub secret: String,
    pub seal: String,
    pub first: bool,
    /// Whether this server only stands in for another on the same storage (`PARCAD_SPARE`).
    pub spare: bool,
}

impl Settings {
    /// `None` where `PARCAD_BUCKET` is not set: parts are on this disk alone.
    pub fn from(var: impl Fn(&str) -> Option<String>) -> Result<Option<Settings>, String> {
        let var = |name: &str| var(name).map(|value| value.trim().to_string()).filter(|value| !value.is_empty());
        let Some(bucket) = var("PARCAD_BUCKET") else { return Ok(None) };
        let needed = |name: &str, what: &str| var(name).ok_or_else(|| format!("PARCAD_BUCKET is set and {name} is not: {what}"));
        Ok(Some(Settings {
            bucket,
            endpoint: var("PARCAD_BUCKET_ENDPOINT"),
            region: var("PARCAD_BUCKET_REGION").unwrap_or_else(|| "auto".to_string()),
            key: needed("PARCAD_BUCKET_KEY_ID", "the id of a key that reads and writes the bucket")?,
            secret: needed("PARCAD_BUCKET_SECRET", "that key's secret")?,
            seal: needed("PARCAD_BUCKET_SEAL", "32 random bytes in base64 that close every part before it leaves (openssl rand -base64 32). Keep a copy away from this server: without it nothing in the bucket can be read")?,
            first: match var("PARCAD_BUCKET_FIRST").as_deref() {
                None | Some("0") => false,
                Some("1") => true,
                Some(other) => return Err(format!("PARCAD_BUCKET_FIRST is 1 (refuse a save that did not reach the bucket) or 0, not {other:?}")),
            },
            spare: var("PARCAD_SPARE").as_deref() == Some("1"),
        }))
    }
}

impl Bucket {
    pub fn open(settings: &Settings, tenants: &Path, totals: Option<&Path>) -> Result<Arc<Bucket>, String> {
        use object_store::aws::{AmazonS3Builder, S3ConditionalPut};
        // The TLS of everything else here; a second call finds the first one's.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(&settings.bucket)
            .with_region(&settings.region)
            .with_access_key_id(&settings.key)
            .with_secret_access_key(&settings.secret)
            .with_conditional_put(S3ConditionalPut::ETagMatch)
            .with_client_options(object_store::ClientOptions::new().with_connect_timeout(Duration::from_secs(4)).with_timeout(Duration::from_secs(30)))
            .with_retry(object_store::RetryConfig { max_retries: 4, retry_timeout: Duration::from_secs(20), ..Default::default() });
        if let Some(endpoint) = &settings.endpoint {
            builder = builder.with_endpoint(endpoint).with_allow_http(endpoint.starts_with("http://"));
        }
        let store = builder.build().map_err(|e| format!("the bucket's settings do not hold: {e}"))?;
        Bucket::over(Arc::new(store), &settings.seal, tenants, totals, settings.first, settings.spare)
    }

    fn over(store: Arc<dyn ObjectStore>, seal: &str, tenants: &Path, totals: Option<&Path>, first: bool, spare: bool) -> Result<Arc<Bucket>, String> {
        Ok(Arc::new(Bucket {
            store: Arc::new(object_store::limit::LimitStore::new(store, IN_ALL)),
            seal: Seal::new(seal)?,
            tenants: tenants.to_path_buf(),
            totals: totals.map(Path::to_path_buf),
            first,
            turns: Mutex::default(),
            health: Mutex::default(),
            arrived: std::sync::atomic::AtomicBool::new(false),
            failed: tokio::sync::Notify::new(),
            name: if spare { "spare" } else { "server" },
            asked: Mutex::default(),
            others: Mutex::default(),
            changed: std::sync::atomic::AtomicBool::new(false),
            doors: Mutex::default(),
            doors_moved: tokio::sync::Notify::new(),
            replaced: Mutex::default(),
        }))
    }

    fn notes(&self) -> PathBuf {
        self.tenants.with_file_name(NOTES)
    }

    fn account(&self, id: &TenantId) -> Place {
        Place { name: format!("accounts/{id}"), folder: self.tenants.join(id.as_str()), notes: self.notes().join(id.as_str()) }
    }

    /// No account's name begins with a dot, so neither do its notes meet an account's.
    fn totals(&self) -> Option<Place> {
        let folder = self.totals.clone()?;
        Some(Place { name: "server/totals".to_string(), folder, notes: self.notes().join(".totals") })
    }

    /// Everything this disk holds that storage is to hold.
    fn places(&self) -> Result<Vec<Place>, Unkept> {
        let folders = std::fs::read_dir(&self.tenants).map_err(|e| Unkept::Broken(format!("reading the accounts under {}: {e}", self.tenants.display())))?;
        let accounts = folders.filter_map(Result::ok).filter(|folder| folder.path().is_dir()).filter_map(|folder| TenantId::new(folder.file_name().to_str()?).ok());
        Ok(accounts.map(|id| self.account(&id)).chain(self.totals().filter(|totals| totals.folder.is_dir())).collect())
    }

    /// One at a time in a place, in this process and in the server beside it.
    async fn turn(&self, place: &Place) -> Result<Turn, Unkept> {
        let turn = self.turns.lock().unwrap_or_else(|e| e.into_inner()).entry(place.name.clone()).or_default().clone();
        let here = turn.lock_owned().await;
        let notes = place.notes.clone();
        let everywhere = blocking(move || {
            std::fs::create_dir_all(&notes).map_err(|e| Unkept::Broken(format!("creating {}: {e}", notes.display())))?;
            Ok(crate::folder_lock::hold(&notes))
        })
        .await?;
        Ok(Turn { _here: here, _everywhere: everywhere })
    }

    /// A place's head as storage has it now, with its version.
    async fn head(&self, place: &Place) -> Result<Option<(Head, String)>, Unkept> {
        let at = place.head();
        let got = match self.store.get(&at).await {
            Ok(got) => got,
            Err(object_store::Error::NotFound { .. }) => return Ok(None),
            Err(e) => return Err(silent(e)),
        };
        let version = got.meta.e_tag.clone().ok_or_else(|| Unkept::Broken("storage names no version (ETag) of what it holds, and one is needed".to_string()))?;
        let bytes = got.bytes().await.map_err(silent)?;
        let head: Head = self
            .seal
            .open(at.as_ref(), &bytes)
            .and_then(|text| serde_json::from_slice(&text).map_err(|e| format!("{at} in storage does not read: {e}")))
            .map_err(Unkept::Broken)?;
        if head.place != place.name {
            return Err(Unkept::Broken(format!("{at} in storage is of {}", head.place)));
        }
        Ok(Some((head, version)))
    }

    fn times_replaced(&self, place: &Place) -> u64 {
        self.replaced.lock().unwrap_or_else(|e| e.into_inner()).get(&place.name).copied().unwrap_or(0)
    }

    fn is_spare(&self) -> bool {
        self.name == "spare"
    }

    fn failing(&self) -> bool {
        self.health.lock().unwrap_or_else(|e| e.into_inner()).failing.is_some()
    }

    /// Whether a save may begin: not while one before it could not reach storage.
    pub fn takes_saves(&self) -> Result<(), String> {
        if self.first && self.failing() { Err(PAUSED.to_string()) } else { Ok(()) }
    }

    fn heard(&self, of: &Result<bool, Unkept>) {
        let mut health = self.health.lock().unwrap_or_else(|e| e.into_inner());
        match of {
            Ok(_) | Err(Unkept::Elsewhere) => {}
            Err(Unkept::Broken(why)) => {
                eprintln!("parcad: not in storage: {why}");
                health.broken = Some(why.clone());
            }
            Err(why @ Unkept::Silent(_)) => {
                eprintln!("parcad: {why}");
                if health.failing.is_none() {
                    health.failing = Some((crate::limits::unix_now(), why.to_string()));
                    self.failed.notify_one();
                }
            }
        }
    }
}

struct Turn {
    _here: tokio::sync::OwnedMutexGuard<()>,
    _everywhere: Option<std::fs::File>,
}

fn silent(e: object_store::Error) -> Unkept {
    Unkept::Silent(e.to_string())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, Unkept> + Send + 'static) -> Result<T, Unkept> {
    tokio::task::spawn_blocking(work).await.map_err(|e| Unkept::Broken(format!("work on the disk did not finish: {e}")))?
}

/// An account's folder as it was before a request.
pub struct Before(Option<(Arc<Bucket>, Place, Seen, u64)>);

/// The same before a tool's call. A viewer's wait only watches what others change, and answers for none of it.
pub async fn before_a_call(tenant: &Tenant, tool: &str) -> Before {
    if tool == "watch_part" { Before(None) } else { before(tenant).await }
}

/// Look at the account's folder before `tenant`'s request runs. Nothing to look at without a bucket.
pub async fn before(tenant: &Tenant) -> Before {
    let Some(bucket) = tenant.bucket.clone().filter(|_| tenant.mode == Mode::Hosted && !tenant.id.is_visitor()) else {
        return Before(None);
    };
    let place = bucket.account(&tenant.id);
    let folder = place.folder.clone();
    let replaced = bucket.times_replaced(&place);
    // A folder that cannot be read now is judged after, against nothing.
    let seen = blocking(move || folder::look(&folder).map_err(Unkept::Broken)).await.unwrap_or_default();
    Before(Some((bucket, place, seen, replaced)))
}

impl Before {
    /// Once the request has run: what it changed is in storage, or why it is not, said for whoever made the change.
    pub async fn settled(self) -> Result<(), String> {
        let Some((bucket, place, before, replaced)) = self.0 else { return Ok(()) };
        let folder = place.folder.clone();
        let changed = blocking(move || folder::look(&folder).map_err(Unkept::Broken)).await.map_or(true, |after| after.may_differ(&before));
        if !changed {
            return Ok(());
        }
        // What this request wrote may have gone aside with the folder it wrote in.
        if bucket.times_replaced(&place) != replaced {
            return Err(Unkept::Elsewhere.told());
        }
        let began = std::time::Instant::now();
        // On a task of its own: a client that hangs up does not stop it halfway.
        let sent = tokio::spawn({
            let bucket = bucket.clone();
            async move { bucket.keep(&place, keep::What::Saves).await }
        });
        let first = bucket.first;
        let waited = async move {
            let kept = match tokio::time::timeout(PATIENCE, sent).await {
                Ok(Ok(kept)) => kept,
                Ok(Err(e)) => Err(Unkept::Broken(format!("sending to storage did not finish: {e}"))),
                Err(_) => Err(Unkept::Silent(format!("no answer in {} s", PATIENCE.as_secs()))),
            };
            bucket.heard(&kept);
            if let Ok(true) = kept {
                bucket.waited(began.elapsed());
            }
            kept.map(|_| ()).map_err(|why| why.told())
        };
        if first {
            return waited.await;
        }
        tokio::spawn(waited);
        Ok(())
    }
}
