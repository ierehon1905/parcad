//! A person who has not signed in yet, and the part they make meanwhile.
//!
//! Claude speaks a protocol with no session: each call arrives by itself, and nothing in it tells one
//! guest from another. So what a guest makes is found by its own name, which ends in a key nobody can
//! guess. Only this host gives a key out, and each is a folder of its own, kept for a day: ten letters
//! that name no folder are part of what a person called their part, as in `cable-management`.
//! The first call an account makes with that name moves the part into the account.
//! docs/HOSTING.md, "A first part before sign-in".

use crate::limits::{kind, unix_now, Gate, Kind, Limits};
use crate::projects;
use crate::stats::{self, Stats};
use crate::tenant::{self, Policy, Tenant, TenantId};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long a guest's part waits for its owner to sign in.
pub const LIFETIME: Duration = Duration::from_secs(86_400);

/// Calls of the tools that build, for all guests together, in a UTC day. Past it a guest is asked to sign in.
const BUILDS_A_DAY: u32 = 2_000;

/// What a guest may call. Every other tool is the 401 that Claude answers with its Connect card.
const OPEN: &[&str] = &[
    "read_docs",
    "list_projects",
    "get_session",
    "check_selector",
    "evaluate_part",
    "edit_part",
    "view_part",
    "watch_part",
    "list_entities",
    "inspect_treatment_target",
    "probe_part",
    "measure_wall_thickness",
    "check_fit",
    "save_project",
    "open_project",
    "read_project",
    "list_snapshots",
    "restore_snapshot",
];

/// What a guest's own part is signed in for.
const SIGNS_IN: &[&str] = &["export_part", "share_part"];

/// 32 letters to the power of this is 2^50 names, each gone in a day.
const KEY_LETTERS: usize = 10;
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

fn new_key() -> String {
    let mut bytes = [0u8; KEY_LETTERS];
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes.iter().map(|byte| LETTERS[usize::from(*byte) % LETTERS.len()] as char).collect()
}

/// A part's name without its key, and the key: `Mounts/bracket-k3f9x2a7wq`. Whether those ten letters are a key
/// at all, only the guests' folder says: one English word in five of that length is made of these letters.
fn keyed(name: &str) -> Option<(&str, &str)> {
    let (plain, key) = name.rsplit_once('-')?;
    let is_key = key.len() == KEY_LETTERS && key.bytes().all(|b| LETTERS.contains(&b));
    (is_key && !plain.is_empty() && !plain.ends_with('/')).then_some((plain, key))
}

/// The argument of `tool` that names a saved part.
fn naming(tool: &str) -> &'static str {
    match tool {
        "save_project" | "open_project" | "read_project" => "name",
        // The page drawn before the sign-in goes on asking for its part.
        "parts_page" => "link",
        _ => "project",
    }
}

/// A call let in from somebody who has not signed in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Visit {
    pub(crate) id: TenantId,
    /// Whether the person's own press made the call, and not the model.
    pub(crate) pressed: bool,
}

/// Everyone who has not signed in, on a server that builds a first part for them.
#[derive(Debug)]
pub(crate) struct Guests {
    folder: PathBuf,
    /// The builds of all guests together, half of the server's and at least one: the other half is never theirs.
    line: Gate,
    /// The UTC day, and the calls that built in it.
    built: Mutex<(u64, u32)>,
    stats: Option<Arc<Stats>>,
}

impl Guests {
    /// Keep guests' parts in `folder`, outside `tenants` so that nothing that walks the accounts meets one.
    pub(crate) fn open(folder: PathBuf, tenants: &Path, policy: &Policy) -> Result<Guests, String> {
        let unready = |e| format!("the guests' folder {}: {e}", folder.display());
        std::fs::create_dir_all(&folder).map_err(unready)?;
        let folder = folder.canonicalize().map_err(unready)?;
        let tenants = &tenants.canonicalize().map_err(|e| format!("the tenants folder {}: {e}", tenants.display()))?;
        if folder.starts_with(tenants) {
            return Err(format!("{} is inside {}, where it would be an account: name a folder beside it", folder.display(), tenants.display()));
        }
        if !on_one_disk(&folder, tenants) {
            return Err(format!("{} and {} are on different disks, and a guest's part is moved from one to the other: name a folder on the accounts' disk", folder.display(), tenants.display()));
        }
        let line = Gate::new(policy.server.cap().map(|cap| (cap / 2).max(1)));
        Ok(Guests { folder, line, built: Mutex::default(), stats: policy.stats.clone() })
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn line(&self) -> Gate {
        self.line.same_line()
    }

    pub(crate) fn has(&self, guest: &TenantId) -> bool {
        self.folder.join(guest.as_str()).is_dir()
    }

    /// The key `name` ends in, when this host gave it out.
    fn key_in<'n>(&self, name: &'n str) -> Option<&'n str> {
        keyed(name).map(|(_, key)| key).filter(|key| self.has(&TenantId::guest(key)))
    }

    /// What the call of `visit` is held to: enough for a first part and its changes. Each call comes by itself, so
    /// only what is read from the part's folder adds up; the line and `BUILDS_A_DAY` hold all guests together.
    pub(crate) fn policy(&self, account: &Policy, visit: &Visit) -> Policy {
        let mut policy = account.clone();
        policy.limits = Limits {
            build_seconds_per_day: Some(300),
            build_seconds_per_month: Some(300),
            exports_per_day: Some(0),
            storage_bytes: Some(5 * 1024 * 1024),
            part_lifetime: Some(LIFETIME),
            shared_parts: Some(0),
            ..account.limits
        };
        // A model that opens the guest's bracket by its plain name would be shown the example of that name.
        policy.shipped = policy.shipped.filter(|_| visit.pressed);
        policy
    }

    /// Whose folder a call with no bearer works in. `None` is a call that needs an account.
    pub(crate) fn admitted(&self, body: &[u8]) -> Option<Visit> {
        let call: Value = serde_json::from_slice(body).ok()?;
        if call["method"] != "tools/call" {
            return None;
        }
        let whose = self.whose(&call);
        if let (None, Some(stats)) = (&whose, &self.stats) {
            stats.guest_asked_to_sign_in();
        }
        whose.map(|key| Visit { id: TenantId::guest(&key), pressed: pressed(&call) })
    }

    /// The key a guest's call goes by: its part's, or a new one.
    fn whose(&self, call: &Value) -> Option<String> {
        let tool = call.pointer("/params/name")?.as_str()?;
        let no_arguments = Map::new();
        let arguments = call.pointer("/params/arguments").and_then(Value::as_object).unwrap_or(&no_arguments);
        let named = arguments.get(naming(tool)).and_then(Value::as_str);
        let key = named.and_then(|name| self.key_in(name)).map(str::to_string);
        let let_in = match tool {
            "my_parts" | "parts_page" => pressed(call),
            // The very script the part has: the person wants to keep it.
            "save_project" if self.has_already(arguments) => false,
            // Asked for by a name with no key, the call would find no part once the person had signed in: `gone` answers.
            tool if SIGNS_IN.contains(&tool) => named.is_some() && key.is_none(),
            tool => OPEN.contains(&tool) && (kind(tool) != Kind::Build || self.within_the_day()),
        };
        let_in.then(|| key.unwrap_or_else(new_key))
    }

    /// Whether a guest's part is saved with the same script again.
    fn has_already(&self, saved: &Map<String, Value>) -> bool {
        let text = |field: &str| saved.get(field).and_then(Value::as_str);
        let (Some(name), Some(script)) = (text("name"), text("script")) else { return false };
        let Some(key) = self.key_in(name).filter(|_| projects::names(name)) else { return false };
        let kept = self.folder.join(TenantId::guest(key).as_str()).join(format!("{name}.{}/{}", projects::BUNDLE, projects::SOURCE));
        std::fs::read_to_string(kept).is_ok_and(|kept| kept.trim() == script.trim())
    }

    /// Count one build against what all guests share today.
    fn within_the_day(&self) -> bool {
        let mut built = self.built.lock().unwrap_or_else(|e| e.into_inner());
        let day = unix_now() / 86_400;
        if built.0 != day {
            *built = (day, 0);
        }
        built.1 += 1;
        built.1 <= BUILDS_A_DAY
    }
}

/// Whether a folder can be moved from one to the other whole.
fn on_one_disk(one: &Path, other: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let disk = |folder: &Path| folder.metadata().map(|meta| meta.dev()).ok();
        disk(one).is_some() && disk(one) == disk(other)
    }
    #[cfg(not(unix))]
    {
        one.components().next() == other.components().next()
    }
}

/// Whether the person's own press in Claude made the call, on the page or in the library, and the model did not.
/// A 401 to it shows "Not available" and no Connect card.
fn pressed(call: &Value) -> bool {
    call.pointer("/params/_meta/io.modelcontextprotocol~1clientInfo/name").and_then(Value::as_str) == Some("claude-ai")
}

/// Whether a POST body reads the page a chat draws a part with, the one resource there is.
pub(crate) fn reads_the_viewer(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok_and(|message| message["method"] == "resources/read")
}

/// Whether the work in progress is for a person who has not signed in.
pub(crate) fn served() -> bool {
    tenant::current().id.guest_key().is_some()
}

/// Whether the call is a guest's with no part saved: their folder is not there to be read.
pub(crate) fn has_no_folder() -> bool {
    served() && !tenant::current().root.is_dir()
}

/// Refuse a call from a request that was let in to list the tools and nothing more.
pub(crate) fn may_only_list(tenant: &Tenant) -> Result<(), rmcp::ErrorData> {
    if !tenant.id.is_visitor() {
        return Ok(());
    }
    let why = "sign in first: this server lists its tools to anyone and runs them for an account";
    Err(rmcp::ErrorData::invalid_request(why, None))
}

/// Why a guest's call cannot go on: no part of theirs has that name. Said in words, since a model opens a part by its
/// plain name beside the very call that saves it, and a 401 there would ask for the sign-in before the part was seen.
pub(crate) fn gone(guest: &Arc<Tenant>, tool: &str, arguments: Option<&Map<String, Value>>) -> Option<String> {
    if guest.id.guest_key().is_none() || matches!(tool, "save_project" | "parts_page") {
        return None;
    }
    let named = arguments?.get(naming(tool))?.as_str()?;
    if tenant::scope(guest.clone(), || projects::taken(named)).unwrap_or(true) {
        return None;
    }
    Some(format!(
        "no part {named:?} here, and the user is not signed in. A part saved in this chat goes by exactly the name \
         save_project's reply gives it, and is kept for one day: use that name, or save the script again. Only for a \
         part the user made before, call my_parts, and their chat asks them to sign in."
    ))
}

/// A guest's part as they read it: the title a name gives, without the key at its end.
pub(crate) fn title_without_key(path: &str, title: &str) -> String {
    let plain = keyed(path).and_then(|(_, key)| title.strip_suffix(key));
    plain.map_or(title, str::trim_end).to_string()
}

/// Give a call's part the name it is kept under: a guest's new part gets its key, and a part made before signing in
/// is brought into the account that names it.
pub(crate) fn name_as_kept(tenant: &Arc<Tenant>, tool: &str, arguments: &mut Map<String, Value>) {
    let Some(Value::String(named)) = arguments.get_mut(naming(tool)) else { return };
    let Some(key) = tenant.id.guest_key() else {
        if let Some(now) = tenant::scope(tenant.clone(), || brought_in(named)) {
            *named = now;
        }
        return;
    };
    if tool == "save_project" {
        // No other call of a guest's makes their folder.
        let _ = std::fs::create_dir_all(&tenant.root);
        if keyed(named).is_none_or(|(_, theirs)| theirs != key) {
            *named = format!("{named}-{key}");
        }
    }
}

/// Where an account keeps what the old names of its parts became, a file for each key: the chat goes on calling a part
/// by the name it had.
const BROUGHT_IN: &str = ".claimed";

/// One part is brought in at a time in this process, which the folder's lock alone does not give on Windows.
static BRINGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the account in scope calls the part a guest knew as `named`, which is moved into it the first time.
fn brought_in(named: &str) -> Option<String> {
    let (plain, key) = keyed(named)?;
    // A part of the account's own is what its name means.
    if projects::taken(named).unwrap_or(true) {
        return None;
    }
    let account = tenant::current();
    let names = account.root.join(BROUGHT_IN);
    let became = || -> BTreeMap<String, String> { std::fs::read(names.join(key)).ok().and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default() };
    let known = || became().remove(named);
    if let Some(name) = known() {
        return Some(name);
    }
    let waiting = account.guests.as_ref()?.join(TenantId::guest(key).as_str());
    // The model and the page both call right after a sign-in, and the second finds what the first has done.
    let _held = (BRINGING.lock().unwrap_or_else(|e| e.into_inner()), crate::folder_lock::hold(&waiting));
    if let Some(name) = known() {
        return Some(name);
    }
    if !waiting.join(format!("{named}.{}", projects::BUNDLE)).is_dir() {
        return None;
    }
    let name = (1..100)
        .map(|n| if n == 1 { plain.to_string() } else { format!("{plain}-{n}") })
        .find(|name| projects::taken(name).is_ok_and(|taken| !taken))?;
    if let Err(e) = projects::bring_in(&waiting, named, &name) {
        eprintln!("parcad: a part made before signing in did not come into its account: {e}");
        return None;
    }
    let mut all = became();
    all.insert(named.to_string(), name.clone());
    let partial = names.join(format!("{key}.partial"));
    let kept = std::fs::create_dir_all(&names)
        .and_then(|()| std::fs::write(&partial, serde_json::json!(all).to_string()))
        .and_then(|()| std::fs::rename(&partial, names.join(key)));
    if let Err(e) = kept {
        eprintln!("parcad: keeping what the name of a part became: {e}");
    }
    stats::guest_part_kept(&account);
    crate::bucket::send_soon(&account);
    Some(name)
}

/// What a guest's reply adds for the model: what is kept, for how long, and which call asks for the sign-in.
pub(crate) fn told(tool: &str) -> Option<&'static str> {
    if !served() {
        return None;
    }
    Some(match tool {
        "list_projects" => {
            "The user is not signed in, so nothing of theirs is listed. Make a new part as usual: that needs no \
             sign-in. Only for a part they made before, call my_parts, and their chat asks them to sign in."
        }
        "my_parts" => {
            "The user is not signed in, so the page shows them what to ask for first, and none of the parts they may \
             have. Once they ask for those, call my_parts: their chat then asks them to sign in. Make a new part as \
             usual: that needs no sign-in."
        }
        _ => {
            "The user is not signed in, so this part is kept for one day, under exactly this name: use it in calls, \
             and tell the user the name without its last ten letters. Show the part now with open_project, and end \
             your answer by asking what to change and whether they want the file. export_part, share_part and \
             photograph_part make their chat ask them to sign in: call one only once they ask for a file, a link or \
             a photo; a wish to 3D print is not that yet. Asked to keep the part or to save it to their account, call \
             my_parts: their chat asks them to sign in. Once they have, open_project with this name keeps it there."
        }
    })
}

/// Delete the guests past their day, now and every hour.
pub(crate) fn sweep_every_hour(guests: PathBuf) {
    std::thread::spawn(move || loop {
        sweep(&guests);
        std::thread::sleep(Duration::from_secs(3_600));
    });
}

fn sweep(guests: &Path) {
    for entry in std::fs::read_dir(guests).into_iter().flatten().filter_map(Result::ok) {
        if !entry.file_name().to_str().is_some_and(TenantId::names_a_guest) {
            continue;
        }
        // Nobody brings a part into their account out of a folder half deleted.
        let _held = crate::folder_lock::hold(&entry.path());
        if entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > LIFETIME)) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    crate::session::forget(|id| id.guest_key().is_some() && !guests.join(id.as_str()).is_dir());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tenant::tests::{fresh_root, hosted_at};
    use crate::tenant::Accounts;
    use serde_json::json;

    /// A server that welcomes guests and ships one example, `bracket`.
    struct Host {
        dir: PathBuf,
        accounts: Accounts,
        /// What the edge in front signs with.
        pair: ring::signature::Ed25519KeyPair,
    }

    impl Host {
        fn new(name: &str) -> Host {
            let dir = fresh_root(name);
            for folder in ["tenants", "shipped"] {
                std::fs::create_dir_all(dir.join(folder)).unwrap();
            }
            std::fs::write(dir.join("shipped/bracket.js"), "return box(1,2,3);").unwrap();
            std::fs::write(dir.join("tokens"), "").unwrap();
            let policy = Policy { shipped: Some(dir.join("shipped")), stats: Some(Arc::new(Stats::open(&dir.join("stats")).unwrap())), ..Policy::hosted() };
            let links = crate::signing::tests::links(crate::tenant::PublicHost::parse("parcad.example.com").unwrap());
            let (pair, edge) = crate::edge::tests::edge();
            let accounts = Accounts::read(&dir.join("tokens"), &dir.join("tenants"), links).unwrap().trusting(edge).governed(policy);
            Host { accounts: accounts.welcoming_guests(dir.join("guests")).unwrap(), dir, pair }
        }

        fn guests(&self) -> &Guests {
            self.accounts.guests().unwrap()
        }

        fn visit(&self, client: &str, tool: &str, arguments: Value) -> Option<Visit> {
            let meta = json!({ "io.modelcontextprotocol/clientInfo": { "name": client } });
            self.guests().admitted(&serde_json::to_vec(&json!({ "method": "tools/call", "params": { "name": tool, "arguments": arguments, "_meta": meta } })).unwrap())
        }

        fn by_the_model(&self, tool: &str, arguments: Value) -> Option<Visit> {
            self.visit("claude-code", tool, arguments)
        }

        /// The call as it goes on to the tool, and whose it is.
        fn goes_on(&self, client: &str, tool: &str, arguments: Value) -> (Arc<Tenant>, Map<String, Value>) {
            let visit = self.visit(client, tool, arguments.clone()).expect("let in");
            let guest = self.accounts.guest(self.guests(), visit);
            let mut arguments = arguments.as_object().unwrap().clone();
            name_as_kept(&guest, tool, &mut arguments);
            (guest, arguments)
        }

        /// A guest saves `script` as `name`, and what the reply calls it.
        fn saves(&self, name: &str, script: &str) -> (Arc<Tenant>, String) {
            let (guest, arguments) = self.goes_on("claude-code", "save_project", json!({ "name": name, "script": script }));
            let kept = arguments["name"].as_str().unwrap().to_string();
            tenant::scope(guest.clone(), || projects::write(&kept, script)).unwrap();
            (guest, kept)
        }

        fn account(&self, id: &str) -> Arc<Tenant> {
            let mut account = Arc::try_unwrap(hosted_at(id, &self.dir.join("tenants"))).expect("nobody else holds it");
            account.guests = Some(self.guests().folder().to_path_buf());
            Arc::new(account)
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// What `account`'s call names after it has been let in.
    fn named_by(account: &Arc<Tenant>, tool: &str, named: &str) -> String {
        let mut arguments = json!({ naming(tool): named }).as_object().unwrap().clone();
        name_as_kept(account, tool, &mut arguments);
        arguments[naming(tool)].as_str().unwrap().to_string()
    }

    #[test]
    fn only_the_edges_word_lets_a_guest_in() {
        let host = Host::new("guests-word");
        let refused = |authorization: Option<&str>| host.accounts.resolve(authorization).expect_err("nobody has signed in");
        let straight = refused(None);
        assert!(host.accounts.visitor(&straight).is_none() && host.accounts.guests_for(&straight).is_none(), "the host answers whoever finds its address");
        let vouched = refused(Some(&format!("Bearer {}", crate::edge::tests::pass(&host.pair, "-visitor", unix_now()))));
        assert!(host.accounts.visitor(&vouched).is_some() && host.accounts.guests_for(&vouched).is_some());
        let named = refused(Some(&format!("Bearer {}", crate::edge::tests::pass(&host.pair, "-guest-abcdefghjk", unix_now()))));
        assert!(host.accounts.visitor(&named).is_none(), "and a guest's own id is given by the host alone");
    }

    #[test]
    fn a_guest_saves_under_a_key_and_comes_back_by_it() {
        let host = Host::new("guests-key");
        let (made, name) = host.saves("Mounts/bracket", "return box(1,1,1);");
        assert!(name.starts_with("Mounts/bracket-") && keyed(&name).is_some(), "{name}");
        let (again, arguments) = host.goes_on("claude-code", "edit_part", json!({ "project": name, "edits": [] }));
        assert_eq!((made.id.clone(), arguments["project"].as_str()), (again.id.clone(), Some(name.as_str())));
        assert!(made.root.starts_with(host.guests().folder()), "{}", made.root.display());
        let (other, _) = host.saves("Mounts/bracket", "return box(1,1,1);");
        assert_ne!(made.id, other.id, "two guests never share a folder");
    }

    #[test]
    fn what_belongs_to_an_account_asks_for_one() {
        let host = Host::new("guests-asks");
        let (_, kept) = host.saves("bracket", "return box(1,2,3);");
        let asking = [
            ("export_part", json!({ "project": kept, "format": "3mf" })),
            ("share_part", json!({ "project": kept })),
            ("photograph_part", json!({ "project": kept })),
            ("my_parts", json!({})),
            ("parts_page", json!({})),
        ];
        for (tool, arguments) in &asking {
            assert!(host.by_the_model(tool, arguments.clone()).is_none(), "{tool} {arguments}");
        }
        assert!(host.guests().admitted(br#"{"method":"tools/list"}"#).is_none(), "a listing is a visitor's");
        let today = crate::stats::read(&host.dir.join("stats")).unwrap().pop().unwrap();
        assert_eq!(today.guest_sign_ins_asked, asking.len() as u64);
    }

    #[test]
    fn a_plain_name_is_answered_in_words_and_never_with_a_sign_in() {
        let host = Host::new("guests-plain");
        for (tool, field) in [("open_project", "name"), ("edit_part", "project"), ("evaluate_part", "project"), ("export_part", "project")] {
            let (guest, arguments) = host.goes_on("claude-code", tool, json!({ field: "bracket" }));
            let said = gone(&guest, tool, Some(&arguments)).expect("refused in words, and never shown the example of that name");
            assert!(said.contains("my_parts"), "{said}");
            assert!(!guest.root.exists(), "nothing is kept of a guest who saved nothing");
        }
    }

    #[test]
    fn saving_the_same_part_again_asks_for_an_account() {
        let host = Host::new("guests-again");
        let (_, name) = host.saves("bracket", "return box(1,2,3);\n");
        let again = |script: &str| host.by_the_model("save_project", json!({ "name": name, "script": script }));
        assert!(again("return box(1,2,4);").is_some(), "a changed part is a change");
        assert!(again("return box(1,2,3);").is_none(), "the same one is a wish to keep it");
    }

    #[test]
    fn the_3d_page_opens_without_asking_for_an_account() {
        let host = Host::new("guests-page");
        let (_, kept) = host.saves("hook", "return box(1,2,3);");
        for (tool, arguments) in [
            ("parts_page", json!({ "words": ["ru"] })),
            ("parts_page", json!({ "link": kept })),
            ("parts_page", json!({})),
            ("parts_page", json!({ "pictures": ["twisted-planter"] })),
            ("view_part", json!({ "tally": { "host": "Claude", "counts": {} } })),
            ("view_part", json!({ "project": kept, "format": "drawn" })),
            ("watch_part", json!({ "project": kept, "after": "x" })),
            ("my_parts", json!({})),
        ] {
            assert!(host.visit("claude-ai", tool, arguments.clone()).is_some(), "{tool} {arguments}");
        }
        let (guest, example) = host.goes_on("claude-ai", "view_part", json!({ "project": "bracket" }));
        assert!(gone(&guest, "view_part", Some(&example)).is_none(), "the page draws the example pressed");
        let listed = tenant::scope(guest, projects::tree).expect("a guest with no folder has a list");
        assert!(listed.iter().all(|entry| !matches!(entry, projects::Entry::Part(part) if !part.shipped)));
    }

    #[test]
    fn a_guests_list_is_the_part_they_made() {
        let host = Host::new("guests-list");
        let (_, kept) = host.saves("coat-hook", "return box(1,2,3);");
        let listed = |arguments: Value| {
            let (guest, arguments) = host.goes_on("claude-ai", "parts_page", arguments);
            tenant::scope(guest, || crate::parts_page::page(&serde_json::from_value(Value::Object(arguments)).unwrap())).unwrap()
        };
        let page = listed(json!({ "link": kept, "list": true }));
        let own: Vec<&Value> = page["tree"].as_array().unwrap().iter().filter(|entry| entry["kind"] == "part" && entry["shipped"] != true).collect();
        assert_eq!((page["guest"].as_bool(), own.len()), (Some(true), 1), "{page}");
        assert_eq!((own[0]["title"].as_str(), own[0]["path"].as_str()), (Some("coat hook"), Some(kept.as_str())), "read without the key, opened by it");
        assert_eq!(listed(json!({ "link": kept }))["guest"], true);
        let signed_in = tenant::scope(host.account("acme"), || crate::parts_page::page(&serde_json::from_value(json!({})).unwrap())).unwrap();
        assert!(signed_in["guest"].is_null(), "{signed_in}");
    }

    #[test]
    fn a_link_to_a_guests_picture_opens_before_the_sign_in_and_after() {
        let host = Host::new("guests-links");
        let (guest, name) = host.saves("bracket", "return box(1,2,3);");
        let url = tenant::scope(guest, || crate::service::keep_export("renders/ab-iso.png", b"png")).unwrap().url.unwrap();
        let opens = || {
            let (path, query) = crate::signing::tests::taken_apart(host.accounts.links(), &url);
            let whose = host.accounts.resolve_link(path, &query, unix_now()).expect("the link opens");
            tenant::scope(whose, || crate::service::export_file("renders/ab-iso.png")).unwrap().bytes
        };
        assert_eq!(opens(), b"png");
        assert_eq!(named_by(&host.account("acme"), "open_project", &name), "bracket");
        assert_eq!(opens(), b"png", "the pictures in the chat stay");
    }

    #[test]
    fn signing_in_moves_the_part_and_its_old_name_still_finds_it() {
        let host = Host::new("guests-in");
        let (guest, name) = host.saves("bracket", "return box(1,2,3);");
        tenant::scope(guest.clone(), || {
            crate::versions::snapshot(&name, crate::versions::By::Model).unwrap();
            projects::set_title(&name, "bracket abcdefghjk").unwrap();
        });
        let acme = host.account("acme");
        tenant::scope(acme.clone(), || projects::write("bracket", "return box(9,9,9);")).unwrap();
        for tool in ["export_part", "open_project", "parts_page"] {
            assert_eq!(named_by(&acme, tool, &name), "bracket-2", "the account's own bracket is not replaced");
        }
        tenant::scope(acme.clone(), || {
            assert_eq!(projects::read("bracket-2").unwrap(), "return box(1,2,3);");
            assert_eq!(crate::versions::snapshots("bracket-2").unwrap().len(), 1, "what a person can go back to comes too");
        });
        let manifest = std::fs::read_to_string(acme.root.join("bracket-2.parcad/parcad.json")).unwrap();
        assert!(manifest.contains("\"bracket 2\""), "the person reads no key: {manifest}");
        assert_eq!(named_by(&host.account("bolt"), "open_project", &name), name, "another account finds nothing");
        assert!(gone(&guest, "open_project", Some(json!({ "name": name }).as_object().unwrap())).is_some(), "and neither does the guest it was");
        let elsewhere = hosted_at("acme", &host.dir.join("tenants"));
        assert_eq!(named_by(&elsewhere, "open_project", &name), "bracket-2", "a server that has no guests knows the name too");
    }

    #[test]
    fn a_word_of_ten_letters_is_no_key() {
        let host = Host::new("guests-words");
        let (guest, kept) = host.saves("cable-management", "return box(6,6,6);");
        assert!(kept.starts_with("cable-management-") && guest.id != TenantId::guest("management"), "{kept}");
        let (other, _) = host.saves("wire-management", "return box(7,7,7);");
        assert_ne!(guest.id, other.id);

        let acme = host.account("acme");
        tenant::scope(acme.clone(), || projects::write("cable-management", "return box(9,9,9);")).unwrap();
        // Were such a folder there all the same, the account's own part is still the one its name means.
        let theirs = host.guests().folder().join(TenantId::guest("management").as_str()).join("cable-management.parcad");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("part.js"), "return box(6,6,6);").unwrap();
        for tool in ["open_project", "save_project", "export_part", "edit_part"] {
            assert_eq!(named_by(&acme, tool, "cable-management"), "cable-management");
            assert_eq!(named_by(&acme, tool, "wire-management"), "wire-management");
        }
        assert!(theirs.is_dir());
    }

    #[test]
    fn two_parts_of_one_guest_keep_their_own_names() {
        let host = Host::new("guests-two");
        let (_, hook) = host.saves("hook", "return box(1,1,1);");
        let (_, key) = keyed(&hook).unwrap();
        let (_, lid) = host.saves(&format!("lid-{key}"), "return box(2,2,2);");
        let acme = host.account("acme");
        assert_eq!([named_by(&acme, "open_project", &hook), named_by(&acme, "open_project", &lid), named_by(&acme, "open_project", &hook)], ["hook", "lid", "hook"]);
    }

    #[test]
    fn two_calls_at_once_bring_one_part_in_once() {
        let host = Host::new("guests-twice");
        for _ in 0..20 {
            let (_, name) = host.saves("hook", "return box(1,2,3);");
            let acme = host.account("acme");
            let called: Vec<String> = std::thread::scope(|threads| {
                let calls: Vec<_> = (0..4).map(|_| threads.spawn(|| named_by(&acme, "open_project", &name))).collect();
                calls.into_iter().map(|call| call.join().unwrap()).collect()
            });
            assert!(called.iter().all(|one| *one == called[0] && *one != name), "{called:?}");
        }
        assert_eq!(tenant::scope(host.account("acme"), projects::list).unwrap().len(), 20);
    }

    #[test]
    fn a_name_cannot_reach_another_account() {
        let host = Host::new("guests-reach");
        host.saves("bracket", "return box(1,1,1);");
        std::fs::create_dir_all(host.guests().folder().join(TenantId::guest("abcdefghjk").as_str())).unwrap();
        let theirs = host.dir.join("tenants/bolt/lid-abcdefghjk.parcad");
        std::fs::create_dir_all(&theirs).unwrap();
        let named = "../../tenants/bolt/lid-abcdefghjk";
        assert_eq!(named_by(&host.account("acme"), "open_project", named), named);
        assert!(theirs.is_dir(), "the other account's part stays where it was");
    }

    #[test]
    fn a_guest_is_no_account_and_no_person_in_the_counts() {
        let host = Host::new("guests-counts");
        assert!(TenantId::new(TenantId::guest("abcdefghjk").as_str()).is_err(), "no account can be given a guest's name");
        let (guest, _) = host.saves("bracket", "return box(1,2,3);");
        stats::record(&guest, stats::Asked::Tool("save_project"), stats::Outcome::Answered, "claude");
        let today = crate::stats::read(&host.dir.join("stats")).unwrap().pop().unwrap();
        assert_eq!((today.calls.get("save_project"), today.guest_calls.get("save_project")), (Some(&1), Some(&1)));
        assert!(today.people_by_tool.is_empty(), "{:?}", today.people_by_tool);
    }

    #[test]
    fn a_folder_that_cannot_work_is_refused_at_the_start() {
        let dir = fresh_root("guests-folder");
        let tenants = dir.join("tenants");
        std::fs::create_dir_all(&tenants).unwrap();
        let refused = Guests::open(tenants.join("guests"), &tenants, &Policy::hosted()).unwrap_err();
        assert!(refused.contains("beside it"), "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_guest_past_their_day_is_deleted() {
        let host = Host::new("guests-sweep");
        let (old, _) = host.saves("bracket", "return box(1,1,1);");
        let (new, _) = host.saves("bracket", "return box(1,1,1);");
        let yesterday = std::time::SystemTime::now() - LIFETIME - Duration::from_secs(60);
        crate::storage::set_modified(&old.root, yesterday).unwrap();
        sweep(host.guests().folder());
        assert_eq!((old.root.exists(), new.root.exists()), (false, true));
    }
}
