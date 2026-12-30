//! The versions of a part kept before each change: what they are, when one is
//! put aside, which stay, and where. `journal.rs` reads the changes off them.

use crate::projects::{collect_files, create_dir, dir, modules, read, safe, write_file_at};
use crate::tenant;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Earlier scripts, kept before something replaced them: `.history/<path>/`,
/// one file per version named by its Unix time in milliseconds. At the root
/// rather than in the bundle so a loose `.js` has history too.
const HISTORY: &str = ".history";
/// The extension of the [`Stamp`] beside a version.
const BY: &str = "by";

/// Why a version was kept: who was about to change the part, and when; or
/// that it is what stood on screen unsaved, and was never the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// `None` for a screen never saved.
    pub by: Option<By>,
    /// When the change began, in Unix milliseconds.
    pub at: u128,
    /// When it was last carried on.
    pub last: u128,
}

impl Stamp {
    fn text(self) -> String {
        format!("{} {} {}", self.by.map_or("screen", By::word), self.at, self.last)
    }

    fn read(text: &str) -> Option<Stamp> {
        let mut words = text.split_whitespace();
        let word = words.next()?;
        let by = By::read(word);
        (by.is_some() || word == "screen").then_some(())?;
        let at = words.next()?.parse().ok()?;
        // 0.0.65 wrote no end.
        let last = words.next().map_or(Some(at), |last| last.parse().ok())?;
        Some(Stamp { by, at, last })
    }

    /// This change with a later one taken into it.
    fn with(self, later: Stamp) -> Stamp {
        Stamp {
            by: if self.by == later.by { self.by } else { Some(By::Both) },
            at: self.at,
            last: self.last.max(later.last),
        }
    }
}

/// Who made a change: a person saving in a window, a model through a tool, or
/// each some of it, where changes of one day or week were kept as one
/// ([`thinned`]). Documented here because a schema spells out documented
/// variants one by one, and a model reads every character of it.
#[derive(serde::Serialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum By {
    User,
    Model,
    Both,
}

impl By {
    fn word(self) -> &'static str {
        match self {
            By::User => "user",
            By::Model => "model",
            By::Both => "both",
        }
    }

    fn read(word: &str) -> Option<By> {
        [By::User, By::Model, By::Both].into_iter().find(|by| by.word() == word)
    }
}

/// One kept version of a project's script.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// The id to restore it by: its Unix time in milliseconds.
    pub id: String,
    /// The file, which is plain JavaScript.
    pub path: String,
    /// `None` on one from before 0.0.65.
    pub stamp: Option<Stamp>,
}

fn history_dir(path: &str) -> Result<PathBuf, String> {
    safe(path)?;
    Ok(dir().join(HISTORY).join(path))
}

/// Keep the project's script as it is on disk, before a save replaces it.
/// `None` when there is nothing yet to keep.
pub fn snapshot(path: &str, by: By) -> Result<Option<String>, String> {
    match read(path) {
        Ok(script) => keep(path, &script, &modules(path).unwrap_or_default(), Some(by), now_ms()).map(Some),
        Err(_) => Ok(None),
    }
}

/// A window saves whenever the editor loses the caret, so a person's saves are
/// one change until they pause this long, or have been at it for [`LONGEST_MS`].
const PAUSE_MS: u128 = 10 * 60 * 1000;
const LONGEST_MS: u128 = 60 * 60 * 1000;

/// Keep the project as it is on disk before a window saves `script`, the
/// `files` beside it and the `removed` ones over it, unless that changes
/// nothing or carries on the change the person is making.
pub fn keep_for_user(path: &str, script: &str, files: &BTreeMap<String, String>, removed: &[String]) -> Result<(), String> {
    keep_for_user_at(path, script, files, removed, now_ms())
}

fn keep_for_user_at(path: &str, script: &str, files: &BTreeMap<String, String>, removed: &[String], now: u128) -> Result<(), String> {
    let Ok(saved) = read(path) else { return Ok(()) };
    let modules = modules(path)?;
    let same = saved == script && files.iter().all(|(file, text)| modules.get(file) == Some(text)) && !removed.iter().any(|file| modules.contains_key(file));
    if same {
        return Ok(());
    }
    let open = snapshots(path)?.into_iter().next().and_then(|newest| Some((newest.id, newest.stamp?)));
    match open {
        Some((id, stamp)) if stamp.by == Some(By::User) && now.saturating_sub(stamp.last) < PAUSE_MS && now.saturating_sub(stamp.at) < LONGEST_MS => {
            write_stamp(&history_dir(path)?, &id, Stamp { last: now, ..stamp })
        }
        _ => keep(path, &saved, &modules, Some(By::User), now).map(|_| ()),
    }
}

/// Keep what stands on screen before an agent replaces it. Text that is the
/// saved part's is kept as that, unstamped by anyone's change of it.
pub fn keep_screen(path: &str, script: &str, files: &BTreeMap<String, String>) -> Result<String, String> {
    keep(path, script, files, None, now_ms())
}

pub fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Keep a script as a version of `path`, before `by` changes it, or as a
/// screen never saved. A script identical to the newest version is not kept
/// twice: nothing changed since, so whoever changes it now is who it is
/// stamped with.
fn keep(path: &str, script: &str, modules: &BTreeMap<String, String>, by: Option<By>, now: u128) -> Result<String, String> {
    let dir = history_dir(path)?;
    let kept = snapshots(path)?;
    if let Some(newest) = kept.first() {
        let same_script = std::fs::read_to_string(snapshot_file(&dir, newest)).is_ok_and(|text| text == script);
        if same_script && read_snapshot_files(path, &newest.id).is_ok_and(|kept| kept == *modules) {
            if by.is_some() {
                write_stamp(&dir, &newest.id, Stamp { by, at: now, last: now })?;
            }
            return Ok(newest.path.clone());
        }
    }
    create_dir(&dir)?;
    let newest = kept
        .first()
        .and_then(|s| s.id.parse::<u128>().ok())
        .unwrap_or(0);
    let id = now.max(newest + 1);
    let file = dir.join(format!("{id}.js"));
    for (name, text) in modules {
        let at = dir.join(id.to_string()).join(name);
        if let Some(parent) = at.parent() {
            create_dir(parent)?;
        }
        write_file_at(&at, text)?;
    }
    write_stamp(&dir, &id.to_string(), Stamp { by, at: now, last: now })?;
    write_file_at(&file, script)?;
    thin(&dir, &snapshots(path)?);
    Ok(tenant::shown(&file))
}

fn write_stamp(history: &Path, id: &str, stamp: Stamp) -> Result<(), String> {
    write_file_at(&history.join(format!("{id}.{BY}")), &stamp.text())
}

/// The newest versions, all kept.
const RECENT: usize = 25;
/// Behind them one for each day anything changed, then one for each week:
/// fifty in all, the most the hosted privacy notice says are kept.
const DAYS: usize = 15;
const WEEKS: usize = 10;
const DAY_MS: u128 = 86_400_000;

/// Which of `kept`, newest first, stay. Of a day's or a week's the oldest
/// does, which is the part as it stood before any of that day's changes. Text
/// never saved stays only among the newest.
fn thinned(kept: &[(u128, bool)]) -> Vec<bool> {
    let mut stays: Vec<bool> = (0..kept.len()).map(|at| at < RECENT).collect();
    // The index of the oldest seen so far of each day, then of each week, newest first.
    let mut days: Vec<(u128, usize)> = Vec::new();
    let mut weeks: Vec<(u128, usize)> = Vec::new();
    for (at, &(id, unsaved)) in kept.iter().enumerate().skip(RECENT) {
        if unsaved {
            continue;
        }
        let day = id / DAY_MS;
        let (spans, span, most) = match days.last() {
            Some((last, _)) if *last != day && days.len() == DAYS => (&mut weeks, (day + 3) / 7, WEEKS),
            _ => (&mut days, day, DAYS),
        };
        let room = spans.len() < most;
        match spans.last_mut() {
            Some((last, oldest)) if *last == span => *oldest = at,
            _ if room => spans.push((span, at)),
            _ => {}
        }
    }
    for (_, at) in days.into_iter().chain(weeks) {
        stays[at] = true;
    }
    stays
}

/// Drop what [`thinned`] does not keep, each into the version before it: the
/// change read there then covers both, so its stamp says who made either. Best
/// effort: a version too many is no harm.
fn thin(history: &Path, kept: &[Snapshot]) {
    let unsaved = |version: &Snapshot| version.stamp.is_some_and(|stamp| stamp.by.is_none());
    let stays = thinned(&kept.iter().map(|version| (version.id.parse().unwrap_or(0), unsaved(version))).collect::<Vec<_>>());
    let mut later: Vec<Option<Stamp>> = Vec::new();
    for (version, stays) in kept.iter().zip(stays) {
        // The script is the version: one that will not go stays with all it has.
        if !stays && std::fs::remove_file(snapshot_file(history, version)).is_ok() {
            if !unsaved(version) {
                later.push(version.stamp);
            }
            let _ = std::fs::remove_file(history.join(format!("{}.{BY}", version.id)));
            let _ = std::fs::remove_dir_all(history.join(&version.id));
        } else if !unsaved(version) && !later.is_empty() {
            let whole = later.drain(..).try_fold(version.stamp, |whole, stamp| Some(Some(whole?.with(stamp?)))).flatten();
            let _ = match whole {
                Some(stamp) => write_stamp(history, &version.id, stamp).ok(),
                // One from before versions were stamped: nobody is better than half of who it was.
                None => std::fs::remove_file(history.join(format!("{}.{BY}", version.id))).ok(),
            };
        }
    }
}

/// The other files kept with a version, by path; empty for a project of one file.
pub fn read_snapshot_files(path: &str, id: &str) -> Result<BTreeMap<String, String>, String> {
    let folder = history_dir(path)?.join(id);
    let mut found = Vec::new();
    collect_files(&folder, "", 0, &mut found);
    found
        .into_iter()
        .map(|file| {
            std::fs::read_to_string(folder.join(&file))
                .map(|text| (file.clone(), text))
                .map_err(|e| format!("reading {file} of snapshot {id}: {e}"))
        })
        .collect()
}

/// Where a kept version is on disk; its `path` is the shown one.
fn snapshot_file(history: &Path, snapshot: &Snapshot) -> PathBuf {
    history.join(format!("{}.js", snapshot.id))
}

/// Every kept version of a project, newest first.
pub fn snapshots(path: &str) -> Result<Vec<Snapshot>, String> {
    let dir = history_dir(path)?;
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut out: Vec<(u128, Snapshot)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file = entry.path();
            let id = file.file_name()?.to_str()?.strip_suffix(".js")?.to_string();
            let order = id.parse::<u128>().ok()?;
            let stamp = std::fs::read_to_string(dir.join(format!("{id}.{BY}"))).ok().and_then(|text| Stamp::read(&text));
            Some((order, Snapshot { id, path: tenant::shown(&file), stamp }))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out.into_iter().map(|(_, s)| s).collect())
}

/// One kept version's script.
pub fn read_snapshot(path: &str, id: &str) -> Result<String, String> {
    let found = snapshots(path)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| {
            format!("{path:?} has no snapshot {id:?}; list_snapshots gives the ids that exist")
        })?;
    std::fs::read_to_string(snapshot_file(&history_dir(path)?, &found))
        .map_err(|e| format!("reading {}: {e}", found.path))
}

/// Take over the versions that `from` keeps of `named`, for the part come from there as `to`. One that stays behind
/// costs the history, never the part.
pub(crate) fn brought_in(from: &Path, named: &str, to: &str) {
    let Ok(target) = history_dir(to) else { return };
    let _ = target.parent().map(std::fs::create_dir_all);
    let _ = std::fs::rename(from.join(HISTORY).join(named), target);
}

/// The versions of a removed part go with it, beside it in the trash: left
/// behind, they would be the past of the next part given its name. Best effort,
/// since the part itself is already there.
pub fn to_trash(path: &str, removed: &Path) {
    let Ok(history) = history_dir(path) else { return };
    if !history.is_dir() {
        return;
    }
    let mut beside = removed.as_os_str().to_owned();
    beside.push(HISTORY);
    let beside = PathBuf::from(beside);
    match std::fs::rename(&history, &beside) {
        Ok(()) => crate::storage::touch(&beside),
        Err(e) => eprintln!("parcad: moving the versions of {path:?} to the trash: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::{tests::scoped, write};

    const MIN: u128 = 60_000;
    const NONE: &BTreeMap<String, String> = &BTreeMap::new();

    /// A person saving `text` at `at`, as a window does.
    fn saves(text: &str, at: u128) {
        keep_for_user_at("plate", text, NONE, &[], at).unwrap();
        write("plate", text).unwrap();
    }

    /// A pause ends a change, not the clock: saves a few minutes apart are one
    /// however many ten minutes they cross, until the hour is up.
    #[test]
    fn a_change_ends_at_a_pause_or_after_an_hour() {
        scoped(|_| {
            write("plate", "0").unwrap();
            let start = 1_797_000_000_000;
            for save in 0..6 {
                saves(&format!("a{save}"), start + save * 9 * MIN);
            }
            let kept = snapshots("plate").unwrap();
            assert_eq!(kept.len(), 1, "45 minutes with no pause of ten");
            let stamp = kept[0].stamp.unwrap();
            assert_eq!((stamp.at, stamp.last), (start, start + 45 * MIN));

            saves("b", start + 56 * MIN);
            assert_eq!(snapshots("plate").unwrap().len(), 2, "eleven minutes later is another");
            for save in 1..9 {
                saves(&format!("c{save}"), start + (56 + save * 9) * MIN);
            }
            assert_eq!(snapshots("plate").unwrap().len(), 3, "and an hour is the most one takes");
        });
    }

    #[test]
    fn a_stamp_reads_back_and_one_with_no_end_is_a_moment() {
        for by in [Some(By::User), Some(By::Model), Some(By::Both), None] {
            let stamp = Stamp { by, at: 5, last: 9 };
            assert_eq!(Stamp::read(&stamp.text()), Some(stamp));
        }
        assert_eq!(Stamp::read("user 5"), Some(Stamp { by: Some(By::User), at: 5, last: 5 }));
        for broken in ["", "user", "somebody 5", "user five", "user 5 six"] {
            assert_eq!(Stamp::read(broken), None, "{broken:?}");
        }
    }

    /// The newest stay whole, then a version a day and a version a week, each
    /// the oldest of its span; never over fifty, and thinning again keeps them.
    #[test]
    fn old_versions_thin_to_a_day_and_a_week() {
        let now = 20_808 * DAY_MS + DAY_MS / 2;
        let hourly: Vec<(u128, bool)> = (0..24 * 120).map(|hour| (now - hour * 60 * MIN, false)).collect();
        let keep = |versions: &[(u128, bool)]| -> Vec<(u128, bool)> {
            versions.iter().zip(thinned(versions)).filter(|(_, stays)| *stays).map(|(version, _)| *version).collect()
        };
        let kept = keep(&hourly);
        assert_eq!(kept.len(), RECENT + DAYS + WEEKS);
        assert_eq!(kept[..RECENT], hourly[..RECENT]);
        assert!(kept[RECENT..RECENT + DAYS].iter().all(|(id, _)| id % DAY_MS == 0), "each day's first");
        let ages: Vec<u128> = kept[RECENT + DAYS..].iter().map(|(id, _)| (now - id) / DAY_MS).collect();
        assert!(ages.windows(2).all(|pair| pair[1] - pair[0] == 7), "then a week apart: {ages:?}");
        assert_eq!(keep(&kept), kept, "what was thinned stays");

        let busy: Vec<(u128, bool)> = (0..200).map(|minute| (now - minute * MIN, false)).chain([(now - 30 * DAY_MS, false)]).collect();
        assert_eq!(keep(&busy).last(), busy.last(), "a busy day does not push out last month");
        let typed: Vec<(u128, bool)> = (0..60).map(|minute| (now - minute * MIN, true)).collect();
        assert_eq!(keep(&typed).len(), RECENT, "text never saved is kept while it is recent");
    }

    /// A version whose script will not be removed keeps its other files too.
    #[test]
    fn a_version_that_will_not_go_stays_whole() {
        scoped(|_| {
            write("plate", "0").unwrap();
            let modules = BTreeMap::from([("lib.js".to_string(), "export const W = 1;".to_string())]);
            for change in 0..RECENT as u128 + 1 {
                keep("plate", &change.to_string(), &modules, Some(By::User), 20_700 * DAY_MS + change * MIN).unwrap();
            }
            let history = history_dir("plate").unwrap();
            let mut kept = snapshots("plate").unwrap();
            let stuck = kept[RECENT].clone();
            // A folder in its place is what remove_file refuses on every system.
            std::fs::remove_file(snapshot_file(&history, &stuck)).unwrap();
            std::fs::create_dir(snapshot_file(&history, &stuck)).unwrap();
            let older = Snapshot { id: (stuck.id.parse::<u128>().unwrap() - 1).to_string(), ..stuck.clone() };
            std::fs::write(snapshot_file(&history, &older), "older").unwrap();
            kept.push(older);
            thin(&history, &kept);
            assert!(history.join(&stuck.id).join("lib.js").is_file() && history.join(format!("{}.{BY}", stuck.id)).is_file());
        });
    }

    /// Versions dropped from between two leave one change, made by whoever
    /// made any of it and ending when the last did.
    #[test]
    fn a_thinned_change_is_everyones_who_made_it() {
        scoped(|_| {
            let first = 20_700 * DAY_MS;
            write("plate", "0").unwrap();
            for change in 0..30u128 {
                let by = if change % 2 == 0 { By::User } else { By::Model };
                let text = read("plate").unwrap();
                keep("plate", &text, NONE, Some(by), first + change * 60 * MIN / 2).unwrap();
                write("plate", &format!("{}", change + 1)).unwrap();
            }
            let kept = snapshots("plate").unwrap();
            assert_eq!(kept.len(), RECENT + 1);
            let oldest = kept.last().unwrap();
            assert_eq!(read_snapshot("plate", &oldest.id).unwrap(), "0", "the part before the day's changes");
            let stamp = oldest.stamp.unwrap();
            assert_eq!((stamp.by, stamp.at, stamp.last), (Some(By::Both), first, first + 4 * 30 * MIN));
            let history = history_dir("plate").unwrap();
            assert_eq!(std::fs::read_dir(&history).unwrap().count(), 2 * kept.len(), "nothing of the dropped is left");
        });
    }
}
