//! A part shared by a public link: `https://parcad.dev/p/<name>-<id>`.
//!
//! What a stranger is sent is a copy made when the owner shared the part: its
//! mesh, its measured size, its files and its picture. Opening a page runs no
//! script and no kernel, and a later save changes nothing until the owner
//! shares again. The copy lives in the owner's folder, `.shared/`, so deleting
//! the account deletes it; `<tenants>/.shares/<id>` names the account a link
//! belongs to and nothing else. Every request reads both from disk, so
//! `parcad shared take-down` in another process acts at once.
//!
//! The decisions, and why: docs/notes/share-a-part/README.md. The page itself
//! is `shared_page.rs`.

use crate::tenant::{self, Mode, Tenant, TenantId};
use crate::{projects, service, viewer_pack};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub mod check;
pub(crate) mod offer;

/// The owner's side, in the account's folder.
pub const FOLDER: &str = ".shared";
/// The link's side, beside the accounts. No account can have the name.
const POINTERS: &str = ".shares";

/// Letters and digits nobody mistakes for one another, 31 of them: twelve are 59 random bits.
const ALPHABET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
const ID_LENGTH: usize = 12;
/// The readable half of a link, cut at a word.
const NAME_LENGTH: usize = 40;
const TITLE_LENGTH: usize = 80;

/// Where a hosted server's shared parts are reached, and what a page of one may offer.
#[derive(Debug, Clone)]
pub struct Shares {
    /// `https://parcad.dev/p`, with no slash after it.
    pub at: String,
    pub tenants: PathBuf,
    /// Accounts refused however they arrive: their pages are gone too.
    pub revoked: Vec<TenantId>,
    /// Where a stranger signs in to take a copy; no copy is offered without it.
    pub window: Option<&'static str>,
    /// Whether an edge stands in front, which is what carries a report away.
    pub reports: bool,
}

/// One link and the part it shows, as `.shared/<id>.json` keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    id: String,
    /// The readable half of the address, fixed when the link was made; empty for a title with no Latin letters.
    name: String,
    /// The part it is of; `None` once that part was deleted, and the link never opens again.
    project: Option<String>,
    #[serde(default)]
    in_search: bool,
    /// What the page shows; `None` while the part is not shared.
    version: Option<Version>,
    /// Read from [`taken_down_at`], and never written with the rest.
    #[serde(skip)]
    taken_down: Option<TakenDown>,
}

/// The copy a page is drawn from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    /// Its folder, under `.shared/<id>/`.
    folder: String,
    /// The project's digest when it was shared: another one now means the part changed since.
    digest: String,
    pub title: String,
    /// When it was shared, in seconds since 1970.
    pub on: u64,
    /// Measured on the build that was shared, as is everything the page says.
    pub size_mm: [f64; 3],
    pub pieces: usize,
    /// The one variant shown, of a part made in several.
    #[serde(default)]
    pub variant: Option<String>,
    /// The formats there is a file of, the one to print first.
    pub formats: Vec<String>,
    /// Why nobody can take a copy of it, where nobody can.
    #[serde(default)]
    not_copied: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TakenDown {
    pub on: u64,
    /// Shown to the owner in these words.
    pub why: String,
}

impl Record {
    fn slug(&self) -> String {
        if self.name.is_empty() { self.id.clone() } else { format!("{}-{}", self.name, self.id) }
    }
}

/// A part's link as its owner sees it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Link {
    pub url: String,
    /// Whether it opens now. A link that does not is the one sharing brings back.
    pub open: bool,
    pub in_search: bool,
    /// When the version it shows was shared, in seconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_on: Option<u64>,
    /// The part, or its title, is not what the link shows any more.
    pub changed_since: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Why the page offers no copy, where it offers none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_copied: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_down: Option<TakenDown>,
}

// ---------------------------------------------------------------- the owner

/// Every write of a record, one at a time: two presses in two windows make one link.
static WRITING: Mutex<()> = Mutex::new(());

fn writing(root: &Path) -> (std::sync::MutexGuard<'static, ()>, Option<std::fs::File>) {
    (WRITING.lock().unwrap_or_else(|e| e.into_inner()), crate::folder_lock::hold(root))
}

/// Where this account's parts are shared, or why they cannot be.
fn here() -> Result<(std::sync::Arc<Tenant>, Shares), String> {
    let tenant = tenant::current();
    let shares = tenant.shares.as_deref().filter(|_| tenant.mode == Mode::Hosted).cloned();
    let shares = shares.ok_or(
        "this parcad has no public links: a part on your own computer is shared as a file, with export_part, \
         or from an account at https://parcad.dev/app",
    )?;
    Ok((tenant, shares))
}

/// Whether the current account can share a part by link.
pub fn offered() -> bool {
    here().is_ok()
}

fn records(root: &Path) -> Vec<Record> {
    let entries = std::fs::read_dir(root.join(FOLDER)).into_iter().flatten().filter_map(Result::ok);
    let mut found: Vec<Record> = entries
        .filter_map(|entry| record(root, entry.file_name().to_str()?.strip_suffix(".json")?))
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

fn record(root: &Path, id: &str) -> Option<Record> {
    let text = std::fs::read_to_string(root.join(FOLDER).join(format!("{id}.json"))).ok()?;
    let mut record = serde_json::from_str::<Record>(&text).ok().filter(|record| record.id == id)?;
    record.taken_down = std::fs::read_to_string(taken_down_at(root, id)).ok().and_then(|text| serde_json::from_str(&text).ok());
    Some(record)
}

/// The operator's word on a link, in a file of its own: it is written by another
/// process, and a record its owner is changing at that moment must not write over it.
fn taken_down_at(root: &Path, id: &str) -> PathBuf {
    root.join(FOLDER).join(format!("{id}.taken-down"))
}

/// Empty, and there once the operator put the link back: the automatic check does not close it again.
fn put_back_at(root: &Path, id: &str) -> PathBuf {
    root.join(FOLDER).join(format!("{id}.put-back"))
}

/// Written beside itself and moved into place, so a page being opened reads one record or the other.
fn keep(root: &Path, record: &Record) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record).map_err(|e| format!("encoding a link: {e}"))?;
    put(&root.join(FOLDER).join(format!("{}.json", record.id)), &text)
}

fn put(at: &Path, text: &str) -> Result<(), String> {
    let mut beside = at.as_os_str().to_owned();
    beside.push(".new");
    std::fs::write(&beside, text)
        .and_then(|()| std::fs::rename(&beside, at))
        .map_err(|e| format!("keeping the link: {e}"))
}

fn of_part(root: &Path, project: &str) -> Option<Record> {
    records(root).into_iter().find(|record| record.project.as_deref() == Some(project))
}

/// The project of this account a caller named, held to being its own.
fn own(project: &str) -> Result<(), String> {
    let part = storage_unused(|| projects::part(project))?;
    if part.shipped {
        return Err(format!(
            "{project:?} is an example this server ships, in no account's storage. Save a copy of your own under \
             the same name first (save_project), and share that."
        ));
    }
    Ok(())
}

fn storage_unused<T>(work: impl FnOnce() -> T) -> T {
    crate::storage::unused(work)
}

/// The link of a part, if it ever had one.
pub fn link(project: &str) -> Result<Option<Link>, String> {
    let (tenant, shares) = here()?;
    own(project)?;
    Ok(of_part(&tenant.root, project).map(|record| shown(&shares, &record)))
}

fn shown(shares: &Shares, record: &Record) -> Link {
    let now = |project: &str| {
        storage_unused(|| Some((projects::digest(project).ok()?, clean_title(&projects::part(project).ok()?.title))))
    };
    let changed_since = match (&record.version, &record.project) {
        (Some(version), Some(project)) => {
            now(project).is_some_and(|(digest, title)| digest != version.digest || title != version.title)
        }
        _ => false,
    };
    Link {
        url: format!("{}/{}", shares.at, record.slug()),
        open: record.version.is_some() && record.taken_down.is_none(),
        in_search: record.in_search,
        shared_on: record.version.as_ref().map(|version| version.on),
        changed_since,
        variant: record.version.as_ref().and_then(|version| version.variant.clone()),
        not_copied: record.version.as_ref().and_then(|version| version.not_copied.clone()),
        taken_down: record.taken_down.clone(),
    }
}

/// The parts of this account that are shared now, each with its address.
pub(crate) fn open_links() -> HashMap<String, String> {
    let Ok((tenant, shares)) = here() else { return HashMap::new() };
    records(&tenant.root)
        .into_iter()
        .filter(|record| record.version.is_some() && record.taken_down.is_none())
        .filter_map(|record| Some((record.project.clone()?, format!("{}/{}", shares.at, record.slug()))))
        .collect()
}

/// The parts under one account's `root` that are shared now, which the sweep keeps however long nobody opens them.
pub(crate) fn kept_for_links(root: &Path) -> Vec<String> {
    records(root).into_iter().filter(|record| record.version.is_some()).filter_map(|record| record.project).collect()
}

/// Share `project` as it is saved now: a link the first time, the same link
/// with this version on it after that. `in_search` changes who can find it, and is left as it was without one.
pub fn share(project: &str, in_search: Option<bool>) -> Result<Link, String> {
    let (tenant, shares) = here()?;
    own(project)?;
    let known = of_part(&tenant.root, project);
    refuse_taken_down(known.as_ref())?;
    if !known.as_ref().is_some_and(|record| record.version.is_some()) {
        room_for_another(&tenant)?;
    }

    // Built before the lock: another part's link does not wait for this one's kernel.
    post(&tenant, &shares, project, made_of(project)?, in_search)
}

/// A link whoever runs the server took down is not its owner's to open again.
fn refuse_taken_down(known: Option<&Record>) -> Result<(), String> {
    match known.and_then(|record| record.taken_down.as_ref()) {
        Some(down) => Err(format!(
            "this part's link was taken down by whoever runs this server, and cannot be opened again: {}",
            down.why
        )),
        None => Ok(()),
    }
}

/// Put a version on the part's link, which is made for it the first time.
fn post(tenant: &Tenant, shares: &Shares, project: &str, made: Made, in_search: Option<bool>) -> Result<Link, String> {
    let _writing = writing(&tenant.root);
    // Read again: while this one built, another window may have made the link, or deleted the part.
    own(project).map_err(|gone| format!("the part was not shared, because it was moved or deleted while its page was being made: {gone}"))?;
    let mut record = match of_part(&tenant.root, project) {
        Some(record) => record,
        None => {
            room_for_another(tenant)?;
            Record {
                id: new_id(shares)?,
                name: address_name(&made.version.title),
                project: Some(project.to_string()),
                in_search: false,
                version: None,
                taken_down: None,
            }
        }
    };
    refuse_taken_down(Some(&record))?;
    let folder = tenant.root.join(FOLDER).join(&record.id).join(&made.version.folder);
    std::fs::create_dir_all(&folder).map_err(|e| format!("making room for the shared part: {e}"))?;
    for (name, bytes) in &made.files {
        let small = if packs(name) { Some(packed(bytes)?) } else { None };
        std::fs::write(folder.join(name), small.as_ref().unwrap_or(bytes)).map_err(|e| format!("keeping {name} of the shared part: {e}"))?;
    }
    record.version = Some(made.version);
    record.in_search = in_search.unwrap_or(record.in_search);
    keep(&tenant.root, &record)?;
    point(shares, &record.id, &tenant.id)?;
    drop_other_versions(&tenant.root, &record);
    crate::part_watch::saved(project);
    Ok(shown(shares, &record))
}

fn room_for_another(tenant: &Tenant) -> Result<(), String> {
    let Some(most) = tenant.limits.shared_parts else { return Ok(()) };
    let open = records(&tenant.root).iter().filter(|record| record.version.is_some()).count();
    if open >= most as usize {
        return Err(crate::limits::refuse(crate::limits::Limited::shared_parts(most)));
    }
    Ok(())
}

/// Close a part's link. Whatever people downloaded or copied stays theirs.
pub fn stop(project: &str) -> Result<Link, String> {
    let (tenant, shares) = here()?;
    own(project)?;
    let _writing = writing(&tenant.root);
    let mut record = of_part(&tenant.root, project)
        .filter(|record| record.version.is_some())
        .ok_or_else(|| format!("{project:?} is not shared, so there is no link to stop"))?;
    close(&tenant.root, &mut record)?;
    crate::part_watch::saved(project);
    // The link kept the part however long nobody opened it; without one its days count from now.
    if let Some(part) = on_disk(&tenant.root, project) {
        crate::storage::touch(&part);
    }
    Ok(shown(&shares, &record))
}

fn on_disk(root: &Path, project: &str) -> Option<PathBuf> {
    ["parcad", "js"].iter().map(|kind| root.join(format!("{project}.{kind}"))).find(|part| part.exists())
}

/// Whether search engines may list the page of a part that is shared.
pub fn set_in_search(project: &str, in_search: bool) -> Result<Link, String> {
    let (tenant, shares) = here()?;
    own(project)?;
    let _writing = writing(&tenant.root);
    let mut record = of_part(&tenant.root, project)
        .filter(|record| record.version.is_some())
        .ok_or_else(|| format!("{project:?} is not shared, so there is no page for a search engine to show: share it first"))?;
    record.in_search = in_search;
    keep(&tenant.root, &record)?;
    Ok(shown(&shares, &record))
}

/// The record first, so that no page is left pointing at files already gone.
fn close(root: &Path, record: &mut Record) -> Result<(), String> {
    record.version = None;
    keep(root, record)?;
    drop_other_versions(root, record);
    Ok(())
}

/// After parts went without their owner's word, as unused ones do: a link of a part that is not there closes for good.
pub(crate) fn settle(root: &Path) {
    let _writing = writing(root);
    for mut record in records(root) {
        let Some(project) = &record.project else { continue };
        if on_disk(root, project).is_some() {
            continue;
        }
        record.project = None;
        if let Err(e) = close(root, &mut record) {
            eprintln!("parcad: the link of a part that is gone did not close: {e}");
        }
    }
}

fn drop_other_versions(root: &Path, record: &Record) {
    let folder = root.join(FOLDER).join(&record.id);
    let current = record.version.as_ref().map(|version| version.folder.as_str());
    for entry in std::fs::read_dir(&folder).into_iter().flatten().filter_map(Result::ok) {
        if entry.file_name().to_str() != current {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    if current.is_none() {
        let _ = std::fs::remove_dir(&folder);
    }
}

/// What a move or a deletion took: a part and a folder may have one name, and only one of them went.
#[derive(Clone, Copy)]
pub(crate) enum Went<'a> {
    Part(&'a str),
    Folder(&'a str),
}

impl Went<'_> {
    /// What follows its path in `project`'s, when `project` went with it.
    fn with<'p>(&self, project: &'p str) -> Option<&'p str> {
        match self {
            Went::Part(path) => project.strip_prefix(path).filter(|rest| rest.is_empty()),
            Went::Folder(path) => project.strip_prefix(path).filter(|rest| rest.starts_with('/')),
        }
    }
}

/// A part or a folder of them was moved: its links go with it.
pub(crate) fn moved(from: Went, to: &str) {
    let Ok((tenant, _)) = here() else { return };
    let _writing = writing(&tenant.root);
    for mut record in records(&tenant.root) {
        let Some(project) = record.project.as_deref() else { continue };
        let Some(rest) = from.with(project) else { continue };
        record.project = Some(format!("{to}{rest}"));
        if let Err(e) = keep(&tenant.root, &record) {
            eprintln!("parcad: a link did not follow its part: {e}");
        }
    }
    offer::follow(&tenant.root, &from, Some(to));
}

/// A part or a folder of them was deleted: its links close for good, so that a new part of the name gets a link of its own.
pub(crate) fn removed(went: Went) {
    let Ok((tenant, _)) = here() else { return };
    let _writing = writing(&tenant.root);
    for mut record in records(&tenant.root) {
        if record.project.as_deref().and_then(|project| went.with(project)).is_none() {
            continue;
        }
        record.project = None;
        if let Err(e) = close(&tenant.root, &mut record) {
            eprintln!("parcad: a deleted part's link did not close: {e}");
        }
    }
    offer::follow(&tenant.root, &went, None);
}

// ------------------------------------------------------------ what is shared

/// What a saved part's own checks and its print check find wrong, then what has no verdict, for an
/// assistant to say of what it has just shared: a save keeps a part whose checks are not judged yet.
pub fn failing(project: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let budget = service::budget(None);
    let built = crate::saving::source(&projects::read(project)?, project, projects::modules(project)?).build(budget.script)?;
    let doc = service::parse_graph(built.graph.clone())?;
    let evaluated = service::evaluate_naming(&doc, Some(budget.kernel), &[], service::MeshFor::Overview)?;
    let door = service::Door::of(&evaluated);
    Ok((door.failing(), door.unjudged_so_far()))
}

/// A version not yet on disk: what is said of it, and its files.
struct Made {
    version: Version,
    files: Vec<(String, Vec<u8>)>,
}

/// The names a version's files are kept and fetched under.
const MESH: &str = "part.json";
const PICTURE: &str = "picture.jpg";
/// The same with the logo on it, for a messenger. A part shared before 0.0.88 has none.
const LINK_PICTURE: &str = "link.jpg";
const SOURCES: &str = "sources.json";

/// Kept as zstd: an STL is a third of its size that way, a STEP a fifth. A 3MF is a zip already.
fn packs(name: &str) -> bool {
    name.ends_with(".stl") || name.ends_with(".step")
}

fn packed(bytes: &[u8]) -> Result<Vec<u8>, String> {
    zstd::encode_all(bytes, 3).map_err(|e| format!("compressing a file of the shared part: {e}"))
}

/// Build `project` as it is saved and make everything its page needs.
fn made_of(project: &str) -> Result<Made, String> {
    let budget = service::budget(Some(viewer_pack::VIEWER_KERNEL_S));
    // Every file read once, before the build, so the page and the copy are of one version.
    let script = projects::read(project)?;
    let modules = projects::modules(project)?;
    let digest = service::project_sha256(&script, &modules);
    let title = clean_title(&projects::part(project)?.title);
    let source = crate::saving::source(&script, project, modules.clone());
    let built = source.build(budget.script)?;
    let doc = service::parse_graph(built.graph.clone())?;
    let located = |e: String| crate::mcp::located(&built, &doc, e);
    let evaluated = service::evaluate_to_view(&doc, budget.kernel).map_err(located)?;

    let own_bodies = evaluated.body_names.iter().filter(|name| !evaluated.reference_bodies.contains(name)).count();
    let pieces = if evaluated.body_names.is_empty() { evaluated.snapshot.bodies } else { own_bodies };
    let size = evaluated.bounds.size();
    let size_mm = [size.x, size.y, size.z].map(parcad_evaluation::round_mm);
    let pictures = service::link_pictures(&evaluated)?;

    let mut files = Vec::new();
    let mut formats = Vec::new();
    // A surface has no inside to print, and only STEP carries it.
    let bodies = &evaluated.snapshot.named_bodies;
    let printable = if bodies.is_empty() {
        evaluated.snapshot.kind == "solid"
    } else {
        bodies.iter().filter(|body| !evaluated.reference_bodies.contains(&body.name)).all(|body| body.kind == "solid")
    };
    if printable {
        files.push(("part.3mf".to_string(), service::export_3mf(&doc, Some(budget.kernel), &title, None).map_err(located)?.bytes));
        files.push(("part.stl".to_string(), service::export_stl(&doc, Some(budget.kernel)).map_err(located)?.bytes));
        formats.extend(["3mf".to_string(), "stl".to_string()]);
    }
    files.push(("part.step".to_string(), service::export_step_within(&doc, Some(budget.kernel)).map_err(located)?.bytes));
    formats.push("step".to_string());
    fits(&files)?;

    let mesh = viewer_pack::packed(&doc, evaluated, budget.kernel, viewer_pack::MeshFormat::Drawn, viewer_pack::PackedFor::ThePage)
        .map_err(located)?;
    files.push((MESH.to_string(), mesh.to_string().into_bytes()));
    files.push((PICTURE.to_string(), pictures.plain));
    files.push((LINK_PICTURE.to_string(), pictures.marked));
    let mut sources: BTreeMap<&str, &str> = modules.iter().map(|(file, text)| (file.as_str(), text.as_str())).collect();
    sources.insert(projects::SOURCE, &script);
    files.push((SOURCES.to_string(), serde_json::to_vec(&sources).map_err(|e| format!("encoding the part's script: {e}"))?));

    let on = crate::limits::unix_now();
    let folder = service::sha256_12(format!("{digest}\0{title}\0{on}").as_bytes());
    let variant = built.variants.as_ref().map(|declared| declared.built.clone());
    let not_copied = not_copied(&built.leans_on);
    Ok(Made { version: Version { folder, digest, title, on, size_mm, pieces, variant, formats, not_copied }, files })
}

/// A copy is the part's own files. What it reads from elsewhere in the account
/// was not shared, so a part that needs it is shown and downloaded, and not copied.
fn not_copied(leans_on: &crate::script::LeansOn) -> Option<String> {
    let what = match (leans_on.parts.as_slice(), leans_on.fonts.as_slice()) {
        ([], []) => return None,
        ([part], _) => format!("it is built from another part of yours, {part}"),
        ([_, ..], _) => format!("it is built from other parts of yours: {}", leans_on.parts.join(", ")),
        ([], fonts) => format!("its text uses a font file of yours, {}", fonts.join(", ")),
    };
    Some(format!("{what}, and only this part is shared"))
}

/// All of a part's files together, held to what one export may be.
fn fits(files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let bytes: usize = files.iter().map(|(_, bytes)| bytes.len()).sum();
    match tenant::current().limits.export_bytes {
        Some(most) if bytes > most => Err(crate::limits::refuse(crate::limits::Limited::too_large_to_share(bytes, most))),
        _ => Ok(()),
    }
}

/// A title as a public page and a messenger show it.
fn clean_title(title: &str) -> String {
    let cut = one_line(title, TITLE_LENGTH);
    if cut.is_empty() { "A part".to_string() } else { cut }
}

/// `text` with nothing invisible in it and nothing that turns it round, on one line of `most` characters.
fn one_line(text: &str, most: usize) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
    };
    let spaced: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !hidden(*c)).collect();
    let words: Vec<&str> = spaced.split(' ').filter(|word| !word.is_empty()).collect();
    let mut cut: String = words.join(" ").chars().take(most).collect();
    cut.truncate(cut.trim_end().len());
    cut
}

/// The readable half of a link: the title's Latin letters and digits, in words.
fn address_name(title: &str) -> String {
    let lower: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    let mut name = String::new();
    for word in lower.split_whitespace() {
        if name.len() + word.len() + 1 > NAME_LENGTH {
            break;
        }
        if !name.is_empty() {
            name.push('-');
        }
        name.push_str(word);
    }
    name
}

/// An id no link has, from the system's own randomness: whoever does not have the link cannot guess it.
fn new_id(shares: &Shares) -> Result<String, String> {
    loop {
        let mut id = String::with_capacity(ID_LENGTH);
        while id.len() < ID_LENGTH {
            let mut byte = [0u8; 1];
            getrandom::fill(&mut byte).map_err(|e| format!("the system gave no random bytes: {e}"))?;
            // 248 is the last multiple of 31 in a byte: past it a letter would come up more often than another.
            if byte[0] < 248 {
                id.push(ALPHABET[byte[0] as usize % ALPHABET.len()] as char);
            }
        }
        if !shares.tenants.join(POINTERS).join(&id).exists() {
            return Ok(id);
        }
    }
}

fn is_id(text: &str) -> bool {
    text.len() == ID_LENGTH && text.bytes().all(|b| ALPHABET.contains(&b))
}

fn point(shares: &Shares, id: &str, owner: &TenantId) -> Result<(), String> {
    let folder = shares.tenants.join(POINTERS);
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(folder.join(id), owner.as_str()))
        .map_err(|e| format!("keeping the link: {e}"))
}

/// The pointers to every link of an account whose folder has just come from storage, which holds none.
#[cfg(feature = "bucket")]
pub(crate) fn point_again(tenants: &Path, owner: &TenantId) -> Result<(), String> {
    let shares = Shares { at: String::new(), tenants: tenants.to_path_buf(), revoked: Vec::new(), window: None, reports: false };
    records(&tenants.join(owner.as_str())).iter().try_for_each(|record| point(&shares, &record.id, owner))
}

// --------------------------------------------------------------- the stranger

/// What is at an address, for whoever opens it.
pub enum Found {
    Page(Page),
    /// The same part, whose address reads otherwise: this one.
    Elsewhere(String),
    /// It was here: its owner stopped sharing it, or deleted it.
    NoLongerShared,
    /// Whoever runs the server took it down.
    TakenDown,
    Nothing,
}

pub struct Page {
    pub id: String,
    pub slug: String,
    pub in_search: bool,
    pub version: Version,
    folder: PathBuf,
}

/// A file of a shared part, as it is sent.
pub struct File {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    /// What a download is saved as; `None` for what the page itself reads.
    pub filename: Option<String>,
}

impl Shares {
    pub fn find(&self, slug: &str) -> Found {
        let id = slug.rsplit('-').next().unwrap_or_default();
        let Some((root, record)) = self.record(id) else {
            return if is_id(id) && self.tenants.join(POINTERS).join(id).is_file() { Found::NoLongerShared } else { Found::Nothing };
        };
        if record.taken_down.is_some() {
            return Found::TakenDown;
        }
        let Some(version) = record.version.clone() else { return Found::NoLongerShared };
        if slug != record.slug() {
            return Found::Elsewhere(record.slug());
        }
        let folder = root.join(FOLDER).join(id).join(&version.folder);
        Found::Page(Page { id: record.id.clone(), slug: record.slug(), in_search: record.in_search, version, folder })
    }

    /// The record a link leads to, in an account that is still served.
    fn record(&self, id: &str) -> Option<(PathBuf, Record)> {
        if !is_id(id) {
            return None;
        }
        let owner = std::fs::read_to_string(self.tenants.join(POINTERS).join(id)).ok()?;
        let owner = TenantId::new(owner.trim()).ok().filter(|owner| !self.revoked.contains(owner))?;
        let root = self.tenants.join(owner.as_str());
        let record = record(&root, id)?;
        Some((root, record))
    }

    /// The page of a link given whole, as its last part, or as its id.
    fn page(&self, link: &str) -> Result<Page, String> {
        let slug = link.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let found = match self.find(slug) {
            Found::Elsewhere(slug) => self.find(&slug),
            found => found,
        };
        match found {
            Found::Page(page) => Ok(page),
            Found::NoLongerShared => Err("this part is no longer shared, so there is nothing to copy".to_string()),
            Found::TakenDown => Err("this part was taken down, so there is nothing to copy".to_string()),
            Found::Nothing | Found::Elsewhere(_) => Err(format!("there is no shared part at {link:?}: check that the whole link was copied")),
        }
    }
}

impl Page {
    /// The address of its picture, new with every version: a messenger keeps a picture by its address.
    pub fn picture_name(&self) -> String {
        format!("{}.jpg", self.version.folder)
    }

    /// The address of the picture a messenger shows.
    pub fn link_picture_name(&self) -> String {
        format!("{}-link.jpg", self.version.folder)
    }

    /// A file of the page by the name in its address; `None` for any other name.
    pub fn file(&self, name: &str) -> Option<File> {
        let read = |name: &str| std::fs::read(self.folder.join(name)).ok();
        if name == MESH {
            return Some(File { bytes: read(MESH)?, content_type: "application/json", filename: None });
        }
        if name.ends_with(".jpg") {
            // Whichever version's picture was asked for, this is the part as it is shared now.
            let marked = if name.ends_with("-link.jpg") { read(LINK_PICTURE) } else { None };
            return Some(File { bytes: marked.or_else(|| read(PICTURE))?, content_type: "image/jpeg", filename: None });
        }
        let format = name.strip_prefix("part.")?;
        let format = self.version.formats.iter().find(|known| *known == format)?;
        let title = &self.version.title;
        // The address keeps only a title's Latin letters, and a file need not.
        let stem = if title.is_ascii() { self.slug.strip_suffix(&self.id).unwrap_or_default().trim_end_matches('-').to_string() } else { service::as_file_name(title) };
        let stem = if stem.is_empty() { "part" } else { &stem };
        Some(File {
            bytes: if packs(name) { zstd::decode_all(read(name)?.as_slice()).ok()? } else { read(name)? },
            content_type: service::media_type(name),
            filename: Some(format!("{stem}.{format}")),
        })
    }

    pub fn copied(&self) -> bool {
        self.version.not_copied.is_none()
    }
}

/// Save the part at `link` as a new part of the current account, with its script and title, and say where it is.
pub fn copy(link: &str) -> Result<String, String> {
    let (_, shares) = here()?;
    let page = shares.page(link)?;
    // Without the reason, which names what its author did not share.
    if !page.copied() {
        return Err("this part can be viewed and downloaded but not copied: it is built from something its author did not share".to_string());
    }
    let sources = std::fs::read(page.folder.join(SOURCES)).map_err(|e| format!("reading the shared part: {e}"))?;
    let mut sources: BTreeMap<String, String> =
        serde_json::from_slice(&sources).map_err(|e| format!("reading the shared part: {e}"))?;
    let script = sources.remove(projects::SOURCE).ok_or("the shared part has no script")?;

    let stem = address_name(&page.version.title);
    let stem = if stem.is_empty() { "shared-part".to_string() } else { stem };
    let path = projects::free_name(&stem)?;
    let saved = projects::create(&path, &script)
        .and_then(|_| sources.iter().try_for_each(|(file, text)| projects::write_file(&path, file, text).map(drop)))
        .and_then(|()| projects::set_title(&path, &page.version.title));
    if let Err(e) = saved {
        // Half a part is worse than none, and the name has to be free for the next try.
        let _ = projects::remove(&path);
        return Err(e);
    }
    Ok(path)
}

// ---------------------------------------------------------------- the operator

/// One link, for whoever runs the server.
#[derive(Debug, Serialize)]
pub struct Listed {
    pub slug: String,
    pub account: String,
    pub title: Option<String>,
    pub open: bool,
    pub in_search: bool,
    pub taken_down: Option<TakenDown>,
}

/// Every link on the server, for `parcad shared list`.
pub fn list(tenants: &Path) -> Vec<Listed> {
    let mut found: Vec<Listed> = accounts(tenants)
        .flat_map(|(account, root)| {
            records(&root).into_iter().map(move |record| Listed {
                slug: record.slug(),
                account: account.to_string(),
                title: record.version.as_ref().map(|version| version.title.clone()),
                open: record.version.is_some() && record.taken_down.is_none(),
                in_search: record.in_search,
                taken_down: record.taken_down,
            })
        })
        .collect();
    found.sort_by(|a, b| a.slug.cmp(&b.slug));
    found
}

fn accounts(tenants: &Path) -> impl Iterator<Item = (TenantId, PathBuf)> {
    std::fs::read_dir(tenants).into_iter().flatten().filter_map(Result::ok).filter_map(|entry| {
        let account = TenantId::new(entry.file_name().to_str()?).ok()?;
        Some((account, entry.path()))
    })
}

/// Take a link down, or with no `why` put it back as it was. The copy stays on
/// disk until its owner stops sharing it, so a mistake is undone by one command.
pub fn take_down(tenants: &Path, link: &str, why: Option<&str>) -> Result<String, String> {
    let shares = Shares { at: String::new(), tenants: tenants.to_path_buf(), revoked: Vec::new(), window: None, reports: false };
    let slug = link.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let id = slug.rsplit('-').next().unwrap_or_default();
    let (root, record) = shares.record(id).ok_or_else(|| {
        format!("no link {link:?} on this server. Give the whole address, or its last 12 letters; `parcad shared list` has every one")
    })?;
    let at = taken_down_at(&root, &record.id);
    match why {
        Some(why) => {
            let down = TakenDown { on: crate::limits::unix_now(), why: why.trim().to_string() };
            put(&at, &serde_json::to_string(&down).map_err(|e| format!("encoding the reason: {e}"))?)?;
        }
        // Remembered first: the check may be about to close it a second time.
        None if at.exists() => std::fs::write(put_back_at(&root, &record.id), "")
            .and_then(|()| std::fs::remove_file(&at))
            .map_err(|e| format!("putting the link back: {e}"))?,
        None => {}
    }
    Ok(record.slug())
}

/// Links whose account is gone from the disk: nothing is left to say at their address.
pub(crate) fn sweep(tenants: &Path) -> usize {
    let pointers = std::fs::read_dir(tenants.join(POINTERS)).into_iter().flatten().filter_map(Result::ok);
    pointers
        .filter(|pointer| {
            let owner = std::fs::read_to_string(pointer.path()).ok();
            let account = owner.and_then(|owner| TenantId::new(owner.trim()).ok());
            let left = account.is_some_and(|account| tenants.join(account.as_str()).is_dir());
            !left && std::fs::remove_file(pointer.path()).is_ok()
        })
        .count()
}

#[cfg(test)]
#[path = "shared_tests.rs"]
pub(crate) mod tests;
