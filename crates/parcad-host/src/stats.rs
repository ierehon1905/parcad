//! A hosted server's daily totals, and nothing that names anyone: calls by
//! tool, builds and the seconds they took, failures by kind, by tool and
//! cause, and by the mistake behind them, the kernel's refusals by the op
//! refused, the builds stopped at the time limit by what they were on, and
//! refusals by limit and by the tool or route refused. Integers under names
//! from closed sets. No account id, address, part name or argument reaches
//! this module, which is what the edge's privacy notice promises
//! (`edge/src/pages.ts`).
//!
//! Every account is counted but the ones the operator lists as their own, a
//! test's or a reviewer's (`service_accounts.rs`). Whether people get on
//! is `people.rs`.
//!
//! Each finished day is a line of `YYYY-MM.jsonl` in the stats folder. The
//! day in progress is `today.json`, rewritten on every change, so a restart
//! carries on with it. `parcad stats DIR` reads both.

use crate::limits::{date_of, unix_now};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One UTC day's totals.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Day {
    /// `YYYY-MM-DD`, UTC.
    pub day: String,
    /// Times the server started that day.
    pub starts: u32,
    /// MCP calls by tool name; every `/api` request under `/api`.
    pub calls: BTreeMap<String, u64>,
    /// Those `/api` requests by route, as the router spells it (`POST /api/export/3mf`): what a signed-in window was used for.
    pub calls_by_route: BTreeMap<String, u64>,
    /// Different accounts that called each MCP tool. A restart forgets who was counted, so its day can count one twice.
    pub people_by_tool: BTreeMap<String, u64>,
    /// Calls answered with an error, by its kind (`mcp::error_data`).
    pub failed: BTreeMap<String, u64>,
    /// The same calls by tool, then by cause (`mcp::cause_of`): which tool a
    /// model calls wrong, and how.
    pub failed_by_tool: BTreeMap<String, BTreeMap<String, u64>>,
    /// The same calls where the caller had written something wrong, by the
    /// mistake (`mistakes::of`): which form of the language a model gets wrong.
    pub mistakes: BTreeMap<String, u64>,
    /// Different accounts that made each mistake, counted as `people_by_tool` is.
    pub people_by_mistake: BTreeMap<String, u64>,
    /// Different accounts that met each kind of trouble, counted as `people_by_tool` is: a failure's kind, the limit
    /// that refused them, `near_` and a limit they have nearly used up, or `loop`.
    pub people_by_trouble: BTreeMap<String, u64>,
    /// Tool calls by the client they came through ([`client_of`]), then by how they ended ([`Outcome::ended`]).
    pub ended_by_client: BTreeMap<String, BTreeMap<String, u64>>,
    /// Times one account asked for the same thing over and over (`limits::loops`), by the tool or
    /// route, then by client; counted again for each ten minutes it goes on.
    pub loops: BTreeMap<String, BTreeMap<String, u64>>,
    /// MCP calls the kernel refused, by the op of the node the refusal names
    /// first as the graph spells it; the check behind meshing that refused it
    /// before that op; `no_node_` and the check or phase when it names no node
    /// (`stopped::refused_under`).
    pub refused_by_op: BTreeMap<String, u64>,
    /// MCP calls whose build reached the kernel's time limit, by what the
    /// kernel was on: the op of the node its stage names, as the graph spells
    /// it, else a phase from the closed set in `stopped::stopped_at`.
    pub timed_out_at: BTreeMap<String, u64>,
    /// Calls a limit refused, by the limit's name (`limits::Limited::name`).
    pub limited: BTreeMap<String, u64>,
    /// The same refusals by what was refused, then by limit: an MCP tool, or
    /// an `/api` route as the router spells it (`GET /api/projects/{*name}`).
    pub limited_by_tool: BTreeMap<String, BTreeMap<String, u64>>,
    /// Builds charged to an account: the ones a cache did not answer.
    pub builds: u64,
    pub build_ms: u64,
    /// Of `build_ms`, what our own page in a chat spent (`limits::Purse::Page`).
    pub page_build_ms: u64,
    /// Refused builds that opened with the offer to tell the developer
    /// (`mcp::stuck`); send_feedback's calls say how many were taken up.
    pub stuck_offers: u64,
    /// Saves, edits and exports that went through after the verdicts had refused the account's last one.
    pub written_after_refusal: u64,
    /// Saves and edits kept with a verdict still to come, which export_part waits for.
    pub kept_unjudged: u64,
    /// Tool calls by how long each took to answer, admission included, in [`took`]'s bands.
    pub seconds_by_tool: BTreeMap<String, BTreeMap<String, u64>>,
    /// What people did in the chat viewer, by `chat_viewer::TALLIED`'s name, then by the chat it was in.
    pub viewer: BTreeMap<String, BTreeMap<String, u64>>,
    /// Of `calls`, the ones answered to people who have not signed in (`guests.rs`), by tool. They are in no count of people.
    pub guest_calls: BTreeMap<String, u64>,
    /// Calls of theirs answered with the sign-in.
    pub guest_sign_ins_asked: u64,
    /// Parts made before signing in that came into an account.
    pub guest_parts_kept: u64,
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

impl Outcome {
    /// How a call ended, in one word: `failed` where the kernel or a check refused what it was given, `broke` where
    /// the server did not manage it.
    fn ended(self) -> &'static str {
        match self {
            Outcome::Answered => "answered",
            Outcome::Failed { kind: "timeout" | "kernel_crashed" | "out_of_memory" | "other", .. } => "broke",
            Outcome::Failed { .. } => "failed",
            Outcome::Limited(_) => "limited",
        }
    }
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

/// The name a client gave when it connected, and its User-Agent.
pub(crate) fn said_of_itself(context: &rmcp::service::RequestContext<rmcp::RoleServer>) -> (Option<String>, Option<String>) {
    let named = context.peer.peer_info().map(|info| info.client_info.name.clone());
    let agent = context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.headers.get(http::header::USER_AGENT))
        .and_then(|agent| agent.to_str().ok())
        .map(str::to_string);
    (named, agent)
}

/// The AI client a call came through, from the name it gave when it
/// connected and its User-Agent, as one of a closed set: nothing either
/// says reaches the totals but this word.
pub fn client_of(name: Option<&str>, user_agent: Option<&str>) -> &'static str {
    let name = name.unwrap_or_default().to_ascii_lowercase();
    let agent = user_agent.unwrap_or_default().to_ascii_lowercase();
    let says = |word: &str| name.contains(word) || agent.contains(word);
    // Most particular first: Claude Code's and Codex's names hold "claude" and "openai" too.
    for (word, client) in [
        ("claude-code", "claude_code"),
        ("codex", "codex"),
        ("cursor", "cursor"),
        ("antigravity", "antigravity"),
        ("openai", "chatgpt"),
        ("claude", "claude"),
    ] {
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
/// server keeps totals, and follow the person who made it (`people.rs`).
pub fn record(tenant: &crate::tenant::Tenant, asked: Asked<'_>, outcome: Outcome, client: &'static str) {
    let now = unix_now();
    if let Some(person) = &tenant.person {
        person.called(asked, outcome, client, now);
    }
    let Some(stats) = &tenant.stats else { return };
    stats.call(asked, outcome);
    if let Asked::Tool(tool) = asked {
        stats.used_by(tool, &tenant.id, now);
        if !tenant.id.is_account() && outcome == Outcome::Answered {
            stats.change(now, |day| *day.guest_calls.entry(tool.to_string()).or_default() += 1);
        }
        stats.ended(client, outcome, now);
    }
    if let Outcome::Failed { kind: trouble, .. } | Outcome::Limited(trouble) = outcome {
        stats.troubled(trouble, &tenant.id, now);
    }
    let Asked::Tool("save_project" | "edit_part" | "export_part") = asked else { return };
    match outcome {
        Outcome::Failed { cause, .. } if crate::mcp::shut_by_door(cause) => tenant.account.door_shut(),
        Outcome::Answered if tenant.account.door_opened() => stats.change(now, |day| day.written_after_refusal += 1),
        _ => {}
    }
}

/// Count a limit that refused what our page did by itself, which is in no other total of calls.
pub fn page_limited(tenant: &crate::tenant::Tenant, limit: &'static str) {
    if let Some(stats) = &tenant.stats {
        stats.troubled(limit, &tenant.id, unix_now());
    }
}

/// Watch for `tenant` asking for the same thing in circles, before the call is admitted or refused. `call` and
/// `arguments` are what makes two calls the same; only `asked` and `client` are counted.
pub fn asked_again(tenant: &crate::tenant::Tenant, asked: Asked<'_>, call: &str, arguments: &[u8], client: &'static str) {
    let Some(stats) = &tenant.stats else { return };
    if !tenant.account.loops.goes_round(call, arguments, std::time::Instant::now()) {
        return;
    }
    let now = unix_now();
    stats.change(now, |day| *day.loops.entry(asked.refused().to_string()).or_default().entry(client.to_string()).or_default() += 1);
    stats.troubled("loop", &tenant.id, now);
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

/// Count a save or an edit kept before every verdict on it was in, when `tenant`'s server keeps totals.
pub(crate) fn kept_unjudged(tenant: &crate::tenant::Tenant) {
    if let Some(stats) = &tenant.stats {
        stats.change(unix_now(), |day| day.kept_unjudged += 1);
    }
}

/// Count a mistake of `tenant`'s, a name from [`crate::mistakes::of`]'s closed
/// set, when its server keeps totals.
pub(crate) fn mistaken(tenant: &crate::tenant::Tenant, mistake: &'static str) {
    if let Some(stats) = &tenant.stats {
        stats.mistaken_by(mistake, &tenant.id, unix_now());
    }
}

/// Count a refusal of the kernel's under `op`, a name from the graph's own
/// closed set, when `tenant`'s server keeps totals.
pub fn refused(tenant: &crate::tenant::Tenant, op: &str) {
    if let Some(stats) = &tenant.stats {
        stats.change(unix_now(), |day| *day.refused_by_op.entry(op.to_string()).or_default() += 1);
    }
}

/// Count what the chat viewer reported doing in `host`, when `tenant`'s server keeps totals.
pub fn viewer_used(tenant: &crate::tenant::Tenant, host: &'static str, counts: &[(&'static str, u64)]) {
    let Some(stats) = &tenant.stats else { return };
    stats.change(unix_now(), |day| {
        for (name, count) in counts {
            *day.viewer.entry(name.to_string()).or_default().entry(host.to_string()).or_default() += count;
        }
    });
}

/// Count a part made before signing in that came into `account`, when its server keeps totals.
pub(crate) fn guest_part_kept(account: &crate::tenant::Tenant) {
    if let Some(stats) = &account.stats {
        stats.change(unix_now(), |day| day.guest_parts_kept += 1);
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
/// `stopped::stopped_at`'s closed set, when `tenant`'s server keeps totals.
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
    callers: Mutex<Callers>,
}

/// Who has called which tool, made which mistake and met which trouble today: held in memory alone, and dropped when the day ends.
#[derive(Debug, Default)]
struct Callers {
    day: String,
    seen: BTreeSet<(Did, String, String)>,
}

/// What an account is counted once a day for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Did {
    CalledTool,
    MadeMistake,
    MetTrouble,
}

impl Stats {
    /// Carry on with today's totals if `dir` holds them, file an older day
    /// it holds, and count this start.
    pub fn open(dir: &Path) -> Result<Stats, String> {
        Stats::opened(dir, unix_now())
    }

    fn opened(dir: &Path, now: u64) -> Result<Stats, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating the stats folder {}: {e}", dir.display()))?;
        let stats = Stats {
            dir: dir.to_path_buf(),
            day: Mutex::new(read_today(dir).unwrap_or_default()),
            callers: Mutex::default(),
        };
        stats.change(now, |day| day.starts += 1);
        Ok(stats)
    }

    /// A call ended.
    pub fn call(&self, asked: Asked<'_>, outcome: Outcome) {
        let tool = asked.counted();
        self.change(unix_now(), |day| {
            *day.calls.entry(tool.to_string()).or_default() += 1;
            if let Asked::Route(route) = asked {
                *day.calls_by_route.entry(route.to_string()).or_default() += 1;
            }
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
        });
    }

    /// `account` called `tool`: counted the first time that day.
    fn used_by(&self, tool: &str, account: &crate::tenant::TenantId, now: u64) {
        if self.first_today(Did::CalledTool, tool, account, now) {
            self.change(now, |day| *day.people_by_tool.entry(tool.to_string()).or_default() += 1);
        }
    }

    /// `account` made `mistake`: the call every time, the account the first time that day.
    fn mistaken_by(&self, mistake: &str, account: &crate::tenant::TenantId, now: u64) {
        let first = self.first_today(Did::MadeMistake, mistake, account, now);
        self.change(now, |day| {
            *day.mistakes.entry(mistake.to_string()).or_default() += 1;
            if first {
                *day.people_by_mistake.entry(mistake.to_string()).or_default() += 1;
            }
        });
    }

    /// `account` met `trouble`, a name from [`Day::people_by_trouble`]'s closed set: counted the first time that day.
    pub(crate) fn troubled(&self, trouble: &str, account: &crate::tenant::TenantId, now: u64) {
        if self.first_today(Did::MetTrouble, trouble, account, now) {
            self.change(now, |day| *day.people_by_trouble.entry(trouble.to_string()).or_default() += 1);
        }
    }

    /// A tool call through `client` ended.
    fn ended(&self, client: &'static str, outcome: Outcome, now: u64) {
        self.change(now, |day| {
            *day.ended_by_client.entry(client.to_string()).or_default().entry(outcome.ended().to_string()).or_default() += 1;
        });
    }

    pub(crate) fn guest_asked_to_sign_in(&self) {
        self.change(unix_now(), |day| day.guest_sign_ins_asked += 1);
    }

    /// Whether `account` had not done this yet on `now`'s day. Whoever has none yet is no person to count: each new
    /// part of theirs would be another.
    fn first_today(&self, did: Did, name: &str, account: &crate::tenant::TenantId, now: u64) -> bool {
        if !account.is_account() {
            return false;
        }
        let today = date_of(now);
        let mut callers = self.callers.lock().unwrap_or_else(|e| e.into_inner());
        if callers.day != today {
            *callers = Callers {
                day: today,
                seen: BTreeSet::new(),
            };
        }
        callers.seen.insert((did, name.to_string(), account.as_str().to_string()))
    }

    /// A build ran and was charged `ms`.
    pub fn built(&self, ms: u64, purse: crate::limits::Purse) {
        self.change(unix_now(), |day| {
            day.builds += 1;
            day.build_ms += ms;
            if purse == crate::limits::Purse::Page {
                day.page_build_ms += ms;
            }
        });
    }

    /// Change the totals of `now`'s day as the folder has them, filing the day
    /// before first if it has ended, and keep the result on disk. A write that
    /// fails costs the totals, never the call, and is said on stderr.
    fn change(&self, now: u64, change: impl FnOnce(&mut Day)) {
        let mut day = self.day.lock().unwrap_or_else(|e| e.into_inner());
        let _held = crate::folder_lock::hold(&self.dir);
        if let Some(kept) = read_today(&self.dir) {
            *day = kept;
        }
        let today = date_of(now);
        // Never back: another server may have begun the new day while this call waited for the folder.
        if day.day < today {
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
        let stats = Stats::opened(&dir, NOV_10).unwrap();
        stats.change(NOV_10 + 60, |day| {
            *day.calls.entry("evaluate_part".into()).or_default() += 2;
            day.builds += 1;
        });

        let again = Stats::opened(&dir, NOV_10 + 120).unwrap();
        again.change(NOV_11 + 5, |day| day.stuck_offers += 1);

        let days = read(&dir).unwrap();
        assert_eq!(days.len(), 2, "{days:?}");
        assert_eq!(days[0].day, "2026-11-10");
        assert_eq!((days[0].starts, days[0].builds, days[0].calls["evaluate_part"]), (2, 1, 2));
        assert_eq!((days[1].day.as_str(), days[1].stuck_offers, days[1].starts), ("2026-11-11", 1, 0));
        assert!(dir.join("2026-11.jsonl").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two servers beside each other, as while one replaces the other, count into one day and lose nothing.
    #[cfg(unix)]
    #[test]
    fn two_servers_count_into_one_day() {
        let dir = fresh("beside");
        let servers = [Stats::open(&dir).unwrap(), Stats::open(&dir).unwrap()];
        std::thread::scope(|scope| {
            for stats in &servers {
                scope.spawn(move || (0..200).for_each(|_| stats.call(Asked::Tool("evaluate_part"), Outcome::Answered)));
            }
        });
        let day = read_today(&dir).unwrap();
        assert_eq!((day.starts, day.calls["evaluate_part"]), (2, 400));

        // One is still at a call that began before midnight; the other has begun the new day.
        let midnight = (unix_now() / 86_400 + 1) * 86_400;
        servers[0].change(midnight, |day| day.builds += 1);
        servers[1].change(midnight - 1, |day| day.builds += 1);
        let days: Vec<_> = read(&dir).unwrap().into_iter().map(|day| (day.day, day.builds)).collect();
        assert_eq!(days, [(date_of(midnight - 1), 0), (date_of(midnight), 2)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A mistake counts every time it is made, and its account once a day.
    #[test]
    fn a_mistake_counts_each_call_and_each_account_once_a_day() {
        let dir = fresh("mistakes");
        let stats = Stats::opened(&dir, NOV_10).unwrap();
        let ann = crate::tenant::TenantId::new("u-annannanna").unwrap();
        let bob = crate::tenant::TenantId::new("u-bobbobbobb").unwrap();
        for account in [&ann, &ann, &ann, &bob] {
            stats.mistaken_by("rotate", account, NOV_10);
        }
        stats.used_by("rotate", &ann, NOV_10);
        stats.mistaken_by("rotate", &ann, NOV_11);

        let days = read(&dir).unwrap();
        let of_day = |day: &str| days.iter().find(|d| d.day == day).unwrap();
        assert_eq!((of_day("2026-11-10").mistakes["rotate"], of_day("2026-11-10").people_by_mistake["rotate"]), (4, 2), "{days:?}");
        assert_eq!((of_day("2026-11-11").mistakes["rotate"], of_day("2026-11-11").people_by_mistake["rotate"]), (1, 1), "{days:?}");
        assert!(!format!("{days:?}").contains("u-ann"), "{days:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An account counts once a day for each tool, again the next day, and is never written.
    #[test]
    fn a_tool_counts_each_account_once_a_day() {
        let dir = fresh("people");
        let stats = Stats::opened(&dir, NOV_10).unwrap();
        let ann = crate::tenant::TenantId::new("u-annannanna").unwrap();
        let bob = crate::tenant::TenantId::new("u-bobbobbobb").unwrap();
        for account in [&ann, &ann, &bob] {
            stats.used_by("photograph_part", account, NOV_10);
        }
        stats.used_by("export_part", &ann, NOV_10);
        stats.used_by("photograph_part", &ann, NOV_11);
        let days = read(&dir).unwrap();
        let on = |day: &str| &days.iter().find(|kept| kept.day == day).unwrap().people_by_tool;
        assert_eq!((on("2026-11-10")["photograph_part"], on("2026-11-10")["export_part"]), (2, 1));
        assert_eq!(on("2026-11-11")["photograph_part"], 1);
        for file in std::fs::read_dir(&dir).unwrap() {
            let written = std::fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!written.contains("u-"), "an account is in the totals: {written}");
        }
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
        assert_eq!(client_of(Some("antigravity-client"), None), "antigravity");
        assert_eq!(client_of(None, Some("Mozilla/5.0 (Macintosh) Safari/605.1.15")), "browser");
        assert_eq!(client_of(None, Some("node")), "node");
        assert_eq!(client_of(Some("my-agent leon@example.com"), Some("python-httpx/0.27")), "other");
        assert_eq!(client_of(None, None), "other");
    }

    /// A call a client made ended one of four ways: what the server did not manage is apart from what it refused.
    #[test]
    fn a_call_ends_one_of_four_ways() {
        let failed = |kind| Outcome::Failed { kind, cause: "x" }.ended();
        assert_eq!(["script", "invalid_request", "refused", "api"].map(failed), ["failed"; 4]);
        assert_eq!(["timeout", "kernel_crashed", "out_of_memory", "other"].map(failed), ["broke"; 4]);
        assert_eq!((Outcome::Answered.ended(), Outcome::Limited("same_call").ended()), ("answered", "limited"));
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

    /// What a call records: its tool, how it ended and what a limit refused.
    #[test]
    fn a_call_counts_its_tool_and_its_outcome() {
        let dir = fresh("call");
        let stats = Stats::open(&dir).unwrap();
        stats.call(Asked::Tool("evaluate_part"), Outcome::Answered);
        stats.call(Asked::Tool("evaluate_part"), Outcome::Failed { kind: "script", cause: "script" });
        stats.call(Asked::Tool("edit_part"), Outcome::Failed { kind: "invalid_request", cause: "edit_not_found" });
        stats.call(Asked::Tool("read_docs"), Outcome::Limited("calls_per_minute"));
        stats.call(Asked::Route("GET /api/built/{*name}"), Outcome::Limited("builds_per_minute"));
        stats.call(Asked::Route("GET /api/built/{*name}"), Outcome::Failed { kind: "api", cause: "api" });
        stats.built(1500, crate::limits::Purse::Own);
        stats.built(500, crate::limits::Purse::Page);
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
        assert_eq!(day.calls_by_route, BTreeMap::from([("GET /api/built/{*name}".to_string(), 2)]), "and by route, tools left out");
        assert_eq!(day.failed_by_tool["/api"]["api"], 1);
        assert_eq!((day.builds, day.build_ms, day.page_build_ms, day.starts), (2, 2000, 500, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
