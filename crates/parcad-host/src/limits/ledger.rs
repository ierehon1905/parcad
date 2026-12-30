//! What an account has spent of its budgets, kept across restarts.

use std::path::Path;

use super::{date_of, next_day, next_month, unix_now, Account, Limited, Limits, Purse};

/// What an account spent, by UTC day and month: what a restart must not
/// forget. Kept as `.usage.json` at the account's root, which the parts
/// picker walks past and storage does not count.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Ledger {
    pub(super) day: String,
    pub(super) day_ms: u64,
    pub(super) month: String,
    pub(super) month_ms: u64,
    pub(super) exports: u32,
    /// What our page in a chat spent that day; a ledger from before 0.0.90 has none.
    #[serde(default)]
    pub(super) page_ms: u64,
}

pub const LEDGER: &str = ".usage.json";

impl Ledger {
    fn read(root: &Path) -> Option<Ledger> {
        serde_json::from_str(&std::fs::read_to_string(root.join(LEDGER)).ok()?).ok()
    }

    fn write(&self, root: &Path) -> std::io::Result<()> {
        let partial = root.join(".usage.json.partial");
        std::fs::write(&partial, serde_json::to_vec(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(&partial, root.join(LEDGER))
    }

    pub(super) fn roll(&mut self, now: u64) {
        let day = date_of(now);
        let month = day[..7].to_string();
        if self.day != day {
            self.day = day;
            self.day_ms = 0;
            self.page_ms = 0;
            self.exports = 0;
        }
        if self.month != month {
            self.month = month;
            self.month_ms = 0;
        }
    }
}

/// An account's spending so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spent {
    pub build_seconds_today: u64,
    pub build_seconds_this_month: u64,
    pub page_seconds_today: u64,
    pub exports_today: u32,
}

impl Account {
    pub(super) fn within_budget(&self, root: &Path, limits: &Limits, purse: Purse, now: u64) -> Result<(), Limited> {
        let (day_ms, month_ms, page_ms) = self.ledger(root, now, |ledger| (ledger.day_ms, ledger.month_ms, ledger.page_ms));
        if purse == Purse::Page {
            return match limits.page_seconds_per_day {
                Some(max) if page_ms >= max * 1000 => Err(Limited::page_spent(max, next_day(now) - now)),
                _ => Ok(()),
            };
        }
        if let Some(max) = limits.build_seconds_per_day {
            if day_ms >= max * 1000 {
                return Err(Limited::day_spent(max, next_day(now) - now));
            }
        }
        if let Some(max) = limits.build_seconds_per_month {
            if month_ms >= max * 1000 {
                let reset = next_month(now);
                return Err(Limited::month_spent(max, &date_of(reset), reset - now));
            }
        }
        Ok(())
    }

    pub(super) fn exports_left(&self, root: &Path, limits: &Limits, now: u64) -> Result<(), Limited> {
        let Some(max) = limits.exports_per_day else {
            return Ok(());
        };
        let made = self.ledger(root, now, |ledger| ledger.exports);
        if made >= max {
            return Err(Limited::exports_spent(max, next_day(now) - now));
        }
        Ok(())
    }

    /// Change the account's ledger as its folder has it now, rolled over to
    /// `now`'s day and month, and keep it on disk when `change` changed it.
    pub(super) fn ledger<T>(&self, root: &Path, now: u64, change: impl FnOnce(&mut Ledger) -> T) -> T {
        let mut ledger = self.usage.lock().unwrap_or_else(|e| e.into_inner());
        let ledger = &mut *ledger;
        let _held = crate::folder_lock::hold(root);
        if let Some(kept) = Ledger::read(root) {
            *ledger = kept;
        }
        ledger.roll(now);
        let before = ledger.clone();
        let out = change(ledger);
        // A guest who has saved nothing has no folder, and what they spend is counted for all guests together (`guests.rs`).
        let passing = !root.is_dir() && root.file_name().is_some_and(|name| name.to_string_lossy().starts_with("g-"));
        if *ledger != before && !passing {
            if let Err(e) = ledger.write(root) {
                eprintln!("parcad: keeping the account's usage at {}: {e}", root.display());
            }
        }
        out
    }

    /// What the account has spent today and this month, as `list_projects`
    /// reports it.
    pub fn spent(&self, root: &Path) -> Spent {
        let now = unix_now();
        self.ledger(root, now, |ledger| Spent {
            build_seconds_today: ledger.day_ms / 1000,
            build_seconds_this_month: ledger.month_ms / 1000,
            page_seconds_today: ledger.page_ms / 1000,
            exports_today: ledger.exports,
        })
    }
}

/// How much of a limit, in percent, is nearly all of it. The most anybody spent of a day before 27 December 2026 was 57.
const NEARLY: u64 = 80;

/// The limits an account that spent `(day_ms, month_ms)` has nearly used up, as the totals name them.
pub(super) fn nearly_spent((day_ms, month_ms): (u64, u64), limits: &Limits) -> impl Iterator<Item = &'static str> {
    let near = |spent_ms: u64, max: Option<u64>| max.is_some_and(|max| spent_ms * 100 >= max * 1000 * NEARLY);
    let day = near(day_ms, limits.build_seconds_per_day).then_some("near_build_seconds_per_day");
    let month = near(month_ms, limits.build_seconds_per_month).then_some("near_build_seconds_per_month");
    day.into_iter().chain(month)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::super::tests::{ask, runtime};
    use super::super::{admit, enter, kernel_ran, Kind};
    use super::*;
    use crate::tenant::tests::{fresh_root, hosted_with};

    /// What our page builds is spent from a purse of its own: neither uses up the other's day, and a ledger written
    /// before there were two still says what the account spent.
    #[test]
    fn the_page_spends_its_own_purse_and_never_the_accounts() {
        let tenants = fresh_root("limits");
        let mut limits = Limits::hosted();
        limits.build_seconds_per_day = Some(100);
        limits.page_seconds_per_day = Some(1);
        limits.repeats = None;
        let a = hosted_with("a", &tenants, limits, None);
        let today = date_of(unix_now());
        std::fs::write(a.root.join(LEDGER), format!(r#"{{"day":"{today}","day_ms":7000,"month":"{}","month_ms":9000,"exports":2}}"#, &today[..7])).unwrap();
        let spent = || a.account.spent(&a.root);
        assert_eq!((spent().build_seconds_today, spent().build_seconds_this_month, spent().page_seconds_today, spent().exports_today), (7, 9, 0, 2));
        runtime().block_on(async {
            let drawn = admit(&a, &ask("view_part", Kind::Build)).await.expect("the page draws");
            enter(Some(drawn.clone()), kernel_ran);
            std::thread::sleep(Duration::from_millis(1_050));
            drop(drawn);
            assert_eq!((spent().build_seconds_today, spent().build_seconds_this_month, spent().page_seconds_today), (7, 9, 1));

            let refused = admit(&a, &ask("view_part", Kind::Build)).await.unwrap_err();
            assert_eq!(refused.name, "page_seconds_per_day");
            assert!(refused.sentence.contains("have used all 1 s they may spend each day") && refused.sentence.contains("The part is saved"), "{}", refused.sentence);
            drop(admit(&a, &ask("evaluate_part", Kind::Build)).await.expect("the person's own day is untouched"));

            a.account.ledger(&a.root, unix_now(), |ledger| (ledger.day_ms, ledger.month_ms, ledger.page_ms) = (100_000, 1 << 40, 0));
            assert_eq!(admit(&a, &ask("evaluate_part", Kind::Build)).await.unwrap_err().name, "build_seconds_per_day");
            drop(admit(&a, &ask("view_part", Kind::Build)).await.expect("and a spent day still shows its parts"));
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// Two servers beside each other charge one account, and neither forgets what the other did.
    #[cfg(unix)]
    #[test]
    fn two_servers_charge_one_ledger() {
        let tenants = fresh_root("limits");
        let servers = [(); 2].map(|()| hosted_with("a", &tenants, Limits::hosted(), None));
        std::thread::scope(|scope| {
            for a in &servers {
                scope.spawn(move || (0..200).for_each(|_| a.account.ledger(&a.root, unix_now(), |ledger| ledger.exports += 1)));
            }
        });
        assert!(servers.iter().all(|a| a.account.spent(&a.root).exports_today == 400));
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// An account near its day or month is counted once, by which it is, before it is refused anything.
    #[test]
    fn an_account_near_its_limit_is_counted_before_it_is_refused() {
        let limits = Limits { build_seconds_per_day: Some(100), build_seconds_per_month: Some(1_000), ..Limits::hosted() };
        let near = |day_s: u64, month_s: u64| nearly_spent((day_s * 1000, month_s * 1000), &limits).collect::<Vec<_>>();
        assert!(near(79, 799).is_empty());
        assert_eq!(near(80, 80), ["near_build_seconds_per_day"]);
        assert_eq!(near(0, 800), ["near_build_seconds_per_month"]);
        assert!(nearly_spent((u64::MAX / 1000, 0), &Limits::local()).next().is_none(), "no limit is never near");

        let tenants = fresh_root("limits");
        let dir = tenants.join("stats");
        let stats = Arc::new(crate::stats::Stats::open(&dir).unwrap());
        let mut a = Arc::into_inner(hosted_with("a", &tenants, limits, None)).unwrap();
        a.stats = Some(stats);
        let a = Arc::new(a);
        a.account.ledger(&a.root, unix_now(), |ledger| ledger.day_ms = 90_000);
        runtime().block_on(async {
            for _ in 0..2 {
                let built = admit(&a, &ask("evaluate_part", Kind::Build)).await.unwrap();
                enter(Some(built.clone()), kernel_ran);
                std::thread::sleep(Duration::from_millis(3));
            }
        });
        let day = crate::stats::read(&dir).unwrap().pop().unwrap();
        assert_eq!(day.people_by_trouble, std::collections::BTreeMap::from([("near_build_seconds_per_day".to_string(), 1)]));
        let _ = std::fs::remove_dir_all(&tenants);
    }
}
