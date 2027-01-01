//! What a folder holds, against what storage was last sent of it.

use super::seal::Seal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Stays on the server: exports, which are made again.
pub(super) const STAYS: &[&str] = &[".exports"];
/// Drawn again from the part where it is missing.
const PICTURE: &str = "preview.png";
/// Counts that change with every call, what a client said of itself (`kept_sessions.rs`), and which parts a link was offered for: they go with the next save, or within the minute.
const FOLLOWS: &[&str] = &[crate::limits::LEDGER, crate::people::PROGRESS, crate::shared::offer::OFFERED];
/// Written beside a file and moved into its place.
const UNFINISHED: &[&str] = &[".partial", ".new"];
/// A file changed so lately may change again within one tick of the clock its time is from.
const SETTLES: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Stamp {
    size: u64,
    modified: u64,
    /// The inode's own time, which no program can set back; the modified one where a system has none.
    changed: u64,
}

/// One file as storage has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry {
    pub(super) blob: String,
    pub(super) size: u64,
    /// Nanoseconds since 1970, put back with the file: a part's last use is its modification time.
    pub(super) modified: u64,
}

/// A folder's names and times, with nothing read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Seen {
    pub(super) files: BTreeMap<String, Stamp>,
    pub(super) folders: BTreeMap<String, u64>,
}

impl Seen {
    /// Whether anything a person would miss may differ between the two.
    pub(super) fn may_differ(&self, other: &Seen) -> bool {
        let weighty = |seen: &Seen| seen.files.iter().filter(|(path, _)| !follows(path)).map(|(path, stamp)| (path.clone(), *stamp)).collect::<Vec<_>>();
        weighty(self) != weighty(other)
    }
}

/// Whether nobody waits for `path`.
pub(super) fn follows(path: &str) -> bool {
    FOLLOWS.contains(&path) || is_session(path)
}

pub(super) fn is_session(path: &str) -> bool {
    path.strip_prefix(crate::kept_sessions::FOLDER).is_some_and(|session| session.starts_with('/'))
}

pub(super) fn nanos(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_nanos()).unwrap_or(u64::MAX))
}

fn stamp(meta: &std::fs::Metadata) -> Stamp {
    let modified = meta.modified().map_or(0, nanos);
    #[cfg(unix)]
    let changed = {
        use std::os::unix::fs::MetadataExt;
        u64::try_from(meta.ctime()).unwrap_or(0) * 1_000_000_000 + u64::try_from(meta.ctime_nsec()).unwrap_or(0)
    };
    #[cfg(not(unix))]
    let changed = modified;
    Stamp { size: meta.len(), modified, changed }
}

/// Everything under `root` that storage is to hold. A folder that is not there holds nothing.
pub(super) fn look(root: &Path) -> Result<Seen, String> {
    fn walk(dir: &Path, above: &str, seen: &mut Seen) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return Err(std::io::Error::other(format!("{} is not a name in UTF-8", entry.path().display())));
            };
            if above.is_empty() && STAYS.contains(&name) {
                continue;
            }
            let path = if above.is_empty() { name.to_string() } else { format!("{above}/{name}") };
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                // Moved or deleted since the folder was read.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if meta.is_dir() {
                seen.folders.insert(path.clone(), stamp(&meta).modified);
                match walk(&entry.path(), &path, seen) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                }
            } else if meta.is_file() && !(name == PICTURE && above.ends_with(".parcad")) && !UNFINISHED.iter().any(|end| name.ends_with(end)) {
                seen.files.insert(path, stamp(&meta));
            }
        }
        Ok(())
    }
    let mut seen = Seen::default();
    match walk(root, "", &mut seen) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("reading {}: {e}", root.display())),
        _ => Ok(seen),
    }
}

/// What this server knows of a file it has read: as long as the stamp holds, so does the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Known {
    stamp: Stamp,
    settled: bool,
}

/// Whether a look finds just what is known, with nothing to read.
pub(super) fn is_known(seen: &Seen, folders: &BTreeMap<String, u64>, known: &BTreeMap<String, Known>) -> bool {
    seen.folders == *folders && seen.files.len() == known.len() && seen.files.iter().all(|(path, stamp)| known.get(path).is_some_and(|known| known.settled && known.stamp == *stamp))
}

/// A folder read against what was sent of it.
pub(super) struct Difference {
    pub(super) files: BTreeMap<String, Entry>,
    pub(super) folders: BTreeMap<String, u64>,
    pub(super) known: BTreeMap<String, Known>,
    /// The contents storage does not have yet, by name.
    pub(super) unsent: BTreeMap<String, Vec<u8>>,
    /// Whether a person would miss it.
    pub(super) weighty: bool,
    pub(super) any: bool,
}

/// Read what changed in `root` since `sent`, and make sure it is on the disk before storage hears of it:
/// after a power cut the disk must not have less than storage.
pub(super) fn difference(
    root: &Path,
    place: &str,
    seal: &Seal,
    sent: &BTreeMap<String, Entry>,
    sent_folders: &BTreeMap<String, u64>,
    known: &BTreeMap<String, Known>,
) -> Result<Difference, String> {
    let settled_before = nanos(SystemTime::now()).saturating_sub(SETTLES.as_nanos() as u64);
    let seen = look(root)?;
    let there: BTreeSet<&str> = sent.values().map(|entry| entry.blob.as_str()).collect();
    let mut now = Difference { files: BTreeMap::new(), folders: seen.folders, known: BTreeMap::new(), unsent: BTreeMap::new(), weighty: false, any: false };
    let mut touched = BTreeSet::new();
    for (path, stamp) in seen.files {
        if let (Some(entry), Some(before)) = (sent.get(&path), known.get(&path)) {
            if before.settled && before.stamp == stamp {
                now.files.insert(path.clone(), entry.clone());
                now.known.insert(path, *before);
                continue;
            }
        }
        let Some((bytes, stamp)) = read(&root.join(&path))? else { continue };
        let blob = seal.name(place, &bytes);
        let entry = Entry { blob: blob.clone(), size: bytes.len() as u64, modified: stamp.modified };
        if sent.get(&path).is_none_or(|before| before.blob != blob) {
            touched.insert(path.clone());
            now.weighty |= !follows(&path);
            if !there.contains(blob.as_str()) {
                now.unsent.insert(blob, bytes);
            }
        }
        now.known.insert(path.clone(), Known { stamp, settled: stamp.changed < settled_before });
        now.files.insert(path, entry);
    }
    let gone: Vec<&String> = sent.keys().filter(|path| !now.files.contains_key(*path)).collect();
    now.weighty |= gone.iter().any(|path| !follows(path));
    now.any = now.files != *sent || now.folders != *sent_folders;
    // Every folder on the way: one made just now is itself only a name in the one above.
    let on_the_way = |path: &'_ String| path.match_indices('/').map(|(at, _)| path[..at].to_string()).chain([String::new()]).collect::<Vec<_>>();
    let parents: BTreeSet<String> = touched.iter().chain(gone).flat_map(on_the_way).collect();
    for path in touched.iter().chain(&parents) {
        match std::fs::File::open(root.join(path)).and_then(|file| file.sync_all()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && cfg!(unix) => return Err(format!("putting {path} on the disk: {e}")),
            _ => {}
        }
    }
    Ok(now)
}

/// A file's bytes and the stamp they were read under; `None` once it is gone. Read again while it is being written.
fn read(at: &Path) -> Result<Option<(Vec<u8>, Stamp)>, String> {
    let once = || -> std::io::Result<Option<(Vec<u8>, Stamp)>> {
        let before = stamp(&std::fs::metadata(at)?);
        let bytes = std::fs::read(at)?;
        let after = stamp(&std::fs::metadata(at)?);
        Ok((before == after && bytes.len() as u64 == after.size).then_some((bytes, after)))
    };
    for _ in 0..50 {
        match once() {
            Ok(Some(read)) => return Ok(Some(read)),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("reading {}: {e}", at.display())),
        }
    }
    Err(format!("{} did not hold still long enough to be read", at.display()))
}

/// Give the folders under `root` their times back, the deepest first: a file put in a folder moves its time.
pub(super) fn set_times(root: &Path, folders: &BTreeMap<String, u64>) -> std::io::Result<()> {
    for (path, modified) in folders.iter().rev() {
        crate::storage::set_modified(&root.join(path), UNIX_EPOCH + Duration::from_nanos(*modified))?;
    }
    Ok(())
}
