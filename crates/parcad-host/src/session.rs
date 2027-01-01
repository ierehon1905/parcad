//! The live session: which part is on screen, and what its script says.
//!
//! Part of the service layer, beside `service.rs` — the transports adapt it and
//! add nothing. Before this existed every MCP call was stateless: an agent
//! could save a file, but no event reached the open window, so the user's view
//! of the folder was correct and stale until they reloaded. This module is the
//! one place that knows what is on screen *now*, and the broadcast is how every
//! viewer finds out it changed.
//!
//! Three facts shape the design:
//!
//! - **Viewers push their own document back** on the editor's evaluation
//!   debounce. Without that, `get_session` would report the last thing an agent
//!   wrote rather than what the user has since typed — a stale answer dressed
//!   as a fresh one, which is the lie this codebase refuses everywhere else.
//! - **Every event carries the id of the viewer that originated it**, and each
//!   viewer ignores its own. That is the entire echo-loop prevention: two
//!   browser tabs and the desktop window all apply each other's changes and
//!   never their own reflection.
//! - **An identical push is a no-op** — no revision bump, no broadcast. A
//!   viewer that applies a remote change re-evaluates and pushes what it now
//!   shows; without this rule that push would ripple to every other viewer and
//!   back, forever, one debounce apart.
//!
//! There is deliberately no lock and no "agent is editing" state. An agent edit
//! is an ordinary edit: it lands in the editor's normal undo history and Cmd-Z
//! takes it back exactly like the user's own typing. A lock would have to be
//! explained; undo does not.

use crate::projects;
use crate::tenant::{self, TenantId};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex};
use tokio::sync::broadcast;

/// What is on screen, as every caller sees it — the state and the event are the
/// same shape, so a viewer that missed a broadcast can ask for the state and
/// treat the answer identically.
#[derive(Serialize, Clone, Debug, PartialEq, schemars::JsonSchema)]
pub struct Session {
    /// The open project's path, as `list_projects` spells it. `null` until
    /// something is opened.
    pub name: Option<String>,
    /// The script as the originating viewer last showed it. This is the
    /// document being typed, not the file on disk — saving is separate.
    pub script: String,
    /// The project's other files as the originating viewer holds them, by
    /// path: a module edited in a tab is on screen before it is saved. Empty
    /// for a project of one file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
    /// Bumped on every real change. Two viewers holding the same revision are
    /// showing the same text.
    pub revision: u64,
    /// The viewer that made this change: a window's own random id, or
    /// [`AGENT_ORIGIN`] for an edit that arrived over MCP. A viewer ignores
    /// events carrying its own id.
    pub origin: String,
    /// True when this revision is the project as the disk holds it, right after
    /// an open; false after any edit. A window marks its tabs saved on it, even
    /// when the project opened is the one it already shows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_disk: bool,
}

/// The origin an MCP edit carries. No window ever uses this id, so an agent's
/// change is applied by every viewer — which is the point of the feature.
pub const AGENT_ORIGIN: &str = "agent";

/// One tenant's screen: what is on it, who is told when it changes, and what
/// each window says it is showing. The desktop has one; a hosted server has
/// one per account, and an account with no window has an empty `viewers`, so
/// nothing there ever waits for a window to report.
struct Screen {
    state: Mutex<Session>,
    /// Sized for a burst of keystrokes across several viewers, not for
    /// history: a lagged receiver is told it lagged and can re-ask for the
    /// state.
    channel: broadcast::Sender<Session>,
    viewers: Mutex<Vec<(Shown, std::time::Instant)>>,
    shown: tokio::sync::Notify,
}

impl Screen {
    fn new() -> Screen {
        Screen {
            state: Mutex::new(Session {
                name: None,
                script: String::new(),
                files: BTreeMap::new(),
                revision: 0,
                origin: String::new(),
                from_disk: false,
            }),
            channel: broadcast::channel(64).0,
            viewers: Mutex::new(Vec::new()),
            shown: tokio::sync::Notify::new(),
        }
    }
}

static SCREENS: LazyLock<Mutex<HashMap<TenantId, Arc<Screen>>>> = LazyLock::new(Default::default);

/// The current tenant's screen, made the first time it is asked for.
fn screen() -> Arc<Screen> {
    let tenant = tenant::current();
    SCREENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(tenant.id.clone())
        .or_insert_with(|| Arc::new(Screen::new()))
        .clone()
}

/// Drop the screens of accounts that are gone.
pub(crate) fn forget(gone: impl Fn(&TenantId) -> bool) {
    SCREENS.lock().unwrap_or_else(|e| e.into_inner()).retain(|id, _| !gone(id));
}

/// What is on screen right now.
pub fn get() -> Session {
    screen().state.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Events from now on. Every real change to the session arrives on this
/// channel, whichever transport carries it onward.
pub fn subscribe() -> broadcast::Receiver<Session> {
    screen().channel.subscribe()
}

/// Record a change and tell every viewer, or do nothing if nothing changed.
///
/// The no-op path is load-bearing, not an optimisation: a viewer that applies a
/// remote change re-evaluates and pushes the text it now shows, and only this
/// rule stops that push from echoing to every other viewer and back forever.
///
/// `base` is the revision the pushed text was edited from. A viewer's push is
/// fire-and-forget on its debounce, so one that started before an agent's edit
/// can arrive after it; taking it would put the older script back under the
/// viewer's own id, which that viewer ignores. A push based on a revision some
/// other origin has since replaced is refused, and the current state returned.
pub fn push(name: Option<String>, script: String, origin: String, base: Option<u64>) -> Session {
    push_project(name, script, BTreeMap::new(), origin, base)
}

/// [`push`], with the project's other files as the viewer holds them.
pub fn push_project(
    name: Option<String>,
    script: String,
    files: BTreeMap<String, String>,
    origin: String,
    base: Option<u64>,
) -> Session {
    let screen = screen();
    let mut state = screen.state.lock().unwrap_or_else(|e| e.into_inner());
    if state.name == name && state.script == script && state.files == files {
        return state.clone();
    }
    if base.is_some_and(|base| base < state.revision) && state.origin != origin {
        return state.clone();
    }
    commit(&screen, &mut state, name, script, files, origin, false)
}

fn commit(
    screen: &Screen,
    state: &mut Session,
    name: Option<String>,
    script: String,
    files: BTreeMap<String, String>,
    origin: String,
    from_disk: bool,
) -> Session {
    state.name = name;
    state.script = script;
    state.files = files;
    state.revision += 1;
    state.origin = origin;
    state.from_disk = from_disk;
    // Nobody listening is fine — the desktop forwarder subscribes at startup,
    // but a headless test has no viewers and a push is still a push.
    let _ = screen.channel.send(state.clone());
    state.clone()
}

/// Open a project into the session, from disk.
///
/// Reads through `projects::read`, so the name is validated and the refusal
/// for a missing part names the fix.
pub fn open(name: &str, origin: &str) -> Result<Session, String> {
    let script = projects::read(name)?;
    let files = projects::modules(name)?;
    let screen = screen();
    let mut state = screen.state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(commit(&screen, &mut state, Some(name.to_string()), script, files, origin.to_string(), true))
}

/// Replace the open document's script — an ordinary edit, from a caller that
/// is not looking at the screen.
///
/// Always a new revision, even for identical text: that is how a caller makes
/// every window evaluate again when one is showing something stale.
///
/// Refused while nothing is open: a script with no project under it would be
/// on screen with nowhere to save, and the refusal says what to call instead.
pub fn set_script(script: String, origin: &str) -> Result<Session, String> {
    let screen = screen();
    let mut state = screen.state.lock().unwrap_or_else(|e| e.into_inner());
    let Some(name) = state.name.clone() else {
        return Err(
            "no project is open in the session yet. Call open_project with a name from \
             list_projects first — or the app has not loaded a part; ask the user to open one."
                .to_string(),
        );
    };
    let files = state.files.clone();
    Ok(commit(&screen, &mut state, Some(name), script, files, origin.to_string(), false))
}

/// Replace the open project's script and every other file on screen at once:
/// an earlier version put back, all of it.
pub fn set_project(script: String, files: BTreeMap<String, String>, origin: &str) -> Result<Session, String> {
    let screen = screen();
    let mut state = screen.state.lock().unwrap_or_else(|e| e.into_inner());
    let Some(name) = state.name.clone() else {
        return Err("no project is open in the session yet. Call open_project first.".to_string());
    };
    Ok(commit(&screen, &mut state, Some(name), script, files, origin.to_string(), false))
}

/// Replace one file of the open project on screen: `part.js` through
/// [`set_script`], a module beside it otherwise, which need not be saved yet.
pub fn set_file(file: &str, text: String, origin: &str) -> Result<Session, String> {
    if file == "part.js" {
        return set_script(text, origin);
    }
    let screen = screen();
    let mut state = screen.state.lock().unwrap_or_else(|e| e.into_inner());
    let Some(name) = state.name.clone() else {
        return Err(
            "no project is open in the session yet. Call open_project with a name from list_projects first."
                .to_string(),
        );
    };
    let script = state.script.clone();
    let mut files = state.files.clone();
    files.insert(file.to_string(), text);
    Ok(commit(&screen, &mut state, Some(name), script, files, origin.to_string(), false))
}

// ------------------------------------------------------------------ viewers

/// What one window last put on screen, as it reported it.
///
/// A broadcast reaching a window is not the window showing it: the evaluation
/// can fail, time out, or still be running. Without this an agent's
/// `set_script` returned the new revision while the window kept the old solid,
/// and nothing anywhere could tell the two apart.
#[derive(Serialize, Clone, Debug, PartialEq, schemars::JsonSchema)]
pub struct Viewer {
    /// The window's id, as its pushes carry it in `origin`.
    pub id: String,
    /// `desktop` or `browser`.
    pub kind: String,
    /// The session revision whose script this window last evaluated.
    pub revision: u64,
    /// Whether that evaluation built. When false the window is still drawing
    /// the last part that did build, beside `error`.
    pub built: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The volume the window measured, so a caller can check it shows the part
    /// it evaluated itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    /// Which of the part's variants it shows, for a part that declares them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Seconds since the report arrived.
    pub seconds_ago: u64,
    /// True past [`STALE`]: this window has not reported for a while, and is
    /// not evidence that the user is looking at anything. A slept tab and a
    /// closed one look identical from here.
    pub stale: bool,
}

/// A window that has not reported for this long is marked `stale`. A window
/// reports what it shows every 10 s while it is open (`engine.ts`), so
/// silence this long is a tab the browser has throttled, put to sleep or
/// closed — none of which is a user looking at the part.
pub const STALE: std::time::Duration = std::time::Duration::from_secs(30);

/// A window that has not reported for this long is gone as far as any caller
/// is concerned. Only a tab's SSE stream ending removes one sooner, and a tab
/// that slept, or a laptop that closed, never sends that.
pub const FORGOTTEN: std::time::Duration = std::time::Duration::from_secs(300);

/// A window's report, as a transport delivers it.
#[derive(serde::Deserialize, Debug)]
pub struct Shown {
    pub id: String,
    pub kind: String,
    pub revision: u64,
    pub built: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub volume_mm3: Option<f64>,
    #[serde(default)]
    pub variant: Option<String>,
}

/// Record what a window put on screen.
pub fn report_shown(shown: Shown) {
    report_shown_at(shown, std::time::Instant::now());
}

fn report_shown_at(shown: Shown, at: std::time::Instant) {
    let screen = screen();
    let mut viewers = screen.viewers.lock().unwrap_or_else(|e| e.into_inner());
    viewers.retain(|(v, _)| v.id != shown.id);
    viewers.push((shown, at));
    drop(viewers);
    screen.shown.notify_waiters();
}

/// A window's event stream: dropped when the tab closes, and the window's
/// report goes with it.
///
/// It keeps the screen it was opened on, because the server drops a stream
/// after the request that opened it, outside every tenant's scope.
pub struct Watching {
    screen: Arc<Screen>,
    viewer: String,
}

pub fn watching(viewer: String) -> Watching {
    Watching { screen: screen(), viewer }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.screen
            .viewers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(v, _)| v.id != self.viewer);
        self.screen.shown.notify_waiters();
    }
}

/// Every window heard from within [`FORGOTTEN`], newest first; the ones
/// silent past [`STALE`] say so.
pub fn viewers() -> Vec<Viewer> {
    viewers_at(&screen(), std::time::Instant::now())
}

fn viewers_at(screen: &Screen, now: std::time::Instant) -> Vec<Viewer> {
    let mut viewers = screen.viewers.lock().unwrap_or_else(|e| e.into_inner());
    viewers.retain(|(_, at)| now.duration_since(*at) < FORGOTTEN);
    let mut out: Vec<Viewer> = viewers
        .iter()
        .map(|(v, at)| {
            let silent = now.duration_since(*at);
            Viewer {
                id: v.id.clone(),
                kind: v.kind.clone(),
                revision: v.revision,
                built: v.built,
                error: v.error.clone(),
                volume_mm3: v.volume_mm3,
                variant: v.variant.clone(),
                seconds_ago: silent.as_secs(),
                stale: silent > STALE,
            }
        })
        .collect();
    out.sort_by_key(|v| v.seconds_ago);
    out
}

/// Wait until some live window reports a revision at or past `revision`, or
/// the budget runs out. Returns every window's state either way. A stale
/// window is not waited for: it may never report again, and a caller that
/// waited the whole budget on it would learn only that.
pub async fn wait_until_shown(revision: u64, budget: std::time::Duration) -> Vec<Viewer> {
    let screen = screen();
    let deadline = tokio::time::Instant::now() + budget;
    loop {
        let notified = screen.shown.notified();
        let now = viewers_at(&screen, std::time::Instant::now());
        let live: Vec<&Viewer> = now.iter().filter(|v| !v.stale).collect();
        if live.is_empty() || live.iter().any(|v| v.revision >= revision) {
            return now;
        }
        if tokio::time::timeout_at(deadline, notified).await.is_err() {
            return viewers_at(&screen, std::time::Instant::now());
        }
    }
}

/// The session with what each window is actually showing — the reply to a
/// caller that cannot see the screen.
#[derive(Serialize, Clone, Debug, schemars::JsonSchema)]
pub struct Live {
    #[serde(flatten)]
    pub session: Session,
    /// One entry per open window that has evaluated something. A window whose
    /// `revision` is below the session's has not caught up; one with `built`
    /// false is drawing an older part beside an error; one marked `stale` has
    /// not reported for over 30 s and is not evidence the user sees anything,
    /// and one silent for 300 s is left out. Empty when no window is open — a
    /// headless `parcad serve`, or the app minimised to nothing.
    pub viewers: Vec<Viewer>,
}

pub fn live() -> Live {
    Live {
        session: get(),
        viewers: viewers(),
    }
}

/// One of the open project's other files on screen, as a model is told of it.
#[derive(Serialize, Clone, Debug, schemars::JsonSchema)]
pub struct FileOnScreen {
    pub file: String,
    pub chars: usize,
}

/// The session as a model reads it: [`Live`], with the project's other files
/// named and sized rather than sent, since a library beside the part can be
/// many times the part; `read_project` with `file` returns one.
#[derive(Serialize, Clone, Debug, schemars::JsonSchema)]
pub struct Told {
    pub name: Option<String>,
    /// The script as the originating viewer last showed it. This is the
    /// document being typed, not the file on disk — saving is separate.
    pub script: String,
    /// The project's other files on screen, which may differ from the saved ones.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileOnScreen>,
    pub revision: u64,
    pub origin: String,
    pub viewers: Vec<Viewer>,
}

impl Live {
    pub fn told(self) -> Told {
        Told {
            name: self.session.name,
            script: self.session.script,
            files: self.session.files.iter().map(|(file, text)| FileOnScreen { file: file.clone(), chars: text.chars().count() }).collect(),
            revision: self.session.revision,
            origin: self.session.origin,
            viewers: self.viewers,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Each test runs as a tenant of its own, so it has a screen of its own:
    /// nothing to lock and nothing to put back. Inside another scope it keeps
    /// that scope's folder; outside one it gets a scratch folder, never the user's.
    pub(crate) fn scoped<T>(work: impl FnOnce() -> T) -> T {
        let outer = tenant::current();
        if outer.id.as_str() != "local" {
            return tenant::scope(tenant::tests::local_at(&outer.root), work);
        }
        crate::projects::tests::scoped(|_| work())
    }

    /// Two accounts on one server: what one puts on its screen is not on the
    /// other's, and the other's "@session" names nothing.
    #[test]
    fn an_account_sees_only_its_own_screen() {
        let tenants = tenant::tests::fresh_root("tenants");
        let a = tenant::tests::hosted_at("a", &tenants);
        let b = tenant::tests::hosted_at("b", &tenants);
        let mut heard_by_b = tenant::scope(b.clone(), subscribe);
        tenant::scope(a.clone(), || {
            push(Some("bracket".into()), "return box(1,1,1);".into(), "tab-a".into(), None)
        });

        tenant::scope(b.clone(), || {
            assert_eq!(get().name, None, "nothing is open on the other account's screen");
            assert!(heard_by_b.try_recv().is_err(), "another account's change is not broadcast here");
            let error = set_script("return box(2,2,2);".into(), AGENT_ORIGIN).expect_err("nothing is open");
            assert!(error.contains("open_project"), "{error}");
        });
        assert_eq!(tenant::scope(a, || get().name), Some("bracket".to_string()));
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn a_push_bumps_the_revision_and_reaches_a_subscriber() {
        scoped(|| {
            let mut events = subscribe();
            let before = get().revision;
            let pushed = push(Some("bracket".into()), "return box(1,1,1);".into(), "tab-a".into(), None);
            assert_eq!(pushed.revision, before + 1);
            assert_eq!(pushed.origin, "tab-a");

            let event = events.try_recv().expect("the change was broadcast");
            assert_eq!(event, pushed);
            assert_eq!(get(), pushed);
        })
    }

    /// The rule that breaks the echo loop: a viewer re-pushing what it was just
    /// sent must not ripple back out to everyone else.
    #[test]
    fn an_identical_push_is_a_no_op_and_broadcasts_nothing() {
        scoped(|| {
            push(Some("bracket".into()), "return box(1,1,1);".into(), "tab-a".into(), None);
            let mut events = subscribe();
            let again = push(Some("bracket".into()), "return box(1,1,1);".into(), "tab-b".into(), None);
            // Unchanged, including the origin — this is the same change, not a
            // new one that happens to look alike.
            assert_eq!(again.origin, "tab-a");
            assert!(events.try_recv().is_err(), "an echo would loop forever");
        })
    }

    #[test]
    fn a_script_cannot_be_set_before_anything_is_open() {
        scoped(|| {
            let error = set_script("return box(1,1,1);".into(), AGENT_ORIGIN)
                .expect_err("nothing is open");
            assert!(error.contains("open_project"), "the refusal names the fix: {error}");
        })
    }

    #[test]
    fn setting_the_script_keeps_the_open_name() {
        scoped(|| {
            push(Some("bracket".into()), "return box(1,1,1);".into(), "tab-a".into(), None);
            let edited = set_script("return box(2,2,2);".into(), AGENT_ORIGIN)
                .expect("a project is open");
            assert_eq!(edited.name.as_deref(), Some("bracket"));
            assert_eq!(edited.origin, AGENT_ORIGIN);
            assert_eq!(edited.script, "return box(2,2,2);");
        })
    }

    /// An agent opening the part a window already shows, after its files changed
    /// on disk, left every tab marked unsaved: the window could not tell the
    /// disk's text from an edit. An open says so; an edit after it does not.
    #[test]
    fn an_open_is_the_disk_s_text_and_an_edit_after_it_is_not() {
        scoped(|| {
            let name = format!("from-disk-{}", std::process::id());
            projects::write(&name, "return box(1,1,1);").expect("a part to open");
            let opened = open(&name, AGENT_ORIGIN).expect("it opens");
            assert!(opened.from_disk, "{opened:?}");
            assert_eq!(serde_json::to_value(&opened).unwrap()["from_disk"], true);
            let edited = set_script("return box(2,2,2);".into(), AGENT_ORIGIN).unwrap();
            assert!(!edited.from_disk, "an edit is not what the disk holds");
            assert!(serde_json::to_value(&edited).unwrap().get("from_disk").is_none(), "false is left off the wire");
            assert!(open(&name, AGENT_ORIGIN).unwrap().from_disk, "opening the same part again is from disk too");
        })
    }

    /// A viewer's debounced push that started before an agent's edit must not
    /// land after it and put the older script back.
    #[test]
    fn a_push_based_on_a_replaced_revision_is_refused() {
        scoped(|| {
            let typed = push(Some("bracket".into()), "return box(1,1,1);".into(), "tab-a".into(), None);
            let agent = set_script("return box(2,2,2);".into(), AGENT_ORIGIN).unwrap();
            let late = push(
                Some("bracket".into()),
                "return box(1,1,3);".into(),
                "tab-a".into(),
                Some(typed.revision),
            );
            assert_eq!(late, agent, "the agent's edit stands");
            let after = push(
                Some("bracket".into()),
                "return box(2,2,3);".into(),
                "tab-a".into(),
                Some(agent.revision),
            );
            assert_eq!(after.revision, agent.revision + 1, "an up-to-date push lands");
        })
    }

    fn shown(id: &str, revision: u64) -> Shown {
        Shown {
            id: id.into(),
            kind: "browser".into(),
            revision,
            built: true,
            error: None,
            volume_mm3: Some(1.0),
            variant: None,
        }
    }

    /// A tab last seen two hours ago was still a viewer, a revision behind,
    /// with a volume from a part that no longer existed, and a model read it
    /// as the window having built its part.
    #[test]
    fn a_silent_window_goes_stale_and_is_then_forgotten() {
        scoped(|| {
            let now = std::time::Instant::now();
            report_shown_at(shown("fresh", 3), now);
            report_shown_at(shown("napping", 2), now - STALE - std::time::Duration::from_secs(1));
            report_shown_at(shown("gone", 1), now - FORGOTTEN);
            let screen = screen();
            let seen = viewers_at(&screen, now);
            let by_id: Vec<(&str, bool, u64)> = seen.iter().map(|v| (v.id.as_str(), v.stale, v.seconds_ago)).collect();
            assert_eq!(by_id, [("fresh", false, 0), ("napping", true, 31)]);
            // Forgotten for good, not just left out of one reply.
            assert_eq!(screen.viewers.lock().unwrap().len(), 2);
        })
    }

    /// A hosted server panicked here: it drops a closed tab's stream outside
    /// every account's scope, and the stream asked which account it was in.
    /// Dropped under another account, it still forgets only its own window.
    #[test]
    fn a_closed_window_is_forgotten_on_its_own_accounts_screen() {
        let tenants = tenant::tests::fresh_root("watching");
        let a = tenant::tests::hosted_at("a", &tenants);
        let b = tenant::tests::hosted_at("b", &tenants);
        let stream = tenant::scope(a.clone(), || {
            report_shown(shown("tab", 1));
            watching("tab".into())
        });
        tenant::scope(b.clone(), || report_shown(shown("tab", 1)));
        tenant::scope(b.clone(), || drop(stream));
        assert!(tenant::scope(a, viewers).is_empty(), "the closed tab is still a viewer");
        assert_eq!(tenant::scope(b, viewers).len(), 1, "another account's window of the same id went too");
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// Nothing live to wait for returns at once rather than after the budget.
    #[test]
    fn a_wait_does_not_hold_for_a_stale_window() {
        scoped(|| {
            let now = std::time::Instant::now();
            report_shown_at(shown("napping", 1), now - STALE - std::time::Duration::from_secs(1));
            let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
            let started = std::time::Instant::now();
            let seen = runtime.block_on(wait_until_shown(5, std::time::Duration::from_secs(5)));
            assert!(started.elapsed() < std::time::Duration::from_secs(1), "waited on a window that may never report");
            assert_eq!(seen.len(), 1);
            assert!(seen[0].stale);
        })
    }

    #[test]
    fn setting_the_same_script_again_is_a_new_revision() {
        scoped(|| {
            push(Some("bracket".into()), "return box(1,1,1);".into(), "tab-a".into(), None);
            let first = set_script("return box(2,2,2);".into(), AGENT_ORIGIN).unwrap();
            let mut events = subscribe();
            let again = set_script("return box(2,2,2);".into(), AGENT_ORIGIN).unwrap();
            assert_eq!(again.revision, first.revision + 1);
            assert!(events.try_recv().is_ok(), "every window is told to evaluate again");
        })
    }
}
