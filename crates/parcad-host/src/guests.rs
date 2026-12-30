//! A person who has not signed in yet, and the part they make meanwhile.
//!
//! Claude speaks a protocol with no session: each call arrives by itself, and nothing in it tells one
//! guest from another. So what a guest makes is found by its own name, which ends in a key nobody can
//! guess. Each key is a folder of its own, never shared with another guest, and it is kept for a day.
//! The first call an account makes with that name moves the part into the account.
//! docs/HOSTING.md, "A first part before sign-in".

use crate::limits::{unix_now, Gate, Limits};
use crate::projects;
use crate::tenant::{self, Accounts, Tenant, TenantId};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// What a request with no bearer may do on a host behind an edge.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Visitors {
    #[default]
    Refused,
    /// Read what `/mcp` offers (docs/HOSTING.md, "Listing before sign-in").
    Listed,
    /// That, and make a first part, kept in this folder: outside the accounts', so nothing that walks them meets it.
    Welcome(PathBuf),
}

impl Accounts {
    /// Build a first part for a person with no account, besides listing the tools to them.
    pub fn welcoming_guests(mut self, folder: PathBuf) -> Accounts {
        self.visitors = Visitors::Welcome(folder.clone());
        std::thread::spawn(move || loop {
            sweep(&folder);
            std::thread::sleep(Duration::from_secs(3_600));
        });
        self
    }

    pub(crate) fn guests(&self) -> Option<&Path> {
        match &self.visitors {
            Visitors::Welcome(folder) => Some(folder),
            _ => None,
        }
    }

    /// The folder a guest's part is kept in, under limits of its own and in no bucket and no count of people.
    pub(crate) fn guest(&self, id: TenantId, folder: &Path, body: &[u8]) -> Arc<Tenant> {
        let mut policy = self.policy().clone();
        policy.limits = limits(policy.limits);
        policy.bucket = None;
        policy.people = None;
        // A model that opens the guest's bracket by its plain name would be shown the example of that name.
        policy.shipped = policy.shipped.filter(|_| serde_json::from_slice(body).is_ok_and(|call| by_the_page(&call)));
        let mut guest = Tenant::hosted(id, folder, &self.links, &policy);
        // One line for all guests, a slot shorter than the server's: an account never waits for guests alone.
        static LINE: OnceLock<Gate> = OnceLock::new();
        let line = LINE.get_or_init(|| Gate::new(policy.server.cap().map(|cap| cap.saturating_sub(1).max(1))));
        guest.account.build_in(line.same_line());
        // Told by it that signing in gives a link; `share_part` itself is a 401 to them.
        guest.shares = self.shares();
        Arc::new(guest)
    }
}

/// A person who has not signed in, by the key of the part they are making.
fn is_guest(id: &TenantId) -> bool {
    id.as_str().starts_with(PREFIX)
}

/// 32 letters to the power of this is 2^50 names, each gone in a day.
const KEY_LETTERS: usize = 10;
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
const PREFIX: &str = "g-";
const BUNDLE: &str = "parcad";

/// How long a guest's part waits for its owner to sign in.
pub const LIFETIME: Duration = Duration::from_secs(86_400);

/// Calls that build, for all guests together, in a UTC day. Past it a guest is asked to sign in.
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

/// The argument that names a saved part.
fn naming(tool: &str) -> &'static str {
    match tool {
        "save_project" | "open_project" | "read_project" => "name",
        _ => "project",
    }
}

fn new_key() -> String {
    let mut bytes = [0u8; KEY_LETTERS];
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes.iter().map(|byte| LETTERS[usize::from(*byte) % LETTERS.len()] as char).collect()
}

/// A part's name without its key, and the key: `Mounts/bracket-k3f9x2a7wq5d`.
fn keyed(name: &str) -> Option<(&str, &str)> {
    let (plain, key) = name.rsplit_once('-')?;
    let is_key = key.len() == KEY_LETTERS && key.bytes().all(|b| LETTERS.contains(&b));
    (is_key && !plain.is_empty() && !plain.ends_with('/')).then_some((plain, key))
}

fn id(key: &str) -> TenantId {
    TenantId::new(&format!("{PREFIX}{key}")).expect("a key is letters and digits")
}

/// What each guest is held to: enough for a first part and its changes.
fn limits(account: Limits) -> Limits {
    Limits {
        calls_at_once: Some(3),
        build_seconds_per_day: Some(300),
        build_seconds_per_month: Some(300),
        exports_per_day: Some(0),
        storage_bytes: Some(5 * 1024 * 1024),
        part_lifetime: Some(LIFETIME),
        shared_parts: Some(0),
        ..account
    }
}

/// Count one build against what all guests share today.
fn within_the_day() -> bool {
    static TODAY: Mutex<(u64, u32)> = Mutex::new((0, 0));
    let mut today = TODAY.lock().unwrap_or_else(|e| e.into_inner());
    let day = unix_now() / 86_400;
    if today.0 != day {
        *today = (day, 0);
    }
    today.1 += 1;
    today.1 <= BUILDS_A_DAY
}

/// Whose folder a guest's call works in, and the call as it goes on: a part they save gets its key here.
/// `None` is a call that needs an account.
pub(crate) fn admitted(guests: &Path, body: &[u8]) -> Option<(TenantId, Vec<u8>)> {
    let mut call: Value = serde_json::from_slice(body).ok()?;
    if call.get("method")?.as_str()? != "tools/call" {
        return None;
    }
    let tool = call.pointer("/params/name")?.as_str()?.to_string();
    if tool == "parts_page" {
        return the_page_asks(&call).map(|id| (id, body.to_vec()));
    }
    if tool == "my_parts" {
        return by_the_page(&call).then(|| (id(&new_key()), body.to_vec()));
    }
    let named = call.pointer(&format!("/params/arguments/{}", naming(&tool))).and_then(Value::as_str).map(str::to_string);
    if !OPEN.contains(&tool.as_str()) {
        // Asked for by a name with no key, the call would find no part once the person had signed in: `gone` answers.
        let misnamed = SIGNS_IN.contains(&tool.as_str()) && named.is_some_and(|named| keyed(&named).is_none());
        return misnamed.then(|| (id(&new_key()), body.to_vec()));
    }
    if crate::limits::kind(&tool) == crate::limits::Kind::Build && !within_the_day() {
        return None;
    }
    let Some(named) = named else {
        return Some((id(&new_key()), body.to_vec()));
    };
    if let Some((_, key)) = keyed(&named) {
        // Saved again as it is: the person wants to keep it.
        let kept = guests.join(id(key).as_str()).join(format!("{named}.{BUNDLE}")).join("part.js");
        let script = call.pointer("/params/arguments/script").and_then(Value::as_str).filter(|_| tool == "save_project");
        if script.is_some_and(|script| std::fs::read_to_string(kept).is_ok_and(|kept| kept.trim() == script.trim())) {
            return None;
        }
        return Some((id(key), body.to_vec()));
    }
    // No key: `gone` answers. A model opens a part by its plain name beside the very call that saves it, and a 401
    // there would ask for the sign-in before the part was seen.
    if tool != "save_project" {
        return Some((id(&new_key()), body.to_vec()));
    }
    let key = new_key();
    call["params"]["arguments"]["name"] = Value::String(format!("{named}-{key}"));
    Some((id(&key), serde_json::to_vec(&call).ok()?))
}

/// Whether a POST body reads the page a chat draws a part with, the one resource there is.
pub(crate) fn reads_the_viewer(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok_and(|message| message["method"] == "resources/read")
}

/// Ready a guest's folder for the part being saved; no other call makes one.
pub(crate) fn settle(guest: &Tenant, body: &[u8]) {
    let saving = serde_json::from_slice::<Value>(body).is_ok_and(|call| call.pointer("/params/name").and_then(Value::as_str) == Some("save_project"));
    if saving {
        let _ = std::fs::create_dir_all(&guest.root);
    }
}

/// Refuse a call from a request that was let in to list the tools and nothing more.
pub(crate) fn may_only_list(tenant: &Tenant) -> Result<(), rmcp::ErrorData> {
    if !tenant.id.is_visitor() {
        return Ok(());
    }
    let why = "sign in first: this server lists its tools to anyone and runs them for an account";
    Err(rmcp::ErrorData::invalid_request(why, None))
}

/// Why a guest's call cannot go on: no part of theirs has that name.
pub(crate) fn gone(guest: &Arc<Tenant>, tool: &str, arguments: Option<&serde_json::Map<String, Value>>) -> Option<String> {
    if !is_guest(&guest.id) || guest.root.is_dir() {
        return None;
    }
    let named = arguments?.get(naming(tool))?.as_str()?;
    // The page lists the examples to everyone, and draws the one pressed.
    if matches!(tool, "view_part" | "watch_part") && guest.shipped.is_some() && tenant::scope(guest.clone(), || projects::ships(named)) {
        return None;
    }
    Some(format!(
        "no part {named:?} here, and the user is not signed in. A part saved in this chat goes by exactly the name \
         save_project's reply gives it, and is kept for one day: use that name, or save the script again. Only for a \
         part the user made before, call my_parts, and their chat asks them to sign in."
    ))
}

/// What the 3D page asks by itself as it opens: its words, and whether the part it draws has a link. Its list of
/// parts is an account's.
fn the_page_asks(call: &Value) -> Option<TenantId> {
    let asked = call.pointer("/params/arguments")?.as_object()?;
    let only = |field: &str| asked.get(field).filter(|_| asked.len() == 1);
    match only("link") {
        Some(part) => Some(keyed(part.as_str()?).map_or_else(|| id(&new_key()), |(_, key)| id(key))),
        None => only("words").or_else(|| only("pictures")).map(|_| id(&new_key())),
    }
}

/// Whether the person's own press in Claude made the call, on the page or in the library, and the model did not.
/// A 401 to it shows "Not available" and no Connect card.
fn by_the_page(call: &Value) -> bool {
    call.pointer("/params/_meta/io.modelcontextprotocol~1clientInfo/name").and_then(Value::as_str) == Some("claude-ai")
}

/// Whether the work in progress is for a person who has not signed in.
pub(crate) fn served() -> bool {
    is_guest(&tenant::current().id)
}

/// Whether the call is a guest's with no part saved: their folder is not there to be read.
pub(crate) fn has_no_folder() -> bool {
    served() && !tenant::current().root.is_dir()
}

/// A signed-in account's call that names a guest's part: the part is moved into the account under its
/// plain name, and the call goes on with that name. Runs as the account.
pub(crate) fn claimed(guests: &Path, body: &[u8]) -> Option<Vec<u8>> {
    let mut call: Value = serde_json::from_slice(body).ok()?;
    let tool = call.pointer("/params/name")?.as_str()?.to_string();
    // The page drawn before the sign-in goes on asking for the part's link by its old name.
    let field = if tool == "parts_page" { "link" } else { naming(&tool) };
    let named = call.pointer(&format!("/params/arguments/{field}"))?.as_str()?.to_string();
    let (plain, key) = keyed(&named)?;
    let account = tenant::current();
    let waiting = guests.join(id(key).as_str()).join(format!("{named}.{BUNDLE}"));
    if waiting.is_dir() {
        let to = (1..100)
            .map(|n| if n == 1 { plain.to_string() } else { format!("{plain}-{n}") })
            .find(|name| !projects::taken(name).unwrap_or(true))?;
        let folder = account.root.join(format!("{to}.{BUNDLE}"));
        copy(&waiting, &folder).ok()?;
        // Its title was made of the keyed name.
        let _ = projects::set_title(&to, &projects::readable(to.rsplit('/').next().unwrap_or(&to)));
        let _ = std::fs::remove_dir_all(guests.join(id(key).as_str()));
        remember(&account, key, &to);
        crate::bucket::send_soon(&account);
    }
    let now = recalled(&account, key)?;
    call["params"]["arguments"][field] = Value::String(now);
    serde_json::to_vec(&call).ok()
}

/// Copied, since the two folders may be on different disks.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let there = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &there)?;
        } else {
            std::fs::copy(entry.path(), there)?;
        }
    }
    Ok(())
}

/// The chat goes on calling the part by the name it had, so the account keeps what that name became.
fn remember(account: &Tenant, key: &str, name: &str) {
    let folder = account.root.join(".claimed");
    let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(key), name));
}

fn recalled(account: &Tenant, key: &str) -> Option<String> {
    std::fs::read_to_string(account.root.join(".claimed").join(key)).ok()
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
             a photo; a wish to 3D print is not that yet. To keep the part, save_project it again unchanged: that \
             asks for the sign-in too, once, and the part moves into their account."
        }
    })
}

/// Guests' folders past their day.
fn sweep(guests: &Path) {
    for entry in std::fs::read_dir(guests).into_iter().flatten().filter_map(Result::ok) {
        let guest = entry.file_name().to_str().is_some_and(|name| name.starts_with(PREFIX));
        let old = || entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > LIFETIME));
        if guest && old() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    crate::session::forget(|id| is_guest(id) && !guests.join(id.as_str()).is_dir());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tenant::tests::{fresh_root, hosted_at, hosted_shipping};

    fn call(tool: &str, arguments: Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })).unwrap()
    }

    fn argument(body: &[u8], field: &str) -> String {
        serde_json::from_slice::<Value>(body).unwrap()["params"]["arguments"][field].as_str().unwrap().to_string()
    }

    #[test]
    fn a_guest_saves_under_a_key_and_comes_back_by_it() {
        let (made, body) = admitted(Path::new("nowhere"), &call("save_project", serde_json::json!({ "name": "Mounts/bracket", "script": "return box(1,1,1);" }))).unwrap();
        let name = argument(&body, "name");
        assert!(name.starts_with("Mounts/bracket-"), "{name}");
        let (again, same) = admitted(Path::new("nowhere"), &call("edit_part", serde_json::json!({ "project": name, "edits": [] }))).unwrap();
        assert_eq!(made, again);
        assert_eq!(argument(&same, "project"), name);
        let (other, _) = admitted(Path::new("nowhere"), &call("save_project", serde_json::json!({ "name": "Mounts/bracket", "script": "" }))).unwrap();
        assert_ne!(made, other, "two guests never share a folder");
    }

    #[test]
    fn what_belongs_to_an_account_asks_for_one() {
        for (tool, arguments) in [
            ("export_part", serde_json::json!({ "project": "bracket-abcdefghjk", "format": "3mf" })),
            ("share_part", serde_json::json!({ "project": "bracket-abcdefghjk" })),
            ("my_parts", serde_json::json!({})),
            ("parts_page", serde_json::json!({})),
        ] {
            assert!(admitted(Path::new("nowhere"), &call(tool, arguments.clone())).is_none(), "{tool} {arguments}");
        }
    }

    #[test]
    fn a_plain_name_is_answered_in_words_and_never_with_a_sign_in() {
        let accounts = fresh_root("guests-plain");
        for (tool, field) in [("open_project", "name"), ("edit_part", "project"), ("evaluate_part", "project"), ("export_part", "project")] {
            let body = call(tool, serde_json::json!({ field: "bracket" }));
            let (whose, _) = admitted(&accounts, &body).expect("let in");
            let guest = hosted_at(whose.as_str(), &accounts);
            let _ = std::fs::remove_dir_all(&guest.root);
            let arguments = serde_json::from_slice::<Value>(&body).unwrap()["params"]["arguments"].as_object().unwrap().clone();
            let said = gone(&guest, tool, Some(&arguments)).expect("refused in words");
            assert!(said.contains("my_parts"), "{said}");
        }
        let _ = std::fs::remove_dir_all(&accounts);
    }

    #[test]
    fn saving_the_same_part_again_asks_for_an_account() {
        let guests = fresh_root("guests-again");
        let name = "bracket-abcdefghjk";
        let kept = guests.join("g-abcdefghjk").join(format!("{name}.parcad"));
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("part.js"), "return box(1,2,3);\n").unwrap();
        let save = |script: &str| admitted(&guests, &call("save_project", serde_json::json!({ "name": name, "script": script })));
        assert!(save("return box(1,2,4);").is_some(), "a changed part is a change");
        assert!(save("return box(1,2,3);").is_none(), "the same one is a wish to keep it");
        let _ = std::fs::remove_dir_all(&guests);
    }

    #[test]
    fn the_3d_page_opens_without_asking_for_an_account() {
        for (tool, arguments) in [
            ("parts_page", serde_json::json!({ "words": ["ru"] })),
            ("parts_page", serde_json::json!({ "link": "bracket-abcdefghjk" })),
            ("parts_page", serde_json::json!({ "pictures": ["twisted-planter"] })),
            ("view_part", serde_json::json!({ "tally": { "host": "Claude", "counts": {} } })),
            ("view_part", serde_json::json!({ "project": "bracket-abcdefghjk", "format": "drawn" })),
            ("watch_part", serde_json::json!({ "project": "bracket-abcdefghjk", "after": "x" })),
        ] {
            assert!(admitted(Path::new("nowhere"), &call(tool, arguments.clone())).is_some(), "{tool} {arguments}");
        }
    }

    #[test]
    fn the_parts_page_opens_for_the_person_and_asks_the_model_for_a_sign_in() {
        let by = |client: &str| {
            let mut asked: Value = serde_json::from_slice(&call("my_parts", serde_json::json!({}))).unwrap();
            asked["params"]["_meta"] = serde_json::json!({ "io.modelcontextprotocol/clientInfo": { "name": client } });
            admitted(Path::new("nowhere"), &serde_json::to_vec(&asked).unwrap())
        };
        assert!(by("claude-code").is_none());
        let accounts = fresh_root("guests-page");
        let guest = hosted_at(by("claude-ai").expect("let in").0.as_str(), &accounts);
        let _ = std::fs::remove_dir_all(&guest.root);
        tenant::scope(guest, || assert!(projects::tree().expect("a guest with no folder has a list").iter().all(|entry| !matches!(entry, projects::Entry::Part(part) if !part.shipped))));
        let _ = std::fs::remove_dir_all(&accounts);
    }

    #[test]
    fn the_page_draws_an_example_and_a_model_is_never_shown_one_for_a_part() {
        let accounts = fresh_root("guests-examples");
        let examples = fresh_root("guests-examples-shipped");
        std::fs::create_dir_all(&examples).unwrap();
        std::fs::write(examples.join("bracket.js"), "return box(1,2,3);").unwrap();
        let guest = |shipped: Option<PathBuf>| {
            let guest = hosted_shipping("g-abcdefghjk", &accounts, Limits::hosted(), None, shipped);
            let _ = std::fs::remove_dir_all(&guest.root);
            guest
        };
        let named = |field: &str| serde_json::json!({ field: "bracket" }).as_object().unwrap().clone();
        let on_the_page = guest(Some(examples.clone()));
        assert!(gone(&on_the_page, "view_part", Some(&named("project"))).is_none());
        assert!(gone(&on_the_page, "open_project", Some(&named("name"))).is_some());
        assert!(gone(&guest(None), "view_part", Some(&named("project"))).is_some());
        for (client, by_page) in [("claude-ai", true), ("claude-code", false)] {
            let call = serde_json::json!({ "params": { "_meta": { "io.modelcontextprotocol/clientInfo": { "name": client } } } });
            assert_eq!(by_the_page(&call), by_page);
        }
        let _ = std::fs::remove_dir_all(&accounts);
        let _ = std::fs::remove_dir_all(&examples);
    }

    #[test]
    fn signing_in_moves_the_part_and_its_old_name_still_finds_it() {
        let tenants = fresh_root("guests");
        let guests = fresh_root("guests-apart");
        let name = "bracket-abcdefghjk";
        let left = guests.join("g-abcdefghjk").join(format!("{name}.parcad"));
        std::fs::create_dir_all(&left).unwrap();
        std::fs::write(left.join("part.js"), "return box(1,2,3);").unwrap();
        std::fs::write(left.join("parcad.json"), r#"{ "title": "bracket abcdefghjk" }"#).unwrap();
        let acme = hosted_at("acme", &tenants);
        tenant::scope(acme, || {
            projects::write("bracket", "return box(9,9,9);").unwrap();
            let body = claimed(&guests, &call("export_part", serde_json::json!({ "project": name, "format": "3mf" }))).unwrap();
            assert_eq!(argument(&body, "project"), "bracket-2", "the account's own bracket is not replaced");
            assert_eq!(projects::read("bracket-2").unwrap(), "return box(1,2,3);");
            let manifest = std::fs::read_to_string(tenants.join("acme").join("bracket-2.parcad").join("parcad.json")).unwrap();
            assert!(manifest.contains("\"bracket 2\""), "the person reads no key: {manifest}");
            let later = claimed(&guests, &call("open_project", serde_json::json!({ "name": name }))).unwrap();
            assert_eq!(argument(&later, "name"), "bracket-2");
            let by_the_page = claimed(&guests, &call("parts_page", serde_json::json!({ "link": name }))).unwrap();
            assert_eq!(argument(&by_the_page, "link"), "bracket-2");
        });
        assert!(!guests.join("g-abcdefghjk").exists());
        tenant::scope(hosted_at("bolt", &tenants), || {
            assert!(claimed(&guests, &call("open_project", serde_json::json!({ "name": name }))).is_none(), "another account finds nothing");
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn a_name_cannot_reach_another_account() {
        let tenants = fresh_root("guests-reach");
        let guests = tenants.join("guests");
        std::fs::create_dir_all(guests.join("g-abcdefghjk")).unwrap();
        let theirs = tenants.join("bolt").join("lid-abcdefghjk.parcad");
        std::fs::create_dir_all(&theirs).unwrap();
        tenant::scope(hosted_at("acme", &tenants), || {
            let body = call("open_project", serde_json::json!({ "name": "../../bolt/lid-abcdefghjk" }));
            assert!(claimed(&guests, &body).is_none());
        });
        assert!(theirs.is_dir(), "the other account's part stays where it was");
        let _ = std::fs::remove_dir_all(&tenants);
    }
}
