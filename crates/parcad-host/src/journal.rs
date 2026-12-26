//! What changed in a saved part, when, and who changed it: read off the
//! versions `versions.rs` puts aside before each change, never recorded
//! beside them, so a change and its lines cannot disagree.
//!
//! A change is found between one kept version and the next, or the part as it
//! is saved now. Its time is the moment the older one was put aside.
//!
//! What stood on screen unsaved is kept in the same folder and was never the
//! part, so it is listed as itself and no change is measured from it.
//!
//! What a model does with it, measured: docs/PERCEPTION.md §43.

use crate::projects::{self, SOURCE};
use crate::versions::{self, By};
use std::collections::BTreeMap;

/// Every file of a part, `part.js` among them, by path.
type Files = BTreeMap<String, String>;

/// One change to a saved part.
#[derive(serde::Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct Change {
    /// The version just before this change, for read_project's `version` and restore_snapshot's `id`.
    pub before: String,
    /// When, in UTC, and how long ago.
    pub when: String,
    /// `user` in the window, `model` through a tool, or `both` where old changes were kept as one. Absent on one kept before this was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<By>,
    /// Not a change: text on screen that was never saved, kept as a model replaced it. `lines` are its own (`+`) against the part saved then.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unsaved: bool,
    /// The lines taken out (`-`) and put in (`+`), as `file:line`.
    pub lines: Vec<String>,
    /// How many more changed lines there are than `lines` shows.
    #[serde(skip_serializing_if = "is_zero")]
    pub more_lines: usize,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// Characters of changed lines in one list, newest changes first.
const LIST_CHARS: usize = 6_000;
/// Changed lines shown of one change, and characters of one line.
const LINES_SHOWN: usize = 12;
const LINE_CHARS: usize = 160;

/// Every change still known to `path`, newest first. Versions with nothing
/// between them, a screen put back as it was, are no change.
pub fn changes(path: &str, now_ms: u128) -> Result<Vec<Change>, String> {
    newest(path, now_ms, usize::MAX)
}

/// The newest change, for a reader of the part who did not ask for them all.
pub fn last_change(path: &str, now_ms: u128) -> Result<Option<Change>, String> {
    Ok(newest(path, now_ms, 1)?.into_iter().find(|change| !change.unsaved))
}

fn newest(path: &str, now_ms: u128, most: usize) -> Result<Vec<Change>, String> {
    let mut room = LIST_CHARS;
    let mut after = current(path)?;
    let mut found = Vec::new();
    for kept in versions::snapshots(path)? {
        if found.iter().filter(|change: &&Change| !change.unsaved).count() == most {
            break;
        }
        let before = version(path, &kept.id)?;
        // Text on screen that is the saved part's was no change when it was replaced.
        let unsaved = kept.stamp.is_some_and(|stamp| stamp.by.is_none()) && before != after;
        let change = if unsaved { between(&after, &before) } else { between(&before, &after) };
        if !unsaved {
            after = before;
        }
        if change.is_empty() {
            continue;
        }
        let total = change.len();
        let mut lines = Vec::new();
        for line in change.into_iter().take(LINES_SHOWN) {
            if line.len() > room {
                break;
            }
            room -= line.len();
            lines.push(line);
        }
        found.push(Change {
            when: when(kept.stamp.map_or_else(|| kept.id.parse().unwrap_or(0), |stamp| stamp.last), now_ms),
            before: kept.id,
            by: kept.stamp.and_then(|stamp| stamp.by),
            unsaved,
            more_lines: total - lines.len(),
            lines,
        });
    }
    Ok(found)
}

/// Every file of a kept version.
pub fn version(path: &str, id: &str) -> Result<Files, String> {
    // The script first: it refuses an id that is no version's before one is joined to a path.
    let script = versions::read_snapshot(path, id)?;
    let mut files = versions::read_snapshot_files(path, id)?;
    files.insert(SOURCE.to_string(), script);
    Ok(files)
}

fn current(path: &str) -> Result<Files, String> {
    let mut files = projects::modules(path)?;
    files.insert(SOURCE.to_string(), projects::read(path)?);
    Ok(files)
}

fn between<'a>(before: &'a Files, after: &'a Files) -> Vec<String> {
    let names: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    names
        .into_iter()
        .flat_map(|name| {
            let text = |files: &'a Files| files.get(name).map_or("", String::as_str);
            changed_lines(text(before), text(after))
                .into_iter()
                .map(move |(sign, number, line)| {
                    let shown: String = line.trim_end().chars().take(LINE_CHARS).collect();
                    format!("{name}:{number} {sign} {shown}")
                })
        })
        .collect()
}

/// The lines only one of two texts has, each numbered in its own text: the
/// ones taken out before the ones put in their place.
fn changed_lines<'a>(before: &'a str, after: &'a str) -> Vec<(char, usize, &'a str)> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (old_end, new_end) = (old.len() - tail, new.len() - tail);
    let (a, b) = (&old[head..old_end], &new[head..new_end]);
    let out = |at: usize| ('-', head + at + 1, a[at]);
    let put = |at: usize| ('+', head + at + 1, b[at]);
    // A rewrite this large is not read line by line, and the table is their product.
    if a.len().saturating_mul(b.len()) > 4_000_000 {
        return (0..a.len()).map(out).chain((0..b.len()).map(put)).collect();
    }
    // common[i][j]: the longest run of lines a[i..] and b[j..] share, in order.
    let width = b.len() + 1;
    let mut common = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i * width + j] = if a[i] == b[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let mut changed = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
        } else if i < a.len() && (j == b.len() || common[(i + 1) * width + j] >= common[i * width + j + 1]) {
            changed.push(out(i));
            i += 1;
        } else {
            changed.push(put(j));
            j += 1;
        }
    }
    changed
}

fn when(at_ms: u128, now_ms: u128) -> String {
    let at = (at_ms / 1000) as u64;
    let minutes = now_ms.saturating_sub(at_ms) / 60_000;
    let ago = match minutes {
        0..=59 => format!("{minutes} min ago"),
        60..=2_879 => format!("{} h ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1_440),
    };
    format!("{} {:02}:{:02} UTC, {ago}", crate::limits::date_of(at), at % 86_400 / 3_600, at % 3_600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::{tests::scoped, write, write_file};
    use crate::versions::{keep_for_user, keep_screen, now_ms, snapshot};

    const FIRST: &str = "const W = 40;\nconst HOLE = 3.4;\nreturn box(W, W, HOLE);\n";

    /// A model's change and then a person's are two changes, newest first,
    /// each with its own lines and its maker.
    #[test]
    fn each_change_has_its_lines_and_who_made_it() {
        scoped(|_| {
            write("plate", FIRST).unwrap();
            assert!(changes("plate", now_ms()).unwrap().is_empty(), "a new part has not changed");
            snapshot("plate", By::Model).unwrap();
            let second = FIRST.replace("W = 40", "W = 50");
            write("plate", &second).unwrap();
            let third = second.replace("HOLE = 3.4", "HOLE = 3.7");
            keep_for_user("plate", &third, &Files::new(), &[]).unwrap();
            write("plate", &third).unwrap();

            let found = changes("plate", now_ms()).unwrap();
            assert_eq!(found.len(), 2, "{found:?}");
            assert_eq!(found[0].lines, ["part.js:2 - const HOLE = 3.4;", "part.js:2 + const HOLE = 3.7;"]);
            assert_eq!((found[0].by, found[1].by), (Some(By::User), Some(By::Model)));
            assert_eq!(found[1].lines, ["part.js:1 - const W = 40;", "part.js:1 + const W = 50;"]);
            assert!(found[0].when.ends_with("UTC, 0 min ago"), "{}", found[0].when);
            assert_eq!(version("plate", &found[0].before).unwrap()[SOURCE], second);
            assert_eq!(last_change("plate", now_ms()).unwrap().as_ref(), Some(&found[0]));
        });
    }

    /// The saves of one sitting are one change; saving what is saved is none;
    /// and a model's change between two of them stands on its own.
    #[test]
    fn a_persons_saves_in_one_sitting_are_one_change() {
        scoped(|_| {
            write("plate", FIRST).unwrap();
            let save = |text: &str| {
                keep_for_user("plate", text, &Files::new(), &[]).unwrap();
                write("plate", text).unwrap();
            };
            save(FIRST);
            assert!(versions::snapshots("plate").unwrap().is_empty(), "nothing changed");
            for hole in ["3.5", "3.6", "3.7"] {
                save(&FIRST.replace("3.4", hole));
            }
            let found = changes("plate", now_ms()).unwrap();
            assert_eq!(found.len(), 1, "{found:?}");
            assert_eq!(found[0].lines, ["part.js:2 - const HOLE = 3.4;", "part.js:2 + const HOLE = 3.7;"]);

            snapshot("plate", By::Model).unwrap();
            let wider = FIRST.replace("3.4", "3.7").replace("40", "50");
            write("plate", &wider).unwrap();
            save(&wider.replace("3.7", "3.9"));
            let found = changes("plate", now_ms()).unwrap();
            assert_eq!(found.iter().map(|change| change.by.unwrap()).collect::<Vec<_>>(), [By::User, By::Model, By::User]);
        });
    }

    /// What a person typed and never saved is found again, and is not taken
    /// for a change to the part.
    #[test]
    fn a_screen_never_saved_is_listed_as_itself() {
        scoped(|_| {
            write("plate", FIRST).unwrap();
            keep_screen("plate", &FIRST.replace("3.4", "5"), &Files::new()).unwrap();
            assert_eq!(last_change("plate", now_ms()).unwrap(), None, "the part has not changed");
            let found = changes("plate", now_ms()).unwrap();
            assert_eq!((found.len(), found[0].unsaved, found[0].by), (1, true, None));
            assert_eq!(found[0].lines, ["part.js:2 - const HOLE = 3.4;", "part.js:2 + const HOLE = 5;"]);

            snapshot("plate", By::Model).unwrap();
            write("plate", &FIRST.replace("40", "50")).unwrap();
            let last = last_change("plate", now_ms()).unwrap().unwrap();
            assert_eq!((last.by, last.lines[1].as_str()), (Some(By::Model), "part.js:1 + const W = 50;"));
            assert_eq!(changes("plate", now_ms()).unwrap().len(), 2);
        });
    }

    /// A version kept with nothing changed after it belongs to whoever changes
    /// the part next.
    #[test]
    fn a_change_is_its_makers_though_the_version_was_kept_before() {
        scoped(|_| {
            write("plate", FIRST).unwrap();
            for _ in 0..2 {
                keep_screen("plate", FIRST, &Files::new()).unwrap();
            }
            snapshot("plate", By::Model).unwrap();
            let edited = FIRST.replace("3.4", "3.7");
            keep_for_user("plate", &edited, &Files::new(), &[]).unwrap();
            write("plate", &edited).unwrap();
            let found = changes("plate", now_ms()).unwrap();
            assert_eq!((found.len(), found[0].by), (1, Some(By::User)), "{found:?}");
        });
    }

    #[test]
    fn a_new_part_does_not_take_a_removed_ones_past() {
        scoped(|_| {
            for _ in 0..2 {
                write("plate", FIRST).unwrap();
                assert!(changes("plate", now_ms()).unwrap().is_empty());
                snapshot("plate", By::Model).unwrap();
                write("plate", &FIRST.replace("40", "50")).unwrap();
                assert_eq!(changes("plate", now_ms()).unwrap().len(), 1);
                projects::remove("plate").unwrap();
            }
        });
    }

    #[test]
    fn an_id_that_is_no_versions_is_refused_before_it_is_a_path() {
        scoped(|_| {
            write("plate", FIRST).unwrap();
            let refused = version("plate", "../../other").unwrap_err();
            assert!(refused.contains("has no snapshot"), "{refused}");
        });
    }

    /// A module made, changed or removed is in the change, under its name.
    #[test]
    fn a_change_covers_every_file() {
        scoped(|_| {
            write("plate", "import { W } from \"./lib.js\";\nreturn box(W, W, 2);\n").unwrap();
            write_file("plate", "lib.js", "export const W = 40;\n").unwrap();
            let edited = Files::from([("lib.js".to_string(), "export const W = 45;\n".to_string())]);
            let script = projects::read("plate").unwrap();
            keep_for_user("plate", &script, &edited, &[]).unwrap();
            write_file("plate", "lib.js", &edited["lib.js"]).unwrap();
            let found = changes("plate", now_ms()).unwrap();
            assert_eq!(found[0].lines, ["lib.js:1 - export const W = 40;", "lib.js:1 + export const W = 45;"]);
        });
    }

    #[test]
    fn lines_are_matched_around_what_moved() {
        let lines = |before: &str, after: &str| {
            changed_lines(before, after).into_iter().map(|(sign, at, line)| format!("{at}{sign}{line}")).collect::<Vec<_>>()
        };
        assert_eq!(lines("a\nb\nc\n", "a\nb\nc\n"), Vec::<String>::new());
        assert_eq!(lines("a\nb\nc\n", "a\nx\nb\nc\ny\n"), ["2+x", "5+y"]);
        assert_eq!(lines("a\nb\nc\nd\n", "a\nc\nD\n"), ["2-b", "4-d", "3+D"]);
        assert_eq!(lines("", "a\n"), ["1+a"]);
    }

    /// A list stays short enough to read, and says what it left out.
    #[test]
    fn a_long_history_says_what_it_leaves_out() {
        scoped(|_| {
            let text = |n: usize| (0..60).map(|i| format!("const A{i} = {}; // {}\n", i * n, "x".repeat(90))).collect::<String>();
            write("plate", &text(1)).unwrap();
            for n in 2..12 {
                snapshot("plate", By::Model).unwrap();
                write("plate", &text(n)).unwrap();
            }
            let found = changes("plate", now_ms()).unwrap();
            assert_eq!(found.len(), 10);
            assert_eq!(found[0].lines.len(), LINES_SHOWN);
            assert_eq!(found[0].lines.len() + found[0].more_lines, 118);
            assert!(found[9].lines.is_empty() && found[9].more_lines == 118, "the oldest are counted only");
            assert!(serde_json::to_string(&found).unwrap().len() < 8_000);
        });
    }
}
