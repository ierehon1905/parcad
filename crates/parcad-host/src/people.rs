//! What becomes of the people who sign up: how many come, how far each gets
//! (a part built, a file out), whether they come back and how often, what
//! stopped the ones with no file, and how long a part is worked on.
//!
//! The unit is a person, an account the sign-in made
//! ([`crate::tenant::TenantId::signed_up`]). Calls, failures and build time
//! are the server's health and stay in `stats.rs`.
//!
//! Two things are kept. Each account's folder holds its [`Progress`]: the week
//! it joined, the last day it was used, the days used that week, the furthest
//! step and what stopped it last. The stats folder holds one [`Tally`] of
//! counts by week, with no account in it. The first is what lets the second
//! count a person once, across restarts; `edge/src/pages.ts` tells people so.
//!
//! docs/HOSTING.md, "How people get on".

use crate::limits::{date_of, unix_now};
use crate::stats::{Asked, Outcome};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// A UTC day, counted from 1970-01-01.
type Day = u64;

const DAY_S: u64 = 86_400;

/// The Monday of `day`'s week. Day 0 was a Thursday.
fn monday(day: Day) -> Day {
    day - (day + 3) % 7
}

fn name(day: Day) -> String {
    date_of(day * DAY_S)
}

/// How far a person has got. Each step takes the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    Joined,
    Built,
    Exported,
}

/// One person, as their own account's folder keeps it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Progress {
    /// The [`Tally::since`] this is counted in. Under any other it is no one's
    /// yet: counts begun again enrol everyone again.
    counted_since: Day,
    /// The Monday of the week they joined.
    joined: Day,
    /// The last day they used it; `None` before the first counted.
    last: Option<Day>,
    /// On how many days of that day's week.
    days: u32,
    step: Step,
    /// What their last build came to, from a closed set ([`came_to`]).
    stopped_at: String,
}

pub const PROGRESS: &str = ".progress.json";
const NOT_STARTED: &str = "not_started";

/// The people who joined in one week.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Cohort {
    people: u32,
    built: u32,
    exported: u32,
    /// Who came back, by how many weeks after joining.
    back: BTreeMap<u64, u32>,
    /// The ones with no file yet, by what stopped them.
    stopped_at: BTreeMap<String, u32>,
}

/// What people did in one week.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Week {
    /// People who used it on at least this many days.
    on_days: BTreeMap<u32, u32>,
    /// People by the AI client of their first call that week.
    clients: BTreeMap<String, u32>,
    parts: PartDays,
}

/// Days on which a part was saved, each part once a day, by its age that day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PartDays {
    pub first_day: u32,
    pub days_2_7: u32,
    pub later: u32,
}

/// Every count, by the date of its week's Monday or of its day.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Tally {
    /// The day counting began.
    since: Day,
    joined_in: BTreeMap<Day, Cohort>,
    weeks: BTreeMap<Day, Week>,
    /// People who used it, by day.
    days: BTreeMap<Day, u32>,
}

const TALLY: &str = "people.json";

/// A hosted server's people: the counts, and where they are kept.
#[derive(Debug)]
pub struct People {
    dir: PathBuf,
    tally: Mutex<Tally>,
}

impl People {
    /// Carry on with the counts `dir` holds, or begin today.
    pub fn open(dir: &Path) -> Result<People, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating the stats folder {}: {e}", dir.display()))?;
        let tally = read(dir)?.unwrap_or_else(|| Tally {
            since: unix_now() / DAY_S,
            ..Tally::default()
        });
        Ok(People {
            dir: dir.to_path_buf(),
            tally: Mutex::new(tally),
        })
    }

    /// Count everyone who signed up before counting began, so a week's return
    /// is out of all who joined and not only the ones seen since. The
    /// operator's `service` accounts joined nothing.
    pub fn enrol_existing(self: &Arc<People>, tenants: &Path, service: &crate::service_accounts::ServiceAccounts) -> Result<(), String> {
        let folders = std::fs::read_dir(tenants).map_err(|e| format!("reading the accounts under {}: {e}", tenants.display()))?;
        for folder in folders.filter_map(Result::ok) {
            let id = folder.file_name().to_str().and_then(|id| crate::tenant::TenantId::new(id).ok());
            if id.is_some_and(|id| id.signed_up() && !service.includes(&id)) {
                Person::new(self.clone(), folder.path()).enrol(None);
            }
        }
        Ok(())
    }

    /// The counts as the folder has them now, and the folder, held while they change.
    fn held(&self) -> (MutexGuard<'_, Tally>, Option<std::fs::File>) {
        let mut tally = self.tally.lock().unwrap_or_else(|e| e.into_inner());
        let folder = crate::folder_lock::hold(&self.dir);
        if let Ok(Some(kept)) = read(&self.dir) {
            *tally = kept;
        }
        (tally, folder)
    }

    fn change(&self, change: impl FnOnce(&mut Tally)) {
        let (mut tally, _folder) = self.held();
        change(&mut tally);
        if let Err(e) = write(&self.dir.join(TALLY), &*tally) {
            eprintln!("parcad: keeping the people counted in {}: {e}", self.dir.display());
        }
    }
}

/// One signed-up account, as the counts see it.
#[derive(Debug)]
pub struct Person {
    people: Arc<People>,
    root: PathBuf,
    /// As the account's folder last had it.
    progress: Mutex<Option<Progress>>,
}

impl Person {
    pub fn new(people: Arc<People>, root: PathBuf) -> Person {
        Person {
            people,
            root,
            progress: Mutex::new(None),
        }
    }

    /// Count this person among those who joined at `joined` (unix seconds),
    /// or when their folder says they did, unless they are counted already.
    pub fn enrol(&self, joined: Option<u64>) {
        let _folder = self.enrolled(joined);
    }

    /// Hold this person's progress as their folder has it now, enrolling them first if they are in no count.
    fn enrolled(&self, joined: Option<u64>) -> (MutexGuard<'_, Option<Progress>>, Option<std::fs::File>) {
        let mut held = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        let folder = crate::folder_lock::hold(&self.root);
        let counted_since = self.people.tally.lock().unwrap_or_else(|e| e.into_inner()).since;
        if let Some(kept) = read_json(&self.root.join(PROGRESS)).filter(|progress: &Progress| progress.counted_since == counted_since) {
            *held = Some(kept);
        }
        if held.is_some() {
            return (held, folder);
        }
        let day = joined.map(|at| at / DAY_S).or_else(|| joined_on(&self.root)).unwrap_or(unix_now() / DAY_S);
        let progress = Progress {
            counted_since,
            joined: monday(day),
            last: None,
            days: 0,
            step: Step::Joined,
            stopped_at: NOT_STARTED.to_string(),
        };
        self.keep(&progress);
        self.people.change(|tally| {
            let cohort = tally.joined_in.entry(progress.joined).or_default();
            cohort.people += 1;
            *cohort.stopped_at.entry(progress.stopped_at.clone()).or_default() += 1;
        });
        *held = Some(progress);
        (held, folder)
    }

    /// A call ended: the day it was used, the step it reached, and what it
    /// came to for someone with no file yet.
    pub fn called(&self, asked: Asked<'_>, outcome: Outcome, client: &str, now: u64) {
        if !asked_by_a_person(asked) {
            return;
        }
        self.advance(|progress, tally| {
            used_on(now / DAY_S, client, progress, tally);
            let cohort = tally.joined_in.entry(progress.joined).or_default();
            if outcome == Outcome::Answered {
                reach(step_of(asked), progress, cohort);
            }
            if let Some(came_to) = came_to(asked, outcome).filter(|_| progress.step < Step::Exported) {
                stop_at(came_to, progress, cohort);
            }
        });
    }

    /// A save built the part. The call that saved it answers for a script that
    /// does not build too, so [`Person::called`] cannot tell.
    pub fn saved_a_built_part(&self) {
        self.advance(|progress, tally| {
            let cohort = tally.joined_in.entry(progress.joined).or_default();
            reach(Step::Built, progress, cohort);
            if progress.step < Step::Exported {
                stop_at("built", progress, cohort);
            }
        });
    }

    /// A part was saved, first made on `life.born` and last saved before this
    /// on `life.saved`; `None` for a new part.
    pub fn saved(&self, life: Option<PartLife>, now: u64) {
        let today = now / DAY_S;
        if life.is_some_and(|life| life.saved == today) {
            return;
        }
        let age = life.map_or(0, |life| today.saturating_sub(life.born));
        self.people.change(|tally| {
            let parts = &mut tally.weeks.entry(monday(today)).or_default().parts;
            *match age {
                0 => &mut parts.first_day,
                1..=6 => &mut parts.days_2_7,
                _ => &mut parts.later,
            } += 1;
        });
    }

    /// Change this person and the counts together, and keep what changed.
    fn advance(&self, change: impl FnOnce(&mut Progress, &mut Tally)) {
        let (mut held, _folder) = self.enrolled(None);
        let Some(progress) = held.as_mut() else { return };
        let before = progress.clone();
        let (mut tally, _totals) = self.people.held();
        change(progress, &mut tally);
        if *progress == before {
            return;
        }
        self.keep(progress);
        if let Err(e) = write(&self.people.dir.join(TALLY), &*tally) {
            eprintln!("parcad: keeping the people counted in {}: {e}", self.people.dir.display());
        }
    }

    fn keep(&self, progress: &Progress) {
        if let Err(e) = write(&self.root.join(PROGRESS), progress) {
            eprintln!("parcad: keeping an account's progress at {}: {e}", self.root.display());
        }
    }
}

/// The first use of a day counts the day, the first of a week the week.
fn used_on(today: Day, client: &str, progress: &mut Progress, tally: &mut Tally) {
    if progress.last.is_some_and(|last| last >= today) {
        return;
    }
    let week = monday(today);
    let first_this_week = progress.last.is_none_or(|last| monday(last) != week);
    progress.days = if first_this_week { 1 } else { progress.days + 1 };
    progress.last = Some(today);
    *tally.days.entry(today).or_default() += 1;
    let used = tally.weeks.entry(week).or_default();
    *used.on_days.entry(progress.days).or_default() += 1;
    if first_this_week {
        *used.clients.entry(client.to_string()).or_default() += 1;
        let weeks_on = week.saturating_sub(progress.joined) / 7;
        if weeks_on > 0 {
            *tally.joined_in.entry(progress.joined).or_default().back.entry(weeks_on).or_default() += 1;
        }
    }
}

fn reach(step: Step, progress: &mut Progress, cohort: &mut Cohort) {
    if progress.step < Step::Built && step >= Step::Built {
        cohort.built += 1;
    }
    if progress.step < Step::Exported && step >= Step::Exported {
        cohort.exported += 1;
        leave(&progress.stopped_at, cohort);
    }
    progress.step = progress.step.max(step);
}

fn stop_at(came_to: &str, progress: &mut Progress, cohort: &mut Cohort) {
    if progress.stopped_at == came_to {
        return;
    }
    leave(&progress.stopped_at, cohort);
    *cohort.stopped_at.entry(came_to.to_string()).or_default() += 1;
    progress.stopped_at = came_to.to_string();
}

/// One person fewer stopped at `at`.
fn leave(at: &str, cohort: &mut Cohort) {
    if let Some(people) = cohort.stopped_at.get_mut(at) {
        *people = people.saturating_sub(1);
        if *people == 0 {
            cohort.stopped_at.remove(at);
        }
    }
}

/// Whether someone asked for this: a tool call, or a window building, saving
/// or exporting. An open tab polls the other routes with nobody at it.
fn asked_by_a_person(asked: Asked<'_>) -> bool {
    match asked {
        Asked::Tool(_) => true,
        Asked::Route(route) => {
            route == "POST /api/evaluate"
                || route.starts_with("POST /api/export/")
                || (route.ends_with(" /api/projects/{*name}") && !route.starts_with("GET "))
        }
    }
}

/// The step an answered call reaches. The window builds whatever part it
/// opens, a shipped one too, so only a model's build is a part built.
fn step_of(asked: Asked<'_>) -> Step {
    match asked {
        Asked::Tool("evaluate_part" | "edit_part") => Step::Built,
        Asked::Tool("export_part") => Step::Exported,
        Asked::Route(route) if route.starts_with("POST /api/export/") => Step::Exported,
        _ => Step::Joined,
    }
}

/// What a model's attempt at a part came to, as one of a closed set; `None`
/// for a call that attempts none.
fn came_to(asked: Asked<'_>, outcome: Outcome) -> Option<&'static str> {
    let Asked::Tool("evaluate_part" | "edit_part" | "save_project" | "export_part") = asked else {
        return None;
    };
    Some(match outcome {
        Outcome::Answered if matches!(asked, Asked::Tool("save_project")) => return None,
        Outcome::Answered => "built",
        Outcome::Limited(_) => "limited",
        Outcome::Failed { cause, .. } if crate::mcp::shut_by_door(cause) => "checks",
        Outcome::Failed { kind, .. } => kind,
    })
}

/// When a part was first made and last saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartLife {
    pub born: Day,
    pub saved: Day,
}

impl PartLife {
    /// From unix seconds.
    pub fn new(born: u64, saved: u64) -> PartLife {
        PartLife {
            born: born / DAY_S,
            saved: saved / DAY_S,
        }
    }
}

/// The day an account from before [`Progress`] joined: the day number 0.0.50
/// to 0.0.63 kept in `.since`, else its folder's birth.
fn joined_on(root: &Path) -> Option<Day> {
    let kept = std::fs::read_to_string(root.join(".since")).ok().and_then(|text| text.trim().parse().ok());
    kept.or_else(|| {
        let born = std::fs::metadata(root).ok()?.created().ok()?;
        Some(born.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() / DAY_S)
    })
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write(path: &Path, value: &impl serde::Serialize) -> std::io::Result<()> {
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, serde_json::to_vec(value).map_err(std::io::Error::other)?)?;
    std::fs::rename(&partial, path)
}

/// The counts in `dir`. Ones that do not read are an error: beginning again
/// would count everyone's return against no one joined.
fn read(dir: &Path) -> Result<Option<Tally>, String> {
    let path = dir.join(TALLY);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{} does not read ({e}): restore it from a backup, or move it away to begin counting again", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("reading {}: {e}", path.display())),
    }
}

// ------------------------------------------------------------------ the report

/// The counts as they answer a question. A number is `None` where counting
/// began too late to know it, or its week is still to come.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct Report {
    pub since: String,
    pub today: String,
    /// Newest week first.
    pub joined_in: Vec<JoinedIn>,
    /// Newest week first.
    pub weeks: Vec<WeekReport>,
    /// Newest day first, every day of the last [`DAYS_SHOWN`] since counting began.
    pub days: Vec<DayReport>,
}

/// The weeks after joining a report follows a cohort for.
pub const WEEKS_BACK: u64 = 4;
const DAYS_SHOWN: u64 = 14;

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct JoinedIn {
    /// The week's Monday.
    pub week: String,
    pub people: u32,
    pub built: Option<u32>,
    pub exported: Option<u32>,
    /// Who came back 1, 2, … [`WEEKS_BACK`] weeks later.
    pub back: Vec<Option<u32>>,
    pub stopped_at: Option<BTreeMap<String, u32>>,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct WeekReport {
    pub week: String,
    /// Whether counting ran for the whole week, and the week is over.
    pub whole: bool,
    pub people: u32,
    pub on_1_day: u32,
    pub on_2_3_days: u32,
    pub on_4_or_more: u32,
    pub clients: BTreeMap<String, u32>,
    pub parts: PartDays,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct DayReport {
    pub day: String,
    pub people: u32,
}

/// What `dir`'s counts say at `now`, or `None` before any were kept.
pub fn report(dir: &Path, now: u64) -> Result<Option<Report>, String> {
    Ok(read(dir)?.map(|tally| tally.report(now / DAY_S)))
}

impl Tally {
    fn report(&self, today: Day) -> Report {
        let this_week = monday(today);
        let counted = |week: Day| week >= self.since && week <= this_week;
        Report {
            since: name(self.since),
            today: name(today),
            joined_in: self
                .joined_in
                .iter()
                .rev()
                .map(|(&week, cohort)| JoinedIn {
                    week: name(week),
                    people: cohort.people,
                    built: counted(week).then_some(cohort.built),
                    exported: counted(week).then_some(cohort.exported),
                    back: (1..=WEEKS_BACK)
                        .map(|on| counted(week + on * 7).then(|| cohort.back.get(&on).copied().unwrap_or(0)))
                        .collect(),
                    stopped_at: counted(week).then(|| cohort.stopped_at.clone()),
                })
                .collect(),
            weeks: self
                .weeks
                .iter()
                .rev()
                .map(|(&week, used)| {
                    let at_least = |days: u32| used.on_days.get(&days).copied().unwrap_or(0);
                    WeekReport {
                        week: name(week),
                        whole: counted(week) && week < this_week,
                        people: at_least(1),
                        on_1_day: at_least(1) - at_least(2),
                        on_2_3_days: at_least(2) - at_least(4),
                        on_4_or_more: at_least(4),
                        clients: used.clients.clone(),
                        parts: used.parts,
                    }
                })
                .collect(),
            days: (self.since.max(today.saturating_sub(DAYS_SHOWN - 1))..=today)
                .rev()
                .map(|day| DayReport {
                    day: name(day),
                    people: self.days.get(&day).copied().unwrap_or(0),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday 2026-12-21, in unix seconds.
    const MON: u64 = 20_808 * DAY_S;
    const BUILD: Asked<'static> = Asked::Tool("evaluate_part");
    const EXPORT: Asked<'static> = Asked::Tool("export_part");
    const REFUSED: Outcome = Outcome::Failed { kind: "refused", cause: "refused" };

    struct Server {
        dir: PathBuf,
        people: Arc<People>,
    }

    impl Server {
        /// A server that began counting on [`MON`].
        fn new(name: &str) -> Server {
            let dir = std::env::temp_dir().join(format!("parcad-people-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("tenants")).unwrap();
            let began = Tally { since: MON / DAY_S, ..Tally::default() };
            write(&dir.join(TALLY), &began).unwrap();
            let people = Arc::new(People::open(&dir).unwrap());
            Server { dir, people }
        }

        fn restart(&mut self) {
            self.people = Arc::new(People::open(&self.dir).unwrap());
        }

        /// The account `id`, as the server opens it on its first call since it started.
        fn person(&self, id: &str, joined: Option<u64>) -> Person {
            let root = self.dir.join("tenants").join(id);
            std::fs::create_dir_all(&root).unwrap();
            let person = Person::new(self.people.clone(), root);
            person.enrol(joined);
            person
        }

        fn report(&self, now: u64) -> Report {
            report(&self.dir, now).unwrap().unwrap()
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_week_is_named_by_its_monday() {
        assert_eq!(name(MON / DAY_S), "2026-12-21");
        for day in 0..7 {
            assert_eq!(name(monday(MON / DAY_S + day)), "2026-12-21");
        }
        assert_eq!(name(monday(MON / DAY_S - 1)), "2026-12-14");
    }

    /// Two servers beside each other count each person once between them, and every person.
    #[cfg(unix)]
    #[test]
    fn two_servers_count_the_same_people_once() {
        let one = Server::new("beside");
        let other = Arc::new(People::open(&one.dir).unwrap());
        std::thread::scope(|scope| {
            for people in [&one.people, &other] {
                scope.spawn(|| {
                    for n in 0..50 {
                        let root = one.dir.join("tenants").join(format!("u-{n}"));
                        std::fs::create_dir_all(&root).unwrap();
                        Person::new(people.clone(), root).called(Asked::Tool("evaluate_part"), Outcome::Answered, "claude", MON);
                    }
                });
            }
        });
        let tally = read(&one.dir).unwrap().unwrap();
        assert_eq!((tally.joined_in.values().map(|cohort| cohort.people).sum::<u32>(), tally.days[&(MON / DAY_S)]), (50, 50));
    }

    /// A person is counted once at each step and once a day, however often
    /// they call and however often the server restarts.
    #[test]
    fn a_person_is_counted_once_across_calls_and_restarts() {
        let mut server = Server::new("once");
        for _ in 0..3 {
            server.restart();
            let person = server.person("u-a", Some(MON));
            for _ in 0..2 {
                person.called(BUILD, Outcome::Answered, "claude", MON + 60);
                person.called(EXPORT, Outcome::Answered, "claude", MON + 90);
            }
        }
        let report = server.report(MON + 100);
        let joined = &report.joined_in[0];
        assert_eq!((joined.people, joined.built, joined.exported), (1, Some(1), Some(1)), "{report:?}");
        assert_eq!(joined.stopped_at, Some(BTreeMap::new()), "someone with a file is stopped at nothing");
        assert_eq!((report.weeks[0].people, report.weeks[0].on_1_day), (1, 1));
        assert_eq!(report.days, [DayReport { day: "2026-12-21".into(), people: 1 }]);
        assert_eq!(report.weeks[0].clients, BTreeMap::from([("claude".to_string(), 1)]));
    }

    /// The days of a week, and coming back by weeks since joining: a week
    /// skipped is a week not come back in, and one ahead is not known.
    #[test]
    fn coming_back_is_counted_by_days_of_a_week_and_weeks_since_joining() {
        let server = Server::new("back");
        let often = server.person("u-a", Some(MON));
        for day in 0..4 {
            often.called(BUILD, Outcome::Answered, "claude", MON + day * DAY_S);
        }
        let later = server.person("u-b", Some(MON));
        later.called(BUILD, Outcome::Answered, "chatgpt", MON + 6 * DAY_S);
        later.called(BUILD, Outcome::Answered, "chatgpt", MON + 14 * DAY_S);

        let report = server.report(MON + 15 * DAY_S);
        assert_eq!(report.joined_in[0].back, [Some(0), Some(1), None, None]);
        let first = report.weeks.last().unwrap();
        assert_eq!((first.people, first.on_1_day, first.on_2_3_days, first.on_4_or_more), (2, 1, 0, 1), "{first:?}");
        assert!(first.whole && !report.weeks[0].whole, "the week in progress is not over");
        assert_eq!(report.days.iter().map(|day| day.people).sum::<u32>(), 4, "the first two of the six days are over 14 days ago");
    }

    /// Someone with no file is under the last thing that stopped them, and
    /// under nothing once they have one.
    #[test]
    fn the_ones_with_no_file_are_counted_by_what_stopped_them() {
        let server = Server::new("stopped");
        let person = server.person("u-a", Some(MON));
        server.person("u-b", Some(MON));
        let stopped = || server.report(MON).joined_in.remove(0).stopped_at.unwrap();
        let at = |words: &[(&str, u32)]| words.iter().map(|(word, n)| (word.to_string(), *n)).collect::<BTreeMap<_, _>>();
        person.called(Asked::Tool("read_docs"), Outcome::Answered, "claude", MON);
        assert_eq!(stopped(), at(&[("not_started", 2)]));
        person.called(BUILD, REFUSED, "claude", MON);
        assert_eq!(stopped(), at(&[("not_started", 1), ("refused", 1)]));
        person.called(Asked::Tool("save_project"), Outcome::Failed { kind: "invalid_request", cause: "print_thin" }, "claude", MON);
        assert_eq!(stopped(), at(&[("not_started", 1), ("checks", 1)]));
        person.called(Asked::Tool("save_project"), Outcome::Answered, "claude", MON);
        assert_eq!(stopped(), at(&[("not_started", 1), ("checks", 1)]), "an answered save says nothing of a build");
        person.saved_a_built_part();
        assert_eq!(stopped(), at(&[("built", 1), ("not_started", 1)]));
        person.called(EXPORT, Outcome::Answered, "claude", MON);
        person.called(BUILD, REFUSED, "claude", MON);
        assert_eq!(stopped(), at(&[("not_started", 1)]));
    }

    /// Someone from before counting began is among those who joined in their
    /// week; what they did then is unknown, and their return now is counted.
    #[test]
    fn people_from_before_are_enrolled_and_their_past_is_not_guessed() {
        let mut server = Server::new("before");
        let tenants = server.dir.join("tenants");
        for (id, since) in [("u-a", "20805"), ("u-b", "20803"), ("smoke", "20803")] {
            std::fs::create_dir_all(tenants.join(id)).unwrap();
            std::fs::write(tenants.join(id).join(".since"), since).unwrap();
        }
        for _ in 0..2 {
            server.restart();
            server.people.enrol_existing(&tenants, &Default::default()).unwrap();
        }
        assert!(!tenants.join("smoke").join(PROGRESS).exists(), "an account the operator named is no one who signed up");
        server.person("u-a", None).called(BUILD, Outcome::Answered, "claude", MON);
        let report = server.report(MON);
        assert_eq!(report.joined_in.len(), 1);
        let joined = &report.joined_in[0];
        assert_eq!((joined.week.as_str(), joined.people, joined.built, joined.exported), ("2026-12-14", 2, None, None));
        assert_eq!(joined.stopped_at, None);
        assert_eq!(joined.back, [Some(1), None, None, None]);
    }

    /// A window left open polls, and nobody is at it.
    #[test]
    fn an_open_tab_is_not_someone_using_it() {
        let server = Server::new("tab");
        let person = server.person("u-a", Some(MON));
        for route in ["GET /api/mcp", "POST /api/session/shown", "POST /api/measure", "GET /api/projects/{*name}"] {
            person.called(Asked::Route(route), Outcome::Answered, "browser", MON);
        }
        assert!(server.report(MON).weeks.is_empty());
        person.called(Asked::Route("PUT /api/projects/{*name}"), Outcome::Answered, "browser", MON);
        assert_eq!(server.report(MON).weeks[0].people, 1);
        person.called(Asked::Route("POST /api/export/3mf"), Outcome::Answered, "browser", MON);
        assert_eq!(server.report(MON).joined_in[0].exported, Some(1), "a file downloaded in the window is a file");
    }

    /// A part counts once on each day it is saved, by its age.
    #[test]
    fn a_part_is_counted_once_a_day_by_its_age() {
        let server = Server::new("parts");
        let person = server.person("u-a", Some(MON));
        let at = |day: u64| MON + day * DAY_S;
        person.saved(None, at(0));
        person.saved(Some(PartLife::new(at(0), at(0))), at(0) + 60);
        person.saved(Some(PartLife::new(at(0), at(0))), at(3));
        person.saved(Some(PartLife::new(at(0), at(3))), at(3) + 60);
        person.saved(Some(PartLife::new(at(0) - 30 * DAY_S, at(0))), at(4));
        assert_eq!(server.report(at(4)).weeks[0].parts, PartDays { first_day: 1, days_2_7: 1, later: 1 });
    }

    /// Counts moved away begin again with everyone, as their refusal says.
    #[test]
    fn counts_begun_again_enrol_everyone_again() {
        let mut server = Server::new("again");
        for day in 0..3 {
            server.person("u-a", Some(MON)).called(BUILD, Outcome::Answered, "claude", MON + day * DAY_S);
        }
        write(&server.dir.join(TALLY), &Tally { since: MON / DAY_S + 3, ..Tally::default() }).unwrap();
        server.restart();
        server.person("u-a", None).called(BUILD, Outcome::Answered, "claude", MON + 3 * DAY_S);
        let report = server.report(MON + 3 * DAY_S);
        assert_eq!(report.joined_in.iter().map(|joined| joined.people).sum::<u32>(), 1);
        assert_eq!((report.weeks[0].people, report.weeks[0].on_1_day), (1, 1));
    }

    /// Counts that do not read stop the server starting: new ones beside old
    /// marks would count returns against no one who joined.
    #[test]
    fn counts_that_do_not_read_are_refused_by_name() {
        let server = Server::new("broken");
        std::fs::write(server.dir.join(TALLY), "{").unwrap();
        let refused = People::open(&server.dir).unwrap_err();
        assert!(refused.contains("people.json") && refused.contains("backup"), "{refused}");
    }
}
