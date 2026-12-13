//! A hosted server's daily totals, and nothing that names anyone: calls by
//! tool, builds and the seconds they took, failures by kind and by tool and
//! cause, the kernel's refusals by the op refused, the builds stopped at the
//! time limit by what they were on, refusals by limit and by
//! the tool or route refused, and how many accounts were new, active, got a
//! part built and exported a file. Integers under names from closed sets. No
//! account id, address, part name or argument reaches this module, which is
//! what the edge's privacy notice promises (`edge/src/pages.ts`).
//!
//! An account counts as active once a UTC day through a day number on its
//! own [`crate::limits::Account`], so no list of who called exists here
//! either. A restart forgets those numbers, so an account active on both
//! sides of one is counted twice; `starts` says on which days that can be.
//!
//! Each finished day is a line of `YYYY-MM.jsonl` in the stats folder. The
//! day in progress is `today.json`, rewritten on every change, so a restart
//! carries on with it. `parcad stats DIR` reads both.

use crate::limits::{date_of, unix_now};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One UTC day's totals.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Day {
    /// `YYYY-MM-DD`, UTC.
    pub day: String,
    /// Times the server started that day; each can count an account twice.
    pub starts: u32,
    /// Accounts that made a call, refused ones included.
    pub accounts: u32,
    /// Accounts whose folder was made that day: their first request ever.
    pub new_accounts: u32,
    /// Accounts an evaluate_part or edit_part answered with a built part.
    pub accounts_built: u32,
    /// Accounts an export_part answered with a file.
    pub accounts_exported: u32,
    /// MCP calls by tool name; every `/api` request under `/api`.
    pub calls: BTreeMap<String, u64>,
    /// Calls answered with an error, by its kind (`mcp::error_data`).
    pub failed: BTreeMap<String, u64>,
    /// The same calls by tool, then by cause (`mcp::cause_of`): which tool a
    /// model calls wrong, and how.
    pub failed_by_tool: BTreeMap<String, BTreeMap<String, u64>>,
    /// MCP calls the kernel refused, by the op of the node the refusal names
    /// first as the graph spells it, or `no_node_<phase>` when it names none.
    pub refused_by_op: BTreeMap<String, u64>,
    /// MCP calls whose build reached the kernel's time limit, by what the
    /// kernel was on: the op of the node its stage names, as the graph spells
    /// it, else a phase from the closed set in `mcp::stopped_at`.
    pub timed_out_at: BTreeMap<String, u64>,
    /// Calls a limit refused, by the limit's name (`limits::Limited::name`).
    pub limited: BTreeMap<String, u64>,
    /// The same refusals by what was refused, then by limit: an MCP tool, or
    /// an `/api` route as the router spells it (`GET /api/projects/{*name}`).
    pub limited_by_tool: BTreeMap<String, BTreeMap<String, u64>>,
    /// Builds charged to an account: the ones a cache did not answer.
    pub builds: u64,
    pub build_ms: u64,
    /// Accounts active that day, by the AI client of their first call:
    /// [`client_of`]'s closed set.
    pub accounts_by_client: BTreeMap<String, u32>,
    /// Accounts active that day, by how long they have had their account:
    /// [`crate::limits::Account::age`]'s closed set.
    pub active_by_age: BTreeMap<String, u32>,
    /// Accounts an open_project or view_part answered: a part shown in 3D.
    pub accounts_shown: u32,
    /// Refused builds that opened with the offer to tell the developer
    /// (`mcp::stuck`); send_feedback's calls say how many were taken up.
    pub stuck_offers: u64,
    /// Saves, edits and exports that went through after the verdicts had refused the account's last one.
    pub written_after_refusal: u64,
    /// Tool calls by how long each took to answer, admission included, in [`took`]'s bands.
    pub seconds_by_tool: BTreeMap<String, BTreeMap<String, u64>>,
}

impl Day {
    fn new(day: String) -> Day {
        Day {
            day,
            ..Day::default()
        }
    }
}

/// How a call ended, as the totals keep it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Answered,
    Failed { kind: &'static str, cause: &'static str },
    Limited(&'static str),
}

/// What a call asked for, as the totals name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked<'a> {
    /// An MCP tool, by its name.
    Tool(&'a str),
    /// An `/api` request, by its method and its route's pattern: the path
    /// itself can hold a part's name, and is never passed here.
    Route(&'a str),
}

impl<'a> Asked<'a> {
    /// What `calls` and `failed_by_tool` count it under: every route is one `/api`.
    fn counted(self) -> &'a str {
        match self {
            Asked::Tool(tool) => tool,
            Asked::Route(_) => "/api",
        }
    }

    /// What a limit's refusal of it is counted under.
    fn refused(self) -> &'a str {
        match self {
            Asked::Tool(name) | Asked::Route(name) => name,
        }
    }
}

const TODAY: &str = "today.json";

/// The AI client a call came through, from the name it gave when it
/// connected and its User-Agent, as one of a closed set: nothing either
/// says reaches the totals but this word.
pub fn client_of(name: Option<&str>, user_agent: Option<&str>) -> &'static str {
    let name = name.unwrap_or_default().to_ascii_lowercase();
    let agent = user_agent.unwrap_or_default().to_ascii_lowercase();
    let says = |word: &str| name.contains(word) || agent.contains(word);
    // Most particular first: Claude Code's and Codex's names hold "claude" and "openai" too.
    for (word, client) in [("claude-code", "claude_code"), ("codex", "codex"), ("cursor", "cursor"), ("openai", "chatgpt"), ("claude", "claude")] {
        if says(word) {
            return client;
        }
    }
    if agent.starts_with("mozilla/") {
        "browser"
    } else if agent.starts_with("node") {
        "node"
    } else {
        "other"
    }
}

/// Count a call `tenant` made through `client` ([`client_of`]), when its
/// server keeps totals.
pub fn record(tenant: &crate::tenant::Tenant, asked: Asked<'_>, outcome: Outcome, client: &'static str) {
    let Some(stats) = &tenant.stats else { return };
    let now = unix_now();
    let first_today = tenant.account.first_call_today(now);
    stats.call(asked, outcome, first_today);
    if first_today {
        let age = tenant.account.age(now);
        stats.change(now, |day| {
            *day.accounts_by_client.entry(client.to_string()).or_default() += 1;
            *day.active_by_age.entry(age.to_string()).or_default() += 1;
        });
    }
    let Asked::Tool(tool) = asked else { return };
    let writes = matches!(tool, "save_project" | "edit_part" | "export_part");
    if let Outcome::Failed { cause, .. } = outcome {
        if writes && crate::mcp::shut_by_door(cause) {
            tenant.account.door_shut();
        }
    }
    if outcome != Outcome::Answered {
        return;
    }
    if writes && tenant.account.door_opened() {
        stats.change(now, |day| day.written_after_refusal += 1);
    }
    match tool {
        "open_project" | "view_part" if tenant.account.first_show_today(now) => stats.change(now, |day| day.accounts_shown += 1),
        "evaluate_part" | "edit_part" if tenant.account.first_build_today(now) => stats.change(now, |day| day.accounts_built += 1),
        "export_part" if tenant.account.first_export_today(now) => stats.change(now, |day| day.accounts_exported += 1),
        _ => {}
    }
}

/// Count a tool call's answer time in one of a closed set of bands, when
/// `tenant`'s server keeps totals.
pub fn took(tenant: &crate::tenant::Tenant, tool: &str, elapsed: std::time::Duration) {
    let Some(stats) = &tenant.stats else { return };
    let band = match elapsed.as_secs_f64() {
        s if s < 1.0 => "under_1s",
        s if s < 5.0 => "1_to_5s",
        s if s < 20.0 => "5_to_20s",
        s if s < 60.0 => "20_to_60s",
        _ => "over_60s",
    };
    stats.change(unix_now(), |day| *day.seconds_by_tool.entry(tool.to_string()).or_default().entry(band.to_string()).or_default() += 1);
}

/// Count a refusal of the kernel's under `op`, a name from the graph's own
/// closed set, when `tenant`'s server keeps totals.
pub fn refused(tenant: &crate::tenant::Tenant, op: &str) {
    if let Some(stats) = &tenant.stats {
        stats.change(unix_now(), |day| *day.refused_by_op.entry(op.to_string()).or_default() += 1);
    }
}

/// Count a refused build that carried the offer to tell the developer, when
/// `tenant`'s server keeps totals.
pub fn stuck_offer(tenant: &crate::tenant::Tenant) {
    if let Some(stats) = &tenant.stats {
        stats.change(unix_now(), |day| day.stuck_offers += 1);
    }
}

/// Count a build stopped at the time limit under `at`, from
/// `mcp::stopped_at`'s closed set, when `tenant`'s server keeps totals.
pub fn timed_out(tenant: &crate::tenant::Tenant, at: &str) {
    if let Some(stats) = &tenant.stats {
        stats.change(unix_now(), |day| *day.timed_out_at.entry(at.to_string()).or_default() += 1);
    }
}

/// The server's totals: the day in progress, and the folder the days go to.
#[derive(Debug)]
pub struct Stats {
    dir: PathBuf,
    day: Mutex<Day>,
}

impl Stats {
    /// Carry on with today's totals if `dir` holds them, file an older day
    /// it holds, and count this start.
    pub fn open(dir: &Path) -> Result<Stats, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating the stats folder {}: {e}", dir.display()))?;
        let stats = Stats {
            dir: dir.to_path_buf(),
            day: Mutex::new(read_today(dir).unwrap_or_default()),
        };
        stats.change(unix_now(), |day| day.starts += 1);
        Ok(stats)
    }

    /// A call ended, by the account `first_today` says whether it is the
    /// first of today.
    pub fn call(&self, asked: Asked<'_>, outcome: Outcome, first_today: bool) {
        let tool = asked.counted();
        self.change(unix_now(), |day| {
            *day.calls.entry(tool.to_string()).or_default() += 1;
            match outcome {
                Outcome::Answered => {}
                Outcome::Failed { kind, cause } => {
                    *day.failed.entry(kind.to_string()).or_default() += 1;
                    *day.failed_by_tool.entry(tool.to_string()).or_default().entry(cause.to_string()).or_default() += 1;
                }
                Outcome::Limited(name) => {
                    *day.limited.entry(name.to_string()).or_default() += 1;
                    *day.limited_by_tool.entry(asked.refused().to_string()).or_default().entry(name.to_string()).or_default() += 1;
                }
            }
            if first_today {
                day.accounts += 1;
            }
        });
    }

    /// A build ran and was charged `ms`.
    pub fn built(&self, ms: u64) {
        self.change(unix_now(), |day| {
            day.builds += 1;
            day.build_ms += ms;
        });
    }

    /// An account's folder was made.
    pub fn new_account(&self) {
        self.change(unix_now(), |day| day.new_accounts += 1);
    }

    /// Change the totals of `now`'s day, filing the day before first if it
    /// has ended, and keep the result on disk. A write that fails costs the
    /// totals, never the call, and is said on stderr.
    fn change(&self, now: u64, change: impl FnOnce(&mut Day)) {
        let mut day = self.day.lock().unwrap_or_else(|e| e.into_inner());
        let today = date_of(now);
        if day.day != today {
            if !day.day.is_empty() {
                if let Err(e) = file_day(&self.dir, &day) {
                    eprintln!("parcad: filing the totals of {}: {e}", day.day);
                }
            }
            *day = Day::new(today);
        }
        change(&mut day);
        if let Err(e) = write_today(&self.dir, &day) {
            eprintln!("parcad: keeping today's totals in {}: {e}", self.dir.display());
        }
    }
}

fn read_today(dir: &Path) -> Option<Day> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(TODAY)).ok()?).ok()
}

fn write_today(dir: &Path, day: &Day) -> std::io::Result<()> {
    let partial = dir.join("today.json.partial");
    std::fs::write(&partial, serde_json::to_vec(day).map_err(std::io::Error::other)?)?;
    std::fs::rename(&partial, dir.join(TODAY))
}

fn file_day(dir: &Path, day: &Day) -> std::io::Result<()> {
    use std::io::Write as _;
    let month = day.day.get(..7).unwrap_or("unknown");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{month}.jsonl")))?;
    writeln!(file, "{}", serde_json::to_string(day).map_err(std::io::Error::other)?)
}

/// Every day `dir` holds, oldest first: the filed ones, then the one in
/// progress. A line that does not read is skipped and named on stderr.
pub fn read(dir: &Path) -> Result<Vec<Day>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("reading the stats folder {}: {e}", dir.display()))?;
    let mut months: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    months.sort();
    let mut days = Vec::new();
    for month in months {
        let text = std::fs::read_to_string(&month).map_err(|e| format!("reading {}: {e}", month.display()))?;
        for (index, line) in text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
            match serde_json::from_str::<Day>(line) {
                Ok(day) => days.push(day),
                Err(e) => eprintln!("parcad: {}:{}: {e}", month.display(), index + 1),
            }
        }
    }
    days.extend(read_today(dir));
    days.sort_by(|a, b| a.day.cmp(&b.day));
    Ok(days)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("parcad-stats-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    const NOV_10: u64 = 1_794_268_800;
    const NOV_11: u64 = NOV_10 + 86_400;

    /// A day carries on across a restart, is filed under its month when the
    /// next one starts, and holds counts and names from closed sets only.
    #[test]
    fn a_day_survives_a_restart_and_is_filed_when_the_next_begins() {
        let dir = fresh("roll");
        let stats = Stats::open(&dir).unwrap();
        *stats.day.lock().unwrap() = Day::new(date_of(NOV_10));
        stats.change(NOV_10, |day| day.starts += 1);
        stats.change(NOV_10 + 60, |day| {
            *day.calls.entry("evaluate_part".into()).or_default() += 2;
            day.accounts += 1;
        });

        let again = Stats {
            dir: dir.clone(),
            day: Mutex::new(read_today(&dir).unwrap()),
        };
        again.change(NOV_10 + 120, |day| day.starts += 1);
        again.change(NOV_11 + 5, |day| day.new_accounts += 1);

        let days = read(&dir).unwrap();
        assert_eq!(days.len(), 2, "{days:?}");
        assert_eq!(days[0].day, "2026-11-10");
        assert_eq!((days[0].starts, days[0].accounts, days[0].calls["evaluate_part"]), (2, 1, 2));
        assert_eq!((days[1].day.as_str(), days[1].new_accounts, days[1].starts), ("2026-11-11", 1, 0));
        assert!(dir.join("2026-11.jsonl").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A client is named by a word from a closed set, never by what it said.
    #[test]
    fn a_client_is_one_word_of_a_closed_set() {
        assert_eq!(client_of(None, Some("openai-mcp/1.0.0")), "chatgpt");
        assert_eq!(client_of(None, Some("Claude-User")), "claude");
        assert_eq!(client_of(Some("claude-code"), Some("node")), "claude_code");
        assert_eq!(client_of(Some("codex-mcp-client"), Some("openai-codex/0.171")), "codex");
        assert_eq!(client_of(Some("Cursor"), None), "cursor");
        assert_eq!(client_of(None, Some("Mozilla/5.0 (Macintosh) Safari/605.1.15")), "browser");
        assert_eq!(client_of(None, Some("node")), "node");
        assert_eq!(client_of(Some("my-agent leon@example.com"), Some("python-httpx/0.27")), "other");
        assert_eq!(client_of(None, None), "other");
    }

    /// An account's first call of a day counts it under its client and its
    /// age, once; a part shown counts the account once too.
    #[test]
    fn an_account_is_counted_once_a_day_by_client_and_age() {
        let dir = fresh("client");
        let root = fresh("client-tenant");
        let id = crate::tenant::TenantId::new("stats-test").unwrap();
        let mut tenant = crate::tenant::Tenant::new(id, root.clone(), root.join(".exports"), crate::tenant::Mode::Local, crate::limits::Limits::local(), None);
        tenant.stats = Some(std::sync::Arc::new(Stats::open(&dir).unwrap()));
        let now = unix_now();
        tenant.account.set_since(now / 86_400 - 3);
        record(&tenant, Asked::Tool("open_project"), Outcome::Answered, "chatgpt");
        record(&tenant, Asked::Tool("view_part"), Outcome::Answered, "claude");
        stuck_offer(&tenant);
        let day = read_today(&dir).unwrap();
        assert_eq!(day.accounts_by_client, BTreeMap::from([("chatgpt".to_string(), 1)]), "{day:?}");
        assert_eq!(day.active_by_age, BTreeMap::from([("days_2_7".to_string(), 1)]));
        assert_eq!((day.accounts, day.accounts_shown, day.stuck_offers), (1, 1, 1));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A call's answer time lands in one band of a closed set.
    #[test]
    fn a_call_is_counted_in_the_band_of_its_answer_time() {
        let dir = fresh("took");
        let root = fresh("took-tenant");
        let id = crate::tenant::TenantId::new("stats-test").unwrap();
        let mut tenant = crate::tenant::Tenant::new(id, root.clone(), root.join(".exports"), crate::tenant::Mode::Local, crate::limits::Limits::local(), None);
        tenant.stats = Some(std::sync::Arc::new(Stats::open(&dir).unwrap()));
        took(&tenant, "export_part", std::time::Duration::from_millis(300));
        took(&tenant, "export_part", std::time::Duration::from_secs(25));
        took(&tenant, "export_part", std::time::Duration::from_secs(25));
        let day = read_today(&dir).unwrap();
        let bands = &day.seconds_by_tool["export_part"];
        assert_eq!((bands["under_1s"], bands["20_to_60s"], bands.len()), (1, 2, 2));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A write that goes through after the verdicts refused the account's
    /// last one is counted once; one with no refusal before it is not.
    #[test]
    fn a_write_after_a_refused_one_is_counted_once() {
        let dir = fresh("door");
        let root = fresh("door-tenant");
        let id = crate::tenant::TenantId::new("stats-test").unwrap();
        let mut tenant = crate::tenant::Tenant::new(id, root.clone(), root.join(".exports"), crate::tenant::Mode::Local, crate::limits::Limits::local(), None);
        tenant.stats = Some(std::sync::Arc::new(Stats::open(&dir).unwrap()));
        let shut = Outcome::Failed { kind: "invalid_request", cause: "print_thin" };
        record(&tenant, Asked::Tool("save_project"), Outcome::Answered, "chatgpt");
        record(&tenant, Asked::Tool("evaluate_part"), shut, "chatgpt");
        record(&tenant, Asked::Tool("save_project"), Outcome::Answered, "chatgpt");
        record(&tenant, Asked::Tool("edit_part"), shut, "chatgpt");
        record(&tenant, Asked::Tool("edit_part"), shut, "chatgpt");
        record(&tenant, Asked::Tool("export_part"), Outcome::Answered, "chatgpt");
        record(&tenant, Asked::Tool("export_part"), Outcome::Answered, "chatgpt");
        assert_eq!(read_today(&dir).unwrap().written_after_refusal, 1);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What a call records: its tool, how it ended, what a limit refused,
    /// and the account once.
    #[test]
    fn a_call_counts_its_tool_its_outcome_and_its_account_once() {
        let dir = fresh("call");
        let stats = Stats::open(&dir).unwrap();
        stats.call(Asked::Tool("evaluate_part"), Outcome::Answered, true);
        stats.call(Asked::Tool("evaluate_part"), Outcome::Failed { kind: "script", cause: "script" }, false);
        stats.call(Asked::Tool("edit_part"), Outcome::Failed { kind: "invalid_request", cause: "edit_not_found" }, false);
        stats.call(Asked::Tool("read_docs"), Outcome::Limited("calls_per_minute"), false);
        stats.call(Asked::Route("GET /api/built/{*name}"), Outcome::Limited("builds_per_minute"), false);
        stats.call(Asked::Route("GET /api/built/{*name}"), Outcome::Failed { kind: "api", cause: "api" }, false);
        stats.built(1500);
        stats.new_account();
        let day = read_today(&dir).unwrap();
        assert_eq!(day.calls["evaluate_part"], 2);
        assert_eq!(day.calls["read_docs"], 1);
        assert_eq!(day.failed["script"], 1);
        assert_eq!(day.failed["invalid_request"], 1);
        assert_eq!(day.failed_by_tool["evaluate_part"]["script"], 1);
        assert_eq!(day.failed_by_tool["edit_part"]["edit_not_found"], 1);
        assert_eq!(day.limited["calls_per_minute"], 1);
        assert_eq!(day.limited_by_tool["read_docs"]["calls_per_minute"], 1);
        assert_eq!(day.limited_by_tool["GET /api/built/{*name}"]["builds_per_minute"], 1);
        assert_eq!(day.calls["/api"], 2, "every route is one /api among the calls");
        assert_eq!(day.failed_by_tool["/api"]["api"], 1);
        assert_eq!((day.accounts, day.new_accounts, day.builds, day.build_ms, day.starts), (1, 1, 1, 1500, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
