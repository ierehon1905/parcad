//! A person who has not signed in yet, and the part they make meanwhile.
//!
//! Claude speaks a protocol with no session: each call arrives by itself, and nothing in it tells one
//! guest from another. So what a guest makes is found by its own name, which ends in a key nobody can
//! guess. Each key is a folder of its own, never shared with another guest, and it is kept for a day.
//! The first call an account makes with that name moves the part into the account.
//! docs/HOSTING.md, "A first part before sign-in".

use crate::limits::{unix_now, Limits};
use crate::projects;
use crate::tenant::{self, Accounts, Tenant, TenantId};
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What a request with no bearer may do on a host behind an edge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Visitors {
    #[default]
    Refused,
    /// Read what `/mcp` offers (docs/HOSTING.md, "Listing before sign-in").
    Listed,
    /// That, and make a first part.
    Welcome,
}

impl Accounts {
    /// Build a first part for a person with no account, besides listing the tools to them.
    pub fn welcoming_guests(mut self) -> Accounts {
        self.visitors = Visitors::Welcome;
        let tenants = self.tenants().to_path_buf();
        std::thread::spawn(move || loop {
            sweep(&tenants);
            std::thread::sleep(Duration::from_secs(3_600));
        });
        self
    }

    pub(crate) fn welcomes_guests(&self) -> bool {
        self.visitors == Visitors::Welcome
    }

    /// The folder a guest's part is kept in, under limits of its own and in no bucket and no count of people.
    pub(crate) fn guest(&self, id: TenantId) -> Arc<Tenant> {
        let mut policy = self.policy().clone();
        policy.limits = limits(policy.limits);
        policy.bucket = None;
        policy.people = None;
        Arc::new(Tenant::hosted(id, self.tenants(), &self.links, &policy))
    }
}

/// A person who has not signed in, by the key of the part they are making.
fn is_guest(id: &TenantId) -> bool {
    id.as_str().starts_with(PREFIX)
}

/// 32 letters to the power of this is 2^60 names.
const KEY_LETTERS: usize = 12;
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
];

/// The argument that names a saved part.
fn naming(tool: &str) -> &'static str {
    match tool {
        "save_project" | "open_project" => "name",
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
        builds_at_once: Some(1),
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
pub(crate) fn admitted(body: &[u8]) -> Option<(TenantId, Vec<u8>)> {
    let mut call: Value = serde_json::from_slice(body).ok()?;
    if call.get("method")?.as_str()? != "tools/call" {
        return None;
    }
    let tool = call.pointer("/params/name")?.as_str()?.to_string();
    if !OPEN.contains(&tool.as_str()) {
        return None;
    }
    if crate::limits::kind(&tool) == crate::limits::Kind::Build && !within_the_day() {
        return None;
    }
    let named = call.pointer(&format!("/params/arguments/{}", naming(&tool))).and_then(Value::as_str).map(str::to_string);
    let Some(named) = named else {
        return Some((id(&new_key()), body.to_vec()));
    };
    if let Some((_, key)) = keyed(&named) {
        return Some((id(key), body.to_vec()));
    }
    // A name with no key is a part in somebody's account, except where it is being made.
    if tool != "save_project" {
        return None;
    }
    let key = new_key();
    call["params"]["arguments"]["name"] = Value::String(format!("{named}-{key}"));
    Some((id(&key), serde_json::to_vec(&call).ok()?))
}

/// Ready a guest's folder for the part being saved; no other call makes one.
pub(crate) fn settle(guest: &Tenant, body: &[u8]) {
    let saving = serde_json::from_slice::<Value>(body).is_ok_and(|call| call.pointer("/params/name").and_then(Value::as_str) == Some("save_project"));
    if saving {
        let _ = std::fs::create_dir_all(&guest.root);
    }
}

/// Why a guest's call cannot go on: the part it names has had its day, or the name was changed on the way.
pub(crate) fn gone(guest: &Tenant, tool: &str, arguments: Option<&serde_json::Map<String, Value>>) -> Option<String> {
    if !is_guest(&guest.id) || guest.root.is_dir() {
        return None;
    }
    let named = arguments?.get(naming(tool))?.as_str()?;
    Some(format!(
        "no part {named:?}: a part made before signing in is kept for one day, under exactly the name save_project gave back. \
         Save the script again with save_project, or call list_projects, which asks the user to sign in to their own parts."
    ))
}

/// A signed-in account's call that names a guest's part: the part is moved into the account under its
/// plain name, and the call goes on with that name. Runs as the account.
pub(crate) fn claimed(tenants: &Path, body: &[u8]) -> Option<Vec<u8>> {
    let mut call: Value = serde_json::from_slice(body).ok()?;
    let tool = call.pointer("/params/name")?.as_str()?.to_string();
    let field = naming(&tool);
    let named = call.pointer(&format!("/params/arguments/{field}"))?.as_str()?.to_string();
    let (plain, key) = keyed(&named)?;
    let account = tenant::current();
    let waiting = tenants.join(id(key).as_str()).join(format!("{named}.{BUNDLE}"));
    if waiting.is_dir() {
        let to = (1..100)
            .map(|n| if n == 1 { plain.to_string() } else { format!("{plain}-{n}") })
            .find(|name| !projects::taken(name).unwrap_or(true))?;
        let folder = account.root.join(format!("{to}.{BUNDLE}"));
        std::fs::create_dir_all(folder.parent()?).ok()?;
        std::fs::rename(&waiting, &folder).ok()?;
        let _ = std::fs::remove_dir_all(tenants.join(id(key).as_str()));
        remember(&account, key, &to);
        crate::bucket::send_soon(&account);
    }
    let now = recalled(&account, key)?;
    call["params"]["arguments"][field] = Value::String(now);
    serde_json::to_vec(&call).ok()
}

/// The chat goes on calling the part by the name it had, so the account keeps what that name became.
fn remember(account: &Tenant, key: &str, name: &str) {
    let folder = account.root.join(".claimed");
    let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(key), name));
}

fn recalled(account: &Tenant, key: &str) -> Option<String> {
    std::fs::read_to_string(account.root.join(".claimed").join(key)).ok()
}

/// What save_project tells the model about a guest's part.
pub(crate) fn told(tenant: &Tenant) -> Option<&'static str> {
    is_guest(&tenant.id).then_some(
        "The user is not signed in, so this part is kept for one day under exactly this name. Show it now \
         with open_project. When they want the file, call export_part with this name: their chat then asks \
         them to sign in, once, and the part moves into their account.",
    )
}

/// Guests' folders past their day.
fn sweep(tenants: &Path) {
    for entry in std::fs::read_dir(tenants).into_iter().flatten().filter_map(Result::ok) {
        let guest = entry.file_name().to_str().is_some_and(|name| name.starts_with(PREFIX));
        let old = || entry.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > LIFETIME));
        if guest && old() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tenant::tests::{fresh_root, hosted_at};

    fn call(tool: &str, arguments: Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })).unwrap()
    }

    fn argument(body: &[u8], field: &str) -> String {
        serde_json::from_slice::<Value>(body).unwrap()["params"]["arguments"][field].as_str().unwrap().to_string()
    }

    #[test]
    fn a_guest_saves_under_a_key_and_comes_back_by_it() {
        let (made, body) = admitted(&call("save_project", serde_json::json!({ "name": "Mounts/bracket", "script": "return box(1,1,1);" }))).unwrap();
        let name = argument(&body, "name");
        assert!(name.starts_with("Mounts/bracket-"), "{name}");
        let (again, same) = admitted(&call("edit_part", serde_json::json!({ "project": name, "edits": [] }))).unwrap();
        assert_eq!(made, again);
        assert_eq!(argument(&same, "project"), name);
        let (other, _) = admitted(&call("save_project", serde_json::json!({ "name": "Mounts/bracket", "script": "" }))).unwrap();
        assert_ne!(made, other, "two guests never share a folder");
    }

    #[test]
    fn what_belongs_to_an_account_asks_for_one() {
        for (tool, arguments) in [
            ("export_part", serde_json::json!({ "project": "bracket-abcdefghijkm", "format": "3mf" })),
            ("share_part", serde_json::json!({ "project": "bracket-abcdefghijkm" })),
            ("list_projects", serde_json::json!({})),
            ("get_session", serde_json::json!({})),
            ("open_project", serde_json::json!({ "name": "bracket" })),
            ("evaluate_part", serde_json::json!({ "project": "@session" })),
        ] {
            assert!(admitted(&call(tool, arguments.clone())).is_none(), "{tool} {arguments}");
        }
    }

    #[test]
    fn signing_in_moves_the_part_and_its_old_name_still_finds_it() {
        let tenants = fresh_root("guests");
        let name = "bracket-abcdefghijkm";
        let left = tenants.join("g-abcdefghijkm").join(format!("{name}.parcad"));
        std::fs::create_dir_all(&left).unwrap();
        std::fs::write(left.join("part.js"), "return box(1,2,3);").unwrap();
        let acme = hosted_at("acme", &tenants);
        tenant::scope(acme, || {
            projects::write("bracket", "return box(9,9,9);").unwrap();
            let body = claimed(&tenants, &call("export_part", serde_json::json!({ "project": name, "format": "3mf" }))).unwrap();
            assert_eq!(argument(&body, "project"), "bracket-2", "the account's own bracket is not replaced");
            assert_eq!(projects::read("bracket-2").unwrap(), "return box(1,2,3);");
            let later = claimed(&tenants, &call("open_project", serde_json::json!({ "name": name }))).unwrap();
            assert_eq!(argument(&later, "name"), "bracket-2");
        });
        assert!(!tenants.join("g-abcdefghijkm").exists());
        tenant::scope(hosted_at("bolt", &tenants), || {
            assert!(claimed(&tenants, &call("open_project", serde_json::json!({ "name": name }))).is_none(), "another account finds nothing");
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn a_name_cannot_reach_another_account() {
        let tenants = fresh_root("guests-reach");
        std::fs::create_dir_all(tenants.join("g-abcdefghijkm")).unwrap();
        let theirs = tenants.join("bolt").join("lid-abcdefghijkm.parcad");
        std::fs::create_dir_all(&theirs).unwrap();
        tenant::scope(hosted_at("acme", &tenants), || {
            let body = call("open_project", serde_json::json!({ "name": "../bolt/lid-abcdefghijkm" }));
            assert!(claimed(&tenants, &body).is_none());
        });
        assert!(theirs.is_dir(), "the other account's part stays where it was");
        let _ = std::fs::remove_dir_all(&tenants);
    }
}
