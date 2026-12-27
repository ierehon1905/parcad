//! What the check has spent this day and this month, by UTC, and nothing of what it was spent on.

use super::put;
use crate::limits::date_of;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Claude Opus 5.6, in millionths of a dollar a token: https://platform.claude.com/docs/en/about-claude/pricing
const INPUT: u64 = 4;
const OUTPUT: u64 = 20;

/// Beside the accounts and not in `.shares`, whose sweep removes what names no account.
const FILE: &str = ".checks.json";

/// Millionths of a dollar.
pub type Micro = u64;

/// Tokens as the service counts them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

impl Tokens {
    pub fn cost(self) -> Micro {
        self.input * INPUT + self.output * OUTPUT
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Caps {
    pub day: Micro,
    pub month: Micro,
}

/// Which of the two sums is spent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Over {
    Day,
    Month,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// `YYYY-MM-DD`, the day `day_micro` is of.
    day: String,
    day_micro: Micro,
    month_micro: Micro,
    /// The day or the month whose end of money the developer was told of.
    #[serde(default)]
    told: String,
}

pub(super) struct Money {
    at: PathBuf,
    pub(super) caps: Caps,
    kept: Kept,
}

fn month(day: &str) -> &str {
    day.get(..7).unwrap_or_default()
}

impl Money {
    /// The sums in `tenants`, or none yet. A file that cannot be read is refused: taking it for an empty one would spend the month twice.
    pub(super) fn open(tenants: &Path, caps: Caps) -> Result<Money, String> {
        let at = tenants.join(FILE);
        let kept = match std::fs::read_to_string(&at) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} does not read as the sums spent ({e}): correct it, or delete it to count from nothing", at.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Kept::default(),
            Err(e) => return Err(format!("reading {}: {e}", at.display())),
        };
        Ok(Money { at, caps, kept })
    }

    fn turn_to(&mut self, now: u64) {
        let today = date_of(now);
        if self.kept.day == today {
            return;
        }
        if month(&self.kept.day) != month(&today) {
            self.kept.month_micro = 0;
        }
        self.kept.day_micro = 0;
        self.kept.day = today;
    }

    fn keep(&self) -> Result<(), String> {
        put(&self.at, &serde_json::to_string(&self.kept).map_err(|e| format!("encoding the sums spent: {e}"))?)
    }

    /// Count `most` as spent before it is, unless it could go over a cap.
    pub(super) fn reserve(&mut self, now: u64, most: Micro) -> Result<Result<(), Over>, String> {
        self.turn_to(now);
        if self.kept.month_micro + most > self.caps.month {
            return Ok(Err(Over::Month));
        }
        if self.kept.day_micro + most > self.caps.day {
            return Ok(Err(Over::Day));
        }
        self.kept.day_micro += most;
        self.kept.month_micro += most;
        self.keep()?;
        Ok(Ok(()))
    }

    /// What was reserved `then` cost `spent`. A call that ends after midnight leaves the new day as it is.
    pub(super) fn settle(&mut self, then: u64, most: Micro, spent: Micro) -> Result<(), String> {
        let day = date_of(then);
        let corrected = |sum: Micro| (sum + spent).saturating_sub(most);
        if self.kept.day == day {
            self.kept.day_micro = corrected(self.kept.day_micro);
        }
        if month(&self.kept.day) == month(&day) {
            self.kept.month_micro = corrected(self.kept.month_micro);
        }
        self.keep()
    }

    fn period(&self, over: Over) -> &str {
        match over {
            Over::Day => &self.kept.day,
            Over::Month => month(&self.kept.day),
        }
    }

    pub(super) fn told(&self, over: Over) -> bool {
        self.kept.told == self.period(over)
    }

    pub(super) fn tell(&mut self, over: Over) -> Result<(), String> {
        self.kept.told = self.period(over).to_string();
        self.keep()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOLLAR: Micro = 1_000_000;
    /// 2026-12-31 12:00 UTC.
    const NOON: u64 = 1_798_718_400;
    const NEXT_DAY: u64 = NOON + 86_400;

    fn folder(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("parcad-check-money-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        at
    }

    #[test]
    fn a_sum_outlives_the_process_and_ends_with_its_day_and_its_month() {
        let at = folder("sums");
        let caps = Caps { day: DOLLAR, month: 2 * DOLLAR };
        let mut money = Money::open(&at, caps).unwrap();
        assert_eq!(date_of(NOON), "2026-12-31");
        assert_eq!(money.reserve(NOON, DOLLAR * 9 / 10).unwrap(), Ok(()));
        assert_eq!(money.reserve(NOON, DOLLAR / 5).unwrap(), Err(Over::Day), "what may be spent counts as spent");
        money.settle(NOON, DOLLAR * 9 / 10, DOLLAR / 10).unwrap();

        let mut again = Money::open(&at, caps).unwrap();
        assert_eq!((again.kept.day_micro, again.kept.month_micro), (DOLLAR / 10, DOLLAR / 10));
        assert_eq!(again.reserve(NEXT_DAY, DOLLAR).unwrap(), Ok(()), "a new day, and here a new month");
        assert_eq!(again.kept.month_micro, DOLLAR);
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn a_call_over_midnight_is_taken_off_the_month_and_not_off_the_new_day() {
        let at = folder("midnight");
        const BEFORE: u64 = NOON - 86_400;
        let mut money = Money::open(&at, Caps { day: DOLLAR, month: 2 * DOLLAR }).unwrap();
        money.reserve(BEFORE, DOLLAR / 2).unwrap().unwrap();
        money.reserve(NOON, DOLLAR / 2).unwrap().unwrap();
        money.settle(BEFORE, DOLLAR / 2, DOLLAR / 10).unwrap();
        assert_eq!((money.kept.day_micro, money.kept.month_micro), (DOLLAR / 2, DOLLAR * 6 / 10));
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn sums_nobody_can_read_are_not_taken_for_none() {
        let at = folder("torn");
        std::fs::write(at.join(FILE), "{").unwrap();
        let refused = Money::open(&at, Caps { day: DOLLAR, month: DOLLAR }).err().unwrap();
        assert!(refused.contains("delete it"), "{refused}");
        let _ = std::fs::remove_dir_all(&at);
    }
}
