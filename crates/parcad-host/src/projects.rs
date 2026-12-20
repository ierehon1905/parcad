//! Where parts live.
//!
//! A tree of folders under one directory that the desktop window, a browser,
//! and an agent over MCP all read and write. There is no separate notion of an
//! "example": the parts that ship are seeded into this folder on first run and
//! are then ordinary projects — editable, renamable, deletable. That is the
//! point. An example that a user cannot open, change and save back is a
//! different kind of object from the thing they are about to make, and the
//! difference is invisible until they try.
//!
//! It also removes a real failure mode: examples compiled into the binary are
//! reachable only through whatever API was written for them, so an agent that
//! writes a part has nowhere to put it that the user can then open.
//!
//! A hosted account is the exception: copying every example into every
//! account would fill each one's quota with the same files, so the shipped
//! parts are listed beside the account's own from the one folder on the
//! server, read-only, and a save under one's name makes a copy of its own.
//!
//! ## A project is a `.parcad` folder
//!
//! ```text
//! ~/Library/Application Support/parcad/     (~/.local/share, %APPDATA%)
//! ├─ Mounts/                  an ordinary folder
//! │  ├─ Bracket.parcad/       one project
//! │  │  ├─ part.js            the source, and the only thing that is authoritative
//! │  │  ├─ parcad.json        title, tags, and the bodies the window hides
//! │  │  ├─ README.md          what the part is, written from measured values
//! │  │  └─ preview.png        the picker's thumbnail, keyed to the script it shows
//! │  └─ motor-mount.js        also a project
//! └─ .trash/                  what `remove` moved, recoverable by hand
//! ```
//!
//! The extension is on the *folder* so that a bare `ls` says what each entry is
//! without descending into it — the same reason the rest of this codebase names
//! things after intent. Nothing is registered as a macOS package: hiding the
//! innards from Finder would also hide them from the readers this layout exists
//! for.
//!
//! **`part.js` is the source of truth and everything beside it is derived.**
//! Deleting `README.md` or `preview.png` loses nothing; the next save
//! rewrites the one, and a window redraws the other. So no reader should ever
//! prefer them to the script, and nothing here caches a measurement — a stale number that looks fresh is the
//! failure this project refuses everywhere else.
//!
//! A loose `foo.js` anywhere in the tree is a project too, and stays one. An
//! agent that writes a file, or a person who drops one in, should not have to
//! know about any of the above; `convert` upgrades one when it is worth it.
//!
//! The folder is plain files on purpose. Nothing here owns a database, a lock,
//! or a binary format — `ls`, `grep`, an editor and git all work.

use crate::tenant::{self, Mode};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The part, inside a bundle. The name is fixed so a reader never has to guess
/// which of several scripts is the one that builds.
pub const SOURCE: &str = "part.js";
const MANIFEST: &str = "parcad.json";
const README: &str = "README.md";
const PREVIEW: &str = "preview.png";
/// The suffix that makes a folder a project.
const BUNDLE: &str = "parcad";
/// Removed parts are moved here rather than unlinked. A project folder is the
/// user's own files; losing one to a mis-click in a list is not recoverable,
/// and a hidden folder they can rummage through is.
const TRASH: &str = ".trash";
/// Earlier scripts, kept before something replaced them: `.history/<path>/`,
/// one file per version named by its Unix time in milliseconds. At the root
/// rather than in the bundle so a loose `.js` has history too.
const HISTORY: &str = ".history";
/// The extension of the [`Stamp`] beside a version.
const BY: &str = "by";
/// Versions kept per project; the oldest go first.
const HISTORY_KEPT: usize = 50;
/// What has already been seeded, one name per line.
///
/// A list rather than a flag: a parcad that ships a new part should still add
/// it to an existing folder, and a part that has been seeded once should stay
/// gone once the user is done with it.
const SEEDED: &str = ".seeded";
/// How far down the walk goes. A guard against a symlink cycle, not a policy —
/// nobody nests parts eight deep on purpose.
const MAX_DEPTH: usize = 8;

/// Where the current tenant's projects live: the one path everything below
/// is joined onto. `tenant::Tenant::local` says where that is for this
/// machine's own user, and how `PARCAD_PROJECTS_DIR` moves it.
pub fn dir() -> PathBuf {
    tenant::current().root.clone()
}

// ------------------------------------------------------------------ the tree

/// One entry as the picker shows it.
#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Entry {
    Folder {
        /// The leaf, for a label.
        name: String,
        /// Slash-separated from the project root, which is what every other
        /// call here takes.
        path: String,
        children: Vec<Entry>,
    },
    Part(Part),
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub path: String,
    /// The manifest's title, or the file stem made readable. Never empty.
    pub title: String,
    /// False for a loose `.js`, which has nowhere to keep a title, a thumbnail
    /// or a description. The UI offers to convert those.
    pub bundle: bool,
    /// The script's digest, as [`crate::service::script_sha256`] gives it: what
    /// a thumbnail must have been drawn from to be current.
    pub source: String,
    /// `preview.png`, when there is one to be asked for, and what it was drawn
    /// from. The image itself is a separate request so that listing a hundred
    /// parts stays one small reply.
    pub thumbnail: Option<Drawn>,
    pub tags: Vec<String>,
    /// The bodies the window hides when it opens this part; see [`Manifest::hidden`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
    /// Seconds since the epoch, from the source file. Read from the filesystem
    /// rather than written into the manifest: a recorded timestamp is a claim,
    /// and this one is a measurement that cannot go stale.
    pub modified: Option<u64>,
    /// One of the parts a hosted server ships: read-only, and in no
    /// account's storage. Saving under its name makes a copy of one's own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shipped: bool,
    /// On a hosted account, the day this part is deleted unless something
    /// reads, builds or saves it first (`storage.rs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
}

/// What a thumbnail says it was drawn from. Both are `None` for a picture from
/// before thumbnails carried them, which is as stale as a wrong one.
#[derive(serde::Serialize, Debug, PartialEq, Default)]
pub struct Drawn {
    /// The digest of the `part.js` it shows.
    pub source: Option<String>,
    /// Which look drew it: the window bumps its own number when the camera or
    /// the scene changes, and every card redraws.
    pub look: Option<u32>,
}

const SOURCE_KEY: &str = "parcad:source";
const LOOK_KEY: &str = "parcad:look";

/// What a project's `parcad.json` carries.
///
/// Deliberately small. Anything derivable from the script or the filesystem is
/// not in here, because two sources for one fact is one source too many.
#[derive(serde::Serialize, serde::Deserialize, Default, Debug)]
pub struct Manifest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Bodies the window hides when it opens the part: how it was last looked
    /// at, kept in the folder so the view travels with it. Never what the part
    /// is — every build, measurement and render still has every body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
}

/// The whole tree, folders before parts and each alphabetical: the account's
/// own, and on a hosted server each shipped part it has no part of the same
/// name for.
pub fn tree() -> Result<Vec<Entry>, String> {
    let mut entries = walk(&dir(), "", 0)?;
    if let Some(shipped) = shipped() {
        let mut own = Vec::new();
        flatten(&entries, &mut own);
        for (name, _) in seed_parts(&shipped).unwrap_or_default() {
            if !own.contains(&name) && occupied(&name).is_ok_and(|occupied| !occupied) {
                if let Ok(part) = describe(name.rsplit('/').next().unwrap_or(&name), &name) {
                    insert(&mut entries, &name, part);
                }
            }
        }
    }
    Ok(entries)
}

/// Put `part` at `path` in the tree, making the folders on the way, in the
/// order [`walk`] keeps.
fn insert(entries: &mut Vec<Entry>, path: &str, part: Part) {
    match path.split_once('/') {
        None => entries.push(Entry::Part(part)),
        Some((folder, rest)) => {
            let at = entries
                .iter()
                .position(|e| matches!(e, Entry::Folder { name, .. } if name == folder))
                .unwrap_or_else(|| {
                    let prefix = part.path[..part.path.len() - rest.len() - 1].to_string();
                    entries.push(Entry::Folder { name: folder.to_string(), path: prefix, children: Vec::new() });
                    entries.len() - 1
                });
            if let Entry::Folder { children, .. } = &mut entries[at] {
                insert(children, rest, part);
            }
        }
    }
    let (mut folders, parts): (Vec<Entry>, Vec<Entry>) = entries.drain(..).partition(|e| matches!(e, Entry::Folder { .. }));
    let mut parts = parts;
    folders.sort_by_key(key);
    parts.sort_by_key(key);
    folders.extend(parts);
    *entries = folders;
}

/// Where the parts a hosted server ships are, when the current tenant is
/// on one that ships them.
fn shipped() -> Option<PathBuf> {
    let tenant = tenant::current();
    tenant.shipped.clone().filter(|_| tenant.mode == Mode::Hosted)
}

/// The folder a hosted server serves its shipped parts from: the one a
/// local install seeds from.
pub fn shipped_dir() -> Option<PathBuf> {
    seed_dir(None)
}

fn walk(at: &Path, prefix: &str, depth: usize) -> Result<Vec<Entry>, String> {
    if depth > MAX_DEPTH {
        return Ok(Vec::new());
    }
    let entries = std::fs::read_dir(at)
        .map_err(|e| format!("reading the project folder {}: {e}", tenant::shown(at)))?;

    let mut folders = Vec::new();
    let mut parts = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Some(file) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
            continue;
        };
        // `.trash` and anything else dotted stays out of the picker. A user who
        // wants it back goes to the folder, which is the point of keeping it.
        if file.starts_with('.') {
            continue;
        }
        let child = if prefix.is_empty() {
            file.clone()
        } else {
            format!("{prefix}/{file}")
        };

        // An entry no project path can name — a hosted root's link outside
        // it — is not a part of this folder, and one such entry must not cost
        // the listing of every other.
        let suffix = format!(".{BUNDLE}");
        if path.is_dir() {
            match file.strip_suffix(&suffix) {
                Some(stem) => {
                    let at = child.strip_suffix(&suffix).unwrap_or(&child).to_string();
                    parts.extend(describe(stem, &at).map(Entry::Part));
                }
                None => folders.push(Entry::Folder {
                    name: file,
                    path: child.clone(),
                    children: walk(&path, &child, depth + 1)?,
                }),
            }
        } else if let Some(stem) = file.strip_suffix(".js") {
            let at = child.strip_suffix(".js").unwrap_or(&child).to_string();
            parts.extend(describe(stem, &at).map(Entry::Part));
        }
    }

    folders.sort_by_key(key);
    parts.sort_by_key(key);
    folders.extend(parts);
    Ok(folders)
}

fn key(entry: &Entry) -> String {
    match entry {
        Entry::Folder { name, .. } => name.to_lowercase(),
        Entry::Part(part) => part.name.to_lowercase(),
    }
}

/// One part, as much as the filesystem can say about it without evaluating it.
fn describe(stem: &str, path: &str) -> Result<Part, String> {
    let located = locate(path)?;
    let manifest = located.manifest();
    let modified = std::fs::metadata(&located.source)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_secs());

    Ok(Part {
        name: stem.to_string(),
        path: path.to_string(),
        title: manifest.title.unwrap_or_else(|| readable(stem)),
        bundle: located.bundle.is_some(),
        source: digest(path).unwrap_or_else(|_| crate::service::script_sha256("")),
        thumbnail: located.in_bundle(PREVIEW).and_then(|p| drawn(&p)),
        tags: manifest.tags,
        hidden: manifest.hidden,
        modified,
        shipped: located.shipped,
        expires: (!located.shipped).then(|| crate::storage::expires_on(located.root())).flatten(),
    })
}

/// A file stem as a person would write it. `pipe-tee` is a filename; "pipe tee"
/// is what it is called.
pub fn readable(stem: &str) -> String {
    stem.replace(['-', '_'], " ")
}

/// What a hosted account's listing says beside the names: which are shipped,
/// when each of its own is deleted, and what its storage holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub shipped: Vec<String>,
    pub expires: Vec<(String, String)>,
    pub usage: crate::storage::Usage,
}

/// [`Kept`] for the current account, or `None` for a local user, whose parts
/// are all their own and kept for good.
pub fn kept() -> Result<Option<Kept>, String> {
    if tenant::current().mode != Mode::Hosted {
        return Ok(None);
    }
    let mut parts = Vec::new();
    fn every<'a>(entries: &'a [Entry], into: &mut Vec<&'a Part>) {
        for entry in entries {
            match entry {
                Entry::Folder { children, .. } => every(children, into),
                Entry::Part(part) => into.push(part),
            }
        }
    }
    let tree = tree()?;
    every(&tree, &mut parts);
    let mut shipped: Vec<String> = parts.iter().filter(|p| p.shipped).map(|p| p.path.clone()).collect();
    let mut expires: Vec<(String, String)> =
        parts.iter().filter_map(|p| Some((p.path.clone(), p.expires.clone()?))).collect();
    shipped.sort();
    expires.sort();
    Ok(Some(Kept {
        shipped,
        expires,
        usage: crate::storage::usage(&dir()),
    }))
}

/// Every project, by path, flattened and sorted. What MCP lists.
pub fn list() -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    flatten(&tree()?, &mut names);
    names.sort();
    Ok(names)
}

fn flatten(entries: &[Entry], into: &mut Vec<String>) {
    for entry in entries {
        match entry {
            Entry::Folder { children, .. } => flatten(children, into),
            Entry::Part(part) => into.push(part.path.clone()),
        }
    }
}

// ------------------------------------------------------------- one project

/// A project on disk, in whichever of the two forms it is stored.
struct Located {
    /// The script. This is the file that matters.
    source: PathBuf,
    /// The `.parcad` folder, when there is one.
    bundle: Option<PathBuf>,
    /// A part the server ships, outside the account's folder and read-only.
    shipped: bool,
}

impl Located {
    /// A file beside the source, or `None` when the project is a loose `.js`
    /// and has nowhere to keep one.
    fn in_bundle(&self, file: &str) -> Option<PathBuf> {
        self.bundle.as_ref().map(|dir| dir.join(file))
    }

    /// The manifest, or the default. A malformed one reads as absent on
    /// purpose: it holds a title and some tags, and refusing to list a part
    /// because its label is unparseable would lose the part over the label.
    fn manifest(&self) -> Manifest {
        self.in_bundle(MANIFEST)
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Everything the project occupies — the bundle folder, or the lone file.
    fn root(&self) -> &Path {
        self.bundle.as_deref().unwrap_or(&self.source)
    }
}

/// Find a project by path, in either form: the account's own, else on a
/// hosted server a part it ships under that name.
fn locate(path: &str) -> Result<Located, String> {
    let base = safe(path)?;
    let bundle = suffixed(&base, BUNDLE);
    if bundle.is_dir() {
        let bundle = confined(bundle)?;
        return Ok(Located {
            source: bundle.join(SOURCE),
            bundle: Some(bundle),
            shipped: false,
        });
    }
    let loose = suffixed(&base, "js");
    if loose.is_file() {
        return Ok(Located {
            source: confined(loose)?,
            bundle: None,
            shipped: false,
        });
    }
    // The name was checked by `safe`, segment by segment, so it stays under
    // the shipped folder, which is the server's own and read-only.
    if let Some(shipped) = shipped() {
        let source = path.split('/').fold(shipped, |at, segment| at.join(segment)).with_extension("js");
        if source.is_file() {
            return Ok(Located {
                source,
                bundle: None,
                shipped: true,
            });
        }
    }
    Err(format!(
        "no project at {path:?}. Use the project list to see what exists."
    ))
}

/// Refuse to move, remove or restructure a shipped part, naming what does
/// change it.
fn own(path: &str, located: &Located) -> Result<(), String> {
    if located.shipped {
        return Err(format!(
            "{path:?} is a part this server ships: it is read-only and in no account's storage. To change \
             it, save_project or edit_part it, which saves a copy of your own under the same name."
        ));
    }
    Ok(())
}

/// A shipped part's name, as this account's own: a copy, made on its first save.
fn own_copy(base: &Path) -> Result<PathBuf, String> {
    let bundle = suffixed(base, BUNDLE);
    create_dir(&bundle)?;
    write_file_at(&bundle.join(MANIFEST), &manifest_json(base_name(base))?)?;
    Ok(bundle.join(SOURCE))
}

/// Whether anything already occupies that path — either form, a folder, or
/// a part the server ships under that name.
fn taken(path: &str) -> Result<bool, String> {
    Ok(occupied(path)? || locate(path).is_ok())
}

/// Whether the account's own folder has anything at that path.
fn occupied(path: &str) -> Result<bool, String> {
    let base = safe(path)?;
    Ok(suffixed(&base, BUNDLE).exists() || suffixed(&base, "js").exists() || base.is_dir())
}

fn suffixed(base: &Path, extension: &str) -> PathBuf {
    let leaf = base.file_name().unwrap_or_default().to_string_lossy();
    base.with_file_name(format!("{leaf}.{extension}"))
}

/// Where an export of this project belongs on disk.
///
/// Beside the source, and named after the part: `bracket.parcad/bracket.stl`,
/// or `flange.stl` next to a loose `flange.js`. Two reasons it is not a scratch
/// path or the process's working directory, which is what it used to be.
///
/// The first is that the desktop export wrote to the *relative* path
/// `"part.stl"`, so a bundled `.app` put it wherever macOS happened to have set
/// the working directory — a file the user was told had been written and could
/// not find. The second is the rule this folder already follows: a `.parcad`
/// folder holds the source and everything derived from it, and an STL is
/// derived. `tree()` never descends into a bundle and ignores every file that
/// is not `.js`, so an export beside the source is invisible to the picker.
/// One variant of the part is named after the part and itself.
pub fn export_path(path: &str, variant: Option<&str>, extension: &str) -> Result<PathBuf, String> {
    if let Some((variant, why)) = variant.and_then(|variant| Some((variant, not_a_name(variant)?))) {
        return Err(format!("variant {variant:?} cannot go in a file's name ({why})"));
    }
    let located = locate(path)?;
    own(path, &located)?;
    let leaf = safe(path)?
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let variant = variant.map(|variant| format!("-{variant}")).unwrap_or_default();
    let name = format!("{leaf}{variant}.{extension}");
    Ok(match located.bundle {
        Some(bundle) => bundle.join(name),
        // A loose script has no folder of its own, so the export lands beside
        // it in the project folder rather than inventing one.
        None => located.source.with_file_name(name),
    })
}

/// The one authoritative file of a project: `part.js`, or the loose `.js`.
///
/// Derived files beside it are disposable, so this is the only path worth
/// handing to an editor the user will type into.
pub fn source_path(path: &str) -> Result<PathBuf, String> {
    Ok(locate(path)?.source)
}

/// The font file `text(…, { font })` names: in the folder the part's script is
/// in — its `.parcad` folder, or the one a loose `.js` sits in — or below it.
/// An imported part's font is in that part's folder, not its importer's.
pub fn font_path(part: &str, file: &str) -> Result<PathBuf, String> {
    let bad = |why: &str| -> Result<PathBuf, String> {
        Err(format!(
            "text's font {file:?} {why}; `font` names a .ttf or .otf file in the part's own folder, \
             like \"Label.ttf\" or \"fonts/Label.otf\""
        ))
    };
    match file.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).as_deref() {
        Some("ttf" | "otf") => {}
        Some("woff" | "woff2") => return bad("is a web font, which is compressed: use the .ttf or .otf it was made from"),
        Some("ttc" | "otc") => return bad("is a collection of several fonts: save the one you want as a .ttf or .otf"),
        _ => return bad("is not a font file"),
    }
    let located = locate(part)?;
    let folder = located.source.parent().map(Path::to_path_buf).unwrap_or_else(dir);
    let mut path = folder.clone();
    for segment in file.split('/') {
        if let Some(why) = not_a_name(segment) {
            return bad(&format!("is not a path inside the part's folder ({why})"));
        }
        path.push(segment);
    }
    let path = confined(path)?;
    if !path.is_file() {
        return Err(format!(
            "text's font {file:?} is not in {}, the folder {part}'s script is in: put the .ttf or .otf file there",
            tenant::shown(&folder)
        ));
    }
    Ok(path)
}

pub fn read(path: &str) -> Result<String, String> {
    let located = locate(path)?;
    let script = std::fs::read_to_string(&located.source).map_err(|e| {
        format!(
            "reading {} ({e}). The project is there but its source is not; \
             a project folder must contain {SOURCE}.",
            tenant::shown(&located.source)
        )
    })?;
    if !located.shipped {
        crate::storage::touch(located.root());
    }
    Ok(script)
}

/// One `.js` file of a project, as `read_project` lists it.
#[derive(serde::Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct ProjectFile {
    /// Its path inside the project's folder, as an import writes it after `./`.
    pub file: String,
    pub bytes: u64,
    pub lines: usize,
}

/// The most folders below a project's own that a file of it may sit in.
const FILE_DEPTH: usize = 4;

/// Why `file` cannot be a file of a project an import names, or `None`.
fn file_fault(file: &str) -> Option<String> {
    if !file.ends_with(".js") {
        return Some(format!("{file:?} is not a .js file; a project's files are part.js and the modules beside it, like lib.js"));
    }
    let segments: Vec<&str> = file.split('/').collect();
    if segments.len() > FILE_DEPTH + 1 {
        return Some(format!("{file:?} is more than {FILE_DEPTH} folders deep inside the project"));
    }
    for segment in segments {
        let named = segment.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            && segment.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
        if !named {
            return Some(format!(
                "{file:?} is not a file name a project holds: letters, digits, _ . and -, \
                 not starting with a dot, in folders separated by /"
            ));
        }
    }
    None
}

/// The project's `.parcad` folder, or a refusal naming the fix for a loose `.js`.
fn folder_for_files(path: &str, located: &Located, file: &str) -> Result<PathBuf, String> {
    located.bundle.clone().ok_or_else(|| {
        format!(
            "{path:?} is a loose .js, which has no folder for {file}: convert it to a project \
             (Convert in the parts list makes it a {path}.{BUNDLE} folder) and put {file} in that folder"
        )
    })
}

/// Every `.js` file of a project: `part.js` first, then the rest by path.
pub fn files(path: &str) -> Result<Vec<ProjectFile>, String> {
    let located = locate(path)?;
    let describe_file = |file: String, at: &Path| -> Option<ProjectFile> {
        let text = std::fs::read_to_string(at).ok()?;
        Some(ProjectFile { file, bytes: text.len() as u64, lines: text.lines().count() })
    };
    let Some(folder) = located.bundle.clone() else {
        return Ok(describe_file(SOURCE.to_string(), &located.source).into_iter().collect());
    };
    let mut found = Vec::new();
    collect_files(&folder, "", 0, &mut found);
    found.sort_by(|a, b| (a != SOURCE, a).cmp(&(b != SOURCE, b)));
    Ok(found.into_iter().filter_map(|file| describe_file(file.clone(), &folder.join(&file))).collect())
}

fn collect_files(at: &Path, prefix: &str, depth: usize, into: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(at) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        let file = format!("{prefix}{name}");
        if kind.is_dir() && depth < FILE_DEPTH && !name.ends_with(&format!(".{BUNDLE}")) {
            collect_files(&entry.path(), &format!("{file}/"), depth + 1, into);
        } else if kind.is_file() && file_fault(&file).is_none() {
            into.push(file);
        }
    }
}

/// One file of a project by its path inside the project's folder: `part.js`,
/// or a module an import names, like `lib.js`.
pub fn read_file(path: &str, file: &str) -> Result<String, String> {
    if file == SOURCE {
        return read(path);
    }
    if let Some(fault) = file_fault(file) {
        return Err(fault);
    }
    let located = locate(path)?;
    let folder = folder_for_files(path, &located, file)?;
    let at = confined(folder.join(file))?;
    match std::fs::read_to_string(&at) {
        Ok(text) => {
            if !located.shipped {
                crate::storage::touch(located.root());
            }
            Ok(text)
        }
        Err(_) if !at.is_file() => {
            let others: Vec<String> = files(path)?.into_iter().map(|f| f.file).filter(|f| f != SOURCE).collect();
            let near = others
                .iter()
                .find(|other| other.eq_ignore_ascii_case(file))
                .map(|other| format!("; did you mean {other}?"))
                .unwrap_or_default();
            Err(if others.is_empty() {
                format!("there is no {file} in {path}{near}: it holds only {SOURCE}")
            } else {
                format!("there is no {file} in {path}{near}; its files are {}", others.join(", "))
            })
        }
        Err(e) => Err(format!("reading {}: {e}", tenant::shown(&at))),
    }
}

/// Every file of a project but `part.js`, with its text.
pub fn modules(path: &str) -> Result<BTreeMap<String, String>, String> {
    files(path)?
        .into_iter()
        .filter(|f| f.file != SOURCE)
        .map(|f| read_file(path, &f.file).map(|text| (f.file, text)))
        .collect()
}

/// The digest a thumbnail and a snapshot are keyed to: every file of the project.
pub fn digest(path: &str) -> Result<String, String> {
    Ok(crate::service::project_sha256(&read(path)?, &modules(path)?))
}

/// Write one file of an existing project: `part.js` through [`write`], a
/// module beside it otherwise.
pub fn write_file(path: &str, file: &str, text: &str) -> Result<String, String> {
    if file == SOURCE {
        return write(path, text);
    }
    if let Some(fault) = file_fault(file) {
        return Err(fault);
    }
    crate::limits::script_fits(text)?;
    let located = locate(path).map_err(|_| {
        format!("{path:?} is not a project yet: save its {SOURCE} first (save_project), then {file} beside it")
    })?;
    if located.shipped {
        return Err(format!("{path:?} is one of the parts this server ships: save its {SOURCE} under a name of your own first"));
    }
    let folder = folder_for_files(path, &located, file)?;
    let at = confined(folder.join(file))?;
    crate::storage::room_for(&at, text.len() as u64)?;
    counted_save(path, || {
        if let Some(parent) = at.parent() {
            create_dir(parent)?;
        }
        write_file_at(&at, text)
    })?;
    crate::storage::touch(located.root());
    Ok(tenant::shown(&at))
}

/// Save through `save`, counted by the part's age before it (`people.rs`)
/// where the account is a person's on a server that counts them.
fn counted_save(path: &str, save: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let tenant = tenant::current();
    let Some(person) = &tenant.person else { return save() };
    let life = life_of(path);
    save()?;
    person.saved(life, crate::limits::unix_now());
    Ok(())
}

/// When a project was made and last saved; `None` for one not there yet. Made
/// at its oldest kept version or its folder's birth, whichever is earlier: a
/// server moved to another disk gives every folder a new birth.
fn life_of(path: &str) -> Option<crate::people::PartLife> {
    let located = locate(path).ok().filter(|located| !located.shipped)?;
    let seconds = |time: std::time::SystemTime| time.duration_since(std::time::UNIX_EPOCH).ok().map(|since| since.as_secs());
    let saved_at = |file: PathBuf| seconds(std::fs::metadata(file).ok()?.modified().ok()?);
    let folder = located.source.parent()?;
    let saved = files(path).ok()?.into_iter().filter_map(|file| match file.file.as_str() {
        SOURCE => saved_at(located.source.clone()),
        module => saved_at(folder.join(module)),
    });
    let saved = saved.max()?;
    let made = std::fs::metadata(located.root()).ok().and_then(|meta| seconds(meta.created().ok()?));
    let oldest_kept = snapshots(path).ok().and_then(|kept| kept.last()?.id.parse::<u64>().ok()).map(|ms| ms / 1000);
    let born = made.into_iter().chain(oldest_kept).min().unwrap_or(saved);
    Some(crate::people::PartLife::new(born.min(saved), saved))
}

/// Take a module out of a project, into the trash beside removed projects:
/// these are the user's files, and a removal is undone from there. `part.js`
/// stays: it is the project.
pub fn remove_file(path: &str, file: &str) -> Result<String, String> {
    if file == SOURCE {
        return Err(format!("{SOURCE} is the project itself; remove the project to remove it"));
    }
    if let Some(fault) = file_fault(file) {
        return Err(fault);
    }
    let located = locate(path)?;
    own(path, &located)?;
    let at = confined(folder_for_files(path, &located, file)?.join(file))?;
    let trash = dir().join(TRASH);
    create_dir(&trash)?;
    // The project and the file in one flat name, as `remove` flattens a project's.
    let flattened = format!("{path}/{file}").replace('/', "·");
    let stem = flattened.strip_suffix(".js").unwrap_or(&flattened).to_string();
    let mut target = trash.join(&flattened);
    let mut nth = 1;
    while target.exists() {
        target = trash.join(format!("{stem}-{nth}.js"));
        nth += 1;
    }
    std::fs::rename(&at, &target).map_err(|e| format!("moving {} to the trash: {e}", tenant::shown(&at)))?;
    crate::storage::touch(&target);
    Ok(tenant::shown(&target))
}

/// Write a project's source, creating it if it is new.
///
/// A project that already exists keeps the form it is in — saving must not
/// silently restructure a folder the user is looking at in Finder. A new one is
/// a bundle, because that is the form with somewhere to put a description.
pub fn write(path: &str, script: &str) -> Result<String, String> {
    let base = safe(path)?;
    crate::limits::script_fits(script)?;
    let located = locate(path).ok().filter(|located| !located.shipped);
    // Judged before anything is made, so a refusal leaves no empty bundle.
    let target = located.as_ref().map_or_else(|| suffixed(&base, BUNDLE).join(SOURCE), |l| l.source.clone());
    crate::storage::room_for(&target, script.len() as u64)?;
    let source = match &located {
        Some(located) => located.source.clone(),
        None => own_copy(&base)?,
    };
    counted_save(path, || {
        if let Some(parent) = source.parent() {
            create_dir(parent)?;
        }
        write_file_at(&source, script)
    })?;
    crate::storage::touch(located.as_ref().map_or_else(|| suffixed(&base, BUNDLE), |l| l.root().to_path_buf()).as_path());
    Ok(tenant::shown(&source))
}

/// Create a project, refusing to overwrite one.
///
/// Separate from `write` because "new part" and "save" are different intents
/// and only one of them should ever be able to lose work.
pub fn create(path: &str, script: &str) -> Result<String, String> {
    if taken(path)? {
        return Err(format!(
            "{path:?} already exists. Pick another name, or open it and save over it."
        ));
    }
    write(path, script)
}

/// The description beside the part, for whoever opens the folder next.
///
/// Ignored for a loose `.js`, which has nowhere to put it — that is not an
/// error, it is the trade the loose form makes.
pub fn write_readme(path: &str, text: &str) -> Result<(), String> {
    let Some(file) = locate(path)?.in_bundle(README) else {
        return Ok(());
    };
    write_file_at(&file, text)
}

/// A thumbnail of the script as it is now, keyed so the picker can tell when
/// it no longer is. A loose `.js` has nowhere to keep one, which is not an
/// error — the trade the loose form makes.
///
/// Refused when `part.js` has changed since `source`: a slow draw must not
/// land over a newer edit and then read as current.
pub fn write_preview(path: &str, png: &[u8], source: &str, look: u32) -> Result<(), String> {
    let located = locate(path)?;
    let Some(file) = located.in_bundle(PREVIEW) else {
        return Ok(());
    };
    crate::storage::room_for(&file, png.len() as u64)?;
    let now = digest(path).unwrap_or_default();
    if now != source {
        return Err(format!(
            "{path:?} has changed since this thumbnail was drawn (script {source}, now {now}); draw it again from the script as it is"
        ));
    }
    let keyed = crate::png_text::with_text(png, &[(SOURCE_KEY, source), (LOOK_KEY, &look.to_string())])?;
    // Renamed into place, so the picker never reads half an image.
    let partial = file.with_extension("png.partial");
    std::fs::write(&partial, keyed).map_err(|e| format!("writing {}: {e}", tenant::shown(&partial)))?;
    std::fs::rename(&partial, &file).map_err(|e| format!("writing {}: {e}", tenant::shown(&file)))
}

/// The same, from what a canvas hands the frontend.
///
/// The decode lives here rather than in each of the three adapters: a `data:`
/// URL is the transport the preview arrives in, and one reader of that format
/// is enough.
pub fn write_preview_data_url(path: &str, data_url: &str, source: &str, look: u32) -> Result<(), String> {
    use base64::Engine;
    let payload = data_url
        .strip_prefix("data:image/png;base64,")
        .ok_or("a preview must be a data:image/png;base64 URL")?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| format!("decoding the preview image: {e}"))?;
    write_preview(path, &png, source, look)
}

/// What `file` was drawn from, or `None` when there is no image there.
fn drawn(file: &Path) -> Option<Drawn> {
    let opened = std::io::BufReader::new(std::fs::File::open(file).ok()?);
    let mut found = Drawn::default();
    for (keyword, value) in crate::png_text::text(opened) {
        match keyword.as_str() {
            SOURCE_KEY => found.source = Some(value),
            LOOK_KEY => found.look = value.parse().ok(),
            _ => {}
        }
    }
    Some(found)
}

/// Where the preview is, when the project has one.
pub fn preview_path(path: &str) -> Option<String> {
    locate(path)
        .ok()?
        .in_bundle(PREVIEW)
        .filter(|file| file.is_file())
        .map(|file| file.to_string_lossy().to_string())
}

/// Why a version was kept: who was about to change the part, and when; or
/// that it is what stood on screen unsaved, and was never the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// `None` for a screen never saved.
    pub by: Option<By>,
    /// Unix time in milliseconds.
    pub at: u128,
}

impl Stamp {
    fn text(self) -> String {
        format!("{} {}", self.by.map_or("screen", By::word), self.at)
    }

    fn read(text: &str) -> Option<Stamp> {
        let (word, at) = text.trim().split_once(' ')?;
        let by = By::read(word);
        (by.is_some() || word == "screen").then_some(())?;
        Some(Stamp { by, at: at.parse().ok()? })
    }
}

/// Who made a change.
#[derive(serde::Serialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum By {
    /// A person, saving in a window.
    User,
    /// A model, through a tool.
    Model,
}

impl By {
    fn word(self) -> &'static str {
        match self {
            By::User => "user",
            By::Model => "model",
        }
    }

    fn read(word: &str) -> Option<By> {
        [By::User, By::Model].into_iter().find(|by| by.word() == word)
    }
}

/// One kept version of a project's script.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// The id to restore it by: its Unix time in milliseconds.
    pub id: String,
    /// The file, which is plain JavaScript.
    pub path: String,
    /// `None` on one from before 0.0.65.
    pub stamp: Option<Stamp>,
}

fn history_dir(path: &str) -> Result<PathBuf, String> {
    safe(path)?;
    Ok(dir().join(HISTORY).join(path))
}

/// Keep the project's script as it is on disk, before a save replaces it.
/// `None` when there is nothing yet to keep.
pub fn snapshot(path: &str, by: By) -> Result<Option<String>, String> {
    match read(path) {
        Ok(script) => keep(path, &script, &modules(path).unwrap_or_default(), Some(by)).map(Some),
        Err(_) => Ok(None),
    }
}

/// A window saves whenever the editor loses the caret, so a person's saves
/// within this of their last kept version are one change.
const ONE_SITTING_MS: u128 = 10 * 60 * 1000;

/// Keep the project as it is on disk before a window saves `script`, the
/// `files` beside it and the `removed` ones over it, unless that changes
/// nothing or carries on the change the person is making.
pub fn keep_for_user(path: &str, script: &str, files: &BTreeMap<String, String>, removed: &[String]) -> Result<(), String> {
    let Ok(saved) = read(path) else { return Ok(()) };
    let modules = modules(path)?;
    let same = saved == script && files.iter().all(|(file, text)| modules.get(file) == Some(text)) && !removed.iter().any(|file| modules.contains_key(file));
    if same {
        return Ok(());
    }
    let carries_on = snapshots(path)?
        .first()
        .and_then(|newest| newest.stamp)
        .is_some_and(|stamp| stamp.by == Some(By::User) && now_ms().saturating_sub(stamp.at) < ONE_SITTING_MS);
    if !carries_on {
        keep(path, &saved, &modules, Some(By::User))?;
    }
    Ok(())
}

/// Keep what stands on screen before an agent replaces it. Text that is the
/// saved part's is kept as that, unstamped by anyone's change of it.
pub fn keep_screen(path: &str, script: &str, files: &BTreeMap<String, String>) -> Result<String, String> {
    keep(path, script, files, None)
}

pub fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Keep a script as a version of `path`, before `by` changes it, or as a
/// screen never saved. A script identical to the newest version is not kept
/// twice: nothing changed since, so whoever changes it now is who it is
/// stamped with.
fn keep(path: &str, script: &str, modules: &BTreeMap<String, String>, by: Option<By>) -> Result<String, String> {
    let dir = history_dir(path)?;
    let kept = snapshots(path)?;
    if let Some(newest) = kept.first() {
        let same_script = std::fs::read_to_string(snapshot_file(&dir, newest)).is_ok_and(|text| text == script);
        if same_script && read_snapshot_files(path, &newest.id).is_ok_and(|kept| kept == *modules) {
            if by.is_some() {
                write_file_at(&dir.join(format!("{}.{BY}", newest.id)), &Stamp { by, at: now_ms() }.text())?;
            }
            return Ok(newest.path.clone());
        }
    }
    create_dir(&dir)?;
    let newest = kept
        .first()
        .and_then(|s| s.id.parse::<u128>().ok())
        .unwrap_or(0);
    let at = now_ms();
    let id = at.max(newest + 1);
    let file = dir.join(format!("{id}.js"));
    for (name, text) in modules {
        let at = dir.join(id.to_string()).join(name);
        if let Some(parent) = at.parent() {
            create_dir(parent)?;
        }
        write_file_at(&at, text)?;
    }
    write_file_at(&dir.join(format!("{id}.{BY}")), &Stamp { by, at }.text())?;
    write_file_at(&file, script)?;
    for old in kept.iter().skip(HISTORY_KEPT - 1) {
        let _ = std::fs::remove_file(snapshot_file(&dir, old));
        let _ = std::fs::remove_file(dir.join(format!("{}.{BY}", old.id)));
        let _ = std::fs::remove_dir_all(dir.join(&old.id));
    }
    Ok(tenant::shown(&file))
}

/// The other files kept with a version, by path; empty for a project of one file.
pub fn read_snapshot_files(path: &str, id: &str) -> Result<BTreeMap<String, String>, String> {
    let folder = history_dir(path)?.join(id);
    let mut found = Vec::new();
    collect_files(&folder, "", 0, &mut found);
    found
        .into_iter()
        .map(|file| {
            std::fs::read_to_string(folder.join(&file))
                .map(|text| (file.clone(), text))
                .map_err(|e| format!("reading {file} of snapshot {id}: {e}"))
        })
        .collect()
}

/// Where a kept version is on disk; its `path` is the shown one.
fn snapshot_file(history: &Path, snapshot: &Snapshot) -> PathBuf {
    history.join(format!("{}.js", snapshot.id))
}

/// Every kept version of a project, newest first.
pub fn snapshots(path: &str) -> Result<Vec<Snapshot>, String> {
    let dir = history_dir(path)?;
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut out: Vec<(u128, Snapshot)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file = entry.path();
            let id = file.file_name()?.to_str()?.strip_suffix(".js")?.to_string();
            let order = id.parse::<u128>().ok()?;
            let stamp = std::fs::read_to_string(dir.join(format!("{id}.{BY}"))).ok().and_then(|text| Stamp::read(&text));
            Some((order, Snapshot { id, path: tenant::shown(&file), stamp }))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out.into_iter().map(|(_, s)| s).collect())
}

/// One kept version's script.
pub fn read_snapshot(path: &str, id: &str) -> Result<String, String> {
    let found = snapshots(path)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| {
            format!("{path:?} has no snapshot {id:?}; list_snapshots gives the ids that exist")
        })?;
    std::fs::read_to_string(snapshot_file(&history_dir(path)?, &found))
        .map_err(|e| format!("reading {}: {e}", found.path))
}

pub fn preview(path: &str) -> Result<Vec<u8>, String> {
    let file = locate(path)?
        .in_bundle(PREVIEW)
        .filter(|file| file.is_file())
        .ok_or_else(|| format!("{path:?} has no preview image"))?;
    std::fs::read(&file).map_err(|e| format!("reading {}: {e}", tenant::shown(&file)))
}

/// Retitle a part without moving it.
///
/// A title and a path are different things and conflating them is why so many
/// tools make you choose between a readable name and a sane filename. The path
/// is what every API here takes; the title is what a person reads.
pub fn set_title(path: &str, title: &str) -> Result<(), String> {
    let located = locate(path)?;
    own(path, &located)?;
    let Some(file) = located.in_bundle(MANIFEST) else {
        return Err(format!(
            "{path:?} is a loose .js file, which has nowhere to keep a title. \
             Convert it to a project folder first."
        ));
    };
    let mut manifest = located.manifest();
    let title = title.trim();
    manifest.title = (!title.is_empty()).then(|| title.to_string());
    write_file_at(
        &file,
        &serde_json::to_string_pretty(&manifest).map_err(|e| format!("encoding {MANIFEST}: {e}"))?,
    )
}

/// Which bodies the window hides when it opens this part ([`Manifest::hidden`]).
pub fn set_hidden(path: &str, bodies: &[String]) -> Result<(), String> {
    let located = locate(path)?;
    own(path, &located)?;
    let Some(file) = located.in_bundle(MANIFEST) else {
        return Err(format!(
            "{path:?} is a loose .js file, which has nowhere to keep which bodies are hidden. \
             Convert it to a project folder first."
        ));
    };
    let mut manifest = located.manifest();
    manifest.hidden = bodies.to_vec();
    write_file_at(
        &file,
        &serde_json::to_string_pretty(&manifest).map_err(|e| format!("encoding {MANIFEST}: {e}"))?,
    )
}

/// An empty folder to put parts in.
pub fn create_folder(path: &str) -> Result<String, String> {
    let target = safe(path)?;
    if taken(path)? {
        return Err(format!("{path:?} already exists."));
    }
    create_dir(&target)?;
    Ok(tenant::shown(&target))
}

/// Move or rename a part or a folder.
///
/// One operation for both because on disk it is one operation, and because a
/// picker that can rename but not drag into a folder is half a picker.
pub fn rename(from: &str, to: &str) -> Result<String, String> {
    let source = match locate(from) {
        Ok(located) => {
            own(from, &located)?;
            located.root().to_path_buf()
        }
        // Not a part — a folder, then. `safe` has already refused anything that
        // is not a name, so this cannot reach outside the project directory.
        Err(_) => {
            let folder = safe(from)?;
            if !folder.is_dir() {
                return Err(format!("nothing at {from:?} to rename."));
            }
            folder
        }
    };
    if taken(to)? {
        return Err(format!("{to:?} already exists."));
    }

    let base = safe(to)?;
    // Keep whatever the source was: a bundle stays a bundle, a loose file stays
    // a `.js`, a folder stays a folder.
    let target = match source.extension().and_then(|e| e.to_str()) {
        Some(extension) => suffixed(&base, extension),
        None => base,
    };
    if let Some(parent) = target.parent() {
        create_dir(parent)?;
    }
    std::fs::rename(&source, &target).map_err(|e| {
        format!(
            "moving {} to {}: {e}",
            tenant::shown(&source),
            tenant::shown(&target)
        )
    })?;
    Ok(tenant::shown(&target))
}

/// Move a part or folder to `.trash`, where a person can get it back.
///
/// Not an unlink. These are the user's own files and the only thing standing
/// between one and a mis-click is a confirmation dialog they have already
/// learned to dismiss.
pub fn remove(path: &str) -> Result<String, String> {
    let source = match locate(path) {
        Ok(located) => {
            own(path, &located)?;
            located.root().to_path_buf()
        }
        Err(_) => {
            let folder = safe(path)?;
            if !folder.is_dir() {
                return Err(format!("nothing at {path:?} to remove."));
            }
            folder
        }
    };

    let trash = dir().join(TRASH);
    create_dir(&trash)?;
    let leaf = source
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "part".to_string());
    // Flatten the path into the name so two parts called `bracket` from
    // different folders do not collide, and so the trash stays one flat list.
    let flattened = path.replace('/', "·");
    let extension = source.extension().and_then(|e| e.to_str());

    let mut target = trash.join(&leaf);
    let mut nth = 1;
    while target.exists() {
        target = trash.join(match extension {
            Some(extension) => format!("{flattened}-{nth}.{extension}"),
            None => format!("{flattened}-{nth}"),
        });
        nth += 1;
    }
    std::fs::rename(&source, &target)
        .map_err(|e| format!("moving {} to the trash: {e}", tenant::shown(&source)))?;
    // A hosted trash entry expires counting from now, not from the part's last use.
    crate::storage::touch(&target);
    trash_history(path, &target);
    Ok(tenant::shown(&target))
}

/// The versions of a removed part go with it, beside it in the trash: left
/// behind, they would be the past of the next part given its name. Best effort,
/// since the part itself is already there.
fn trash_history(path: &str, removed: &Path) {
    let Ok(history) = history_dir(path) else { return };
    if !history.is_dir() {
        return;
    }
    let mut beside = removed.as_os_str().to_owned();
    beside.push(HISTORY);
    let beside = PathBuf::from(beside);
    match std::fs::rename(&history, &beside) {
        Ok(()) => crate::storage::touch(&beside),
        Err(e) => eprintln!("parcad: moving the versions of {path:?} to the trash: {e}"),
    }
}

/// Turn a loose `.js` into a project folder, keeping the script byte for byte.
pub fn convert(path: &str) -> Result<String, String> {
    let located = locate(path)?;
    own(path, &located)?;
    if located.bundle.is_some() {
        return Err(format!("{path:?} is already a project folder."));
    }
    let script = std::fs::read_to_string(&located.source)
        .map_err(|e| format!("reading {}: {e}", tenant::shown(&located.source)))?;

    let base = safe(path)?;
    let bundle = suffixed(&base, BUNDLE);
    create_dir(&bundle)?;
    write_file_at(&bundle.join(SOURCE), &script)?;
    write_file_at(&bundle.join(MANIFEST), &manifest_json(base_name(&base))?)?;
    write_file_at(&bundle.join(README), &seed_readme(base_name(&base), &script))?;
    // Only now: a failed write above must leave the original where it was.
    std::fs::remove_file(&located.source)
        .map_err(|e| format!("removing {}: {e}", tenant::shown(&located.source)))?;
    Ok(tenant::shown(&bundle))
}

fn base_name(base: &Path) -> &str {
    base.file_name().and_then(|n| n.to_str()).unwrap_or("part")
}

fn manifest_json(stem: &str) -> Result<String, String> {
    serde_json::to_string_pretty(&Manifest {
        title: Some(readable(stem)),
        ..Manifest::default()
    })
    .map_err(|e| format!("encoding {MANIFEST}: {e}"))
}

/// A README for a part nobody has measured yet: its title and whatever the
/// author already said in the script's opening comment.
///
/// The app rewrites this on save with measured dimensions. Guessing them here,
/// from source that has not been evaluated, is exactly the confident wrong
/// answer this codebase refuses.
fn seed_readme(stem: &str, script: &str) -> String {
    let comment: Vec<&str> = script
        .lines()
        .take_while(|line| line.trim_start().starts_with("//"))
        .map(|line| line.trim_start().trim_start_matches('/').trim())
        .collect();

    let mut out = format!("# {}\n\n", readable(stem));
    if !comment.is_empty() {
        out.push_str(&comment.join("\n"));
        out.push_str("\n\n");
    }
    out.push_str(&format!(
        "Built by parcad from `{SOURCE}`, which is the only authoritative file here. \
         Open it in the app, or read it with the `read_project` MCP tool.\n"
    ));
    out
}

fn create_dir(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| format!("creating {}: {e}", tenant::shown(path)))
}

fn write_file_at(path: &Path, contents: &str) -> Result<(), String> {
    crate::storage::room_for(path, contents.len() as u64)?;
    std::fs::write(path, contents).map_err(|e| format!("writing {}: {e}", tenant::shown(path)))
}

/// Resolve a project path to a location on disk, refusing anything that is not
/// a name.
///
/// The callers include an agent over MCP and a browser on a socket, so a path
/// must never be able to address a location outside the project folder.
/// Rejecting separators, dots and extensions outright is checkable in one
/// place; sanitising toward a valid name would be a guess about what the caller
/// meant, and a guess is what a traversal bug is made of.
fn safe(path: &str) -> Result<PathBuf, String> {
    let bad = |why: &str| {
        Err(format!(
            "{path:?} is not a project path ({why}). A path is one or more plain names \
             separated by '/', with no extension — \"bracket\", or \"Mounts/bracket\"."
        ))
    };

    if path.is_empty() {
        return bad("it is empty");
    }
    let mut resolved = dir();
    for part in path.split('/') {
        if let Some(why) = not_a_name(part) {
            return bad(why);
        }
        if part.ends_with(".js") || part.ends_with(&format!(".{BUNDLE}")) {
            return bad("it carries a file extension; names here do not");
        }
        resolved.push(part);
    }
    confined(resolved)
}

/// Why `segment` is not one plain name under a folder, or `None` when it is.
/// Every name a caller gives — each segment of a project path, an export's
/// file name — passes this; the extension rules differ and stay with the caller.
pub(crate) fn not_a_name(segment: &str) -> Option<&'static str> {
    if segment.is_empty() {
        return Some("it has an empty segment");
    }
    if segment.starts_with('.') {
        return Some("a segment starts with a dot");
    }
    if segment.contains(['/', '\\']) || segment.chars().any(|c| c.is_control() || c == ':') {
        return Some("a segment contains a character that is not part of a name");
    }
    // Belt and braces over the checks above: whatever the platform thinks a
    // path component is, one name must be exactly one of them.
    if Path::new(segment).components().count() != 1 {
        return Some("a segment is not a single name");
    }
    None
}

/// On a hosted root, refuse a path a link carries outside it: that root is one
/// account's folder among many, and a link is the one way a plain name could
/// reach another's. A local user's links are their own — people symlink their
/// parts folders. Applied to every name resolved and to the file or bundle
/// found under it, since the name alone never carries the suffix.
fn confined(path: PathBuf) -> Result<PathBuf, String> {
    let tenant = tenant::current();
    if tenant.mode == Mode::Hosted {
        tenant.confine(&path)?;
    }
    Ok(path)
}

// ------------------------------------------------------------------ seeding

/// Create the project folder and put the shipped parts in it, once each.
///
/// "Once" is recorded in `.seeded` rather than inferred from the folder's
/// contents, and that distinction is the whole function. A user who deletes a
/// seeded part must not find it restored on the next launch — that would make
/// the folder the application's rather than theirs. Neither must one who
/// *moved* it into a folder of their own, which is what a check for "is
/// something at this path" would have missed: the part is still there, one
/// directory down, and re-seeding it puts a stale second copy beside it.
pub fn seed() -> std::io::Result<()> {
    seed_bundled(None)
}

/// [`seed`], for an app that knows where its packager put its resources: the
/// seed parts are `examples` inside that folder, which is somewhere else on
/// each platform.
pub fn seed_bundled(resources: Option<PathBuf>) -> std::io::Result<()> {
    if tenant::current().mode == Mode::Hosted {
        return prepare().map(|_| ());
    }
    let Some(source) = seed_dir(resources) else {
        // Not fatal. An install with no seed parts is an empty folder, which is
        // a usable state; failing to launch over it would not be.
        let dir = prepare()?;
        eprintln!(
            "parcad: no seed parts found; {} starts empty. \
             Set PARCAD_SEED_DIR to a folder of .js parts to change that.",
            dir.display()
        );
        return Ok(());
    };
    seed_from(&source)
}

/// [`seed`] from one folder of `.js` parts, named rather than looked for: a
/// browser tab's, which the page wrote where only it knows. A hosted
/// account gets its folder and no copies: the parts it ships are listed
/// beside the account's own, read-only, from the one folder on the server.
pub fn seed_from(source: &Path) -> std::io::Result<()> {
    let dir = prepare()?;
    if tenant::current().mode == Mode::Hosted {
        return Ok(());
    }
    let record = dir.join(SEEDED);
    let mut seeded: Vec<String> = std::fs::read_to_string(&record)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();

    for (name, path) in seed_parts(source)? {
        if seeded.contains(&name) {
            continue;
        }
        // Either form counts as present. A user who converted a seeded part to
        // a bundle, or the reverse, has not deleted it. Recording it as seeded
        // matters as much as skipping it: an upgrade over a folder full of
        // parts from before this record existed must adopt them, or the first
        // one the user deletes comes back.
        if taken(&name).unwrap_or(true) {
            seeded.push(name);
            continue;
        }
        let script = std::fs::read_to_string(&path)?;
        let leaf = name.rsplit('/').next().unwrap_or(&name).to_string();
        let bundle = dir.join(format!("{name}.{BUNDLE}"));
        std::fs::create_dir_all(&bundle)?;
        std::fs::write(bundle.join(SOURCE), &script)?;
        if let Ok(manifest) = manifest_json(&leaf) {
            std::fs::write(bundle.join(MANIFEST), manifest)?;
        }
        std::fs::write(bundle.join(README), seed_readme(&leaf, &script))?;
        seeded.push(name);
    }
    // Written last and whole: a crash midway leaves a record of nothing, and
    // seeding again is harmless, while a record of parts that were not written
    // would lose them permanently.
    std::fs::write(&record, seeded.join("\n"))?;
    Ok(())
}

/// The project folder, created, with what belongs beside the parts.
fn prepare() -> std::io::Result<PathBuf> {
    let tenant = tenant::current();
    std::fs::create_dir_all(&tenant.root)?;

    // The declarations somebody else's editor reads, beside the parts it will
    // open; nobody opens an editor on a server. Not fatal: a folder without
    // them holds parts that still open, just without a signature under the
    // pointer.
    #[cfg(not(target_arch = "wasm32"))]
    if tenant.mode == Mode::Local {
        if let Err(e) = crate::editor_types::ensure(&tenant.root) {
            eprintln!("parcad: {e}");
        }
    }
    Ok(tenant.root.clone())
}

/// Every `.js` part under the seed folder, as `(name, path)` where `name` is the
/// path relative to the seed root without its extension — `"bracket"` at the
/// top, `"fusion360/retainer-v1"` one level down.
///
/// It descends because the seed folder has structure: `examples/fusion360`
/// holds recreations of real Fusion 360 documents, and they should arrive as a
/// folder in the project list rather than being mixed in with the shipped parts
/// or left out of the application altogether.
///
/// That relative name is also the `.seeded` key, so two parts with the same leaf
/// in different folders do not collide. Names written before this walk existed
/// were bare stems, which is what a top-level part still produces.
fn seed_parts(root: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    walk_seed(root, root, 0, &mut found)?;
    // Deterministic, so seeding twice records the same order and a diff of
    // `.seeded` is readable.
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

fn walk_seed(
    root: &Path,
    dir: &Path,
    depth: usize,
    found: &mut Vec<(String, PathBuf)>,
) -> std::io::Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            walk_seed(root, &path, depth + 1, found)?;
            continue;
        }
        if path.extension().is_none_or(|e| e != "js") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let Some(name) = rel.with_extension("").to_str().map(str::to_string) else {
            continue;
        };
        // Always `/`, because this string is a project path and the rest of this
        // module builds those with `/` regardless of platform.
        found.push((name.replace('\\', "/"), path));
    }
    Ok(())
}

/// Where the shipped parts are read from at first run.
///
/// Four places, in order, because the same code runs from four situations: an
/// explicit override, an app that was told where its resources are, a binary
/// inside a macOS bundle, and a developer's checkout. The last is a
/// compile-time path and is meaningless on another machine, which is exactly
/// why it is last.
fn seed_dir(resources: Option<PathBuf>) -> Option<PathBuf> {
    let candidates = [
        std::env::var_os("PARCAD_SEED_DIR").map(PathBuf::from),
        resources.map(|dir| dir.join("examples")),
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("../Resources/examples"))),
        Some(PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples"
        ))),
    ];
    candidates.into_iter().flatten().find(|path| path.is_dir())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Every test here works in a folder of its own, as a tenant of its own:
    /// nothing is shared across the process, so nothing is locked.
    pub(crate) fn scoped<T>(work: impl FnOnce(&Path) -> T) -> T {
        let root = tenant::tests::fresh_root("projects");
        let out = tenant::scope(tenant::tests::local_at(&root), || work(&root));
        let _ = std::fs::remove_dir_all(&root);
        out
    }

    /// A folder of seed parts, laid out as a packager's `<resources>/examples`
    /// and kept beside `root` so the seed parts are not listed as projects.
    fn seed_folder(root: &Path, parts: &[(&str, &str)]) -> PathBuf {
        let examples = root
            .with_file_name(format!("{}-resources", root.file_name().unwrap().to_string_lossy()))
            .join("examples");
        for (name, script) in parts {
            let file = examples.join(format!("{name}.js"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, script).unwrap();
        }
        examples
    }

    /// Hidden bodies live in the folder, survive a retitle and a rename, and a
    /// loose script, with no folder, is told so.
    #[test]
    fn hidden_bodies_travel_with_the_folder() {
        scoped(|root| {
            write("box", "return { base: box(1,1,1), lid: box(1,1,1) };").unwrap();
            set_hidden("box", &["lid".to_string()]).unwrap();
            set_title("box", "Lidded box").unwrap();
            rename("box", "kept").unwrap();
            let manifest = std::fs::read_to_string(root.join("kept.parcad/parcad.json")).unwrap();
            assert!(manifest.contains("\"lid\""), "{manifest}");
            assert_eq!(describe("kept", "kept").unwrap().hidden, vec!["lid"]);
            set_hidden("kept", &[]).unwrap();
            assert!(describe("kept", "kept").unwrap().hidden.is_empty());

            std::fs::write(root.join("loose.js"), "return box(1,1,1);").unwrap();
            let refused = set_hidden("loose", &["a".to_string()]).unwrap_err();
            assert!(refused.contains("Convert it to a project folder"), "{refused}");
        });
    }

    /// The whole point of the seam: one name, two accounts, two files.
    #[test]
    fn two_tenants_keep_the_same_name_in_two_roots() {
        let tenants = tenant::tests::fresh_root("tenants");
        let a = tenant::tests::hosted_at("a", &tenants);
        let b = tenant::tests::hosted_at("b", &tenants);
        tenant::scope(a.clone(), || write("bracket", "return box(1,1,1);")).unwrap();
        tenant::scope(b.clone(), || write("bracket", "return box(2,2,2);")).unwrap();

        assert_eq!(tenant::scope(a.clone(), || read("bracket")).unwrap(), "return box(1,1,1);");
        assert_eq!(tenant::scope(b.clone(), || read("bracket")).unwrap(), "return box(2,2,2);");
        assert!(tenants.join("a/bracket.parcad/part.js").is_file());
        assert!(tenants.join("b/bracket.parcad/part.js").is_file());
        assert_eq!(tenant::scope(a, list).unwrap(), vec!["bracket"]);
        assert_eq!(tenant::scope(b, dir), tenants.join("b"));
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// A link inside a hosted root that points outside it is refused with the
    /// link named, and not listed; the same folder read as a local user's
    /// follows it, since people symlink their parts folders.
    #[cfg(unix)]
    #[test]
    fn a_link_out_of_a_hosted_root_is_refused_and_a_local_one_followed() {
        let tenants = tenant::tests::fresh_root("tenants");
        let a = tenant::tests::hosted_at("a", &tenants);
        let b = tenant::tests::hosted_at("b", &tenants);
        tenant::scope(b, || write("bracket", "return box(2,2,2);")).unwrap();
        std::os::unix::fs::symlink("../b/bracket.parcad", tenants.join("a/leak.parcad")).unwrap();
        std::os::unix::fs::symlink("../b", tenants.join("a/Mounts")).unwrap();

        let refused = tenant::scope(a.clone(), || read("leak")).unwrap_err();
        assert!(refused.contains("leak.parcad is a link to"), "{refused}");
        assert!(refused.contains("outside this account's folder"), "{refused}");
        assert!(refused.contains("operator"), "the refusal names the fix: {refused}");
        assert!(tenant::scope(a.clone(), list).unwrap().is_empty(), "nor is the link listed");
        let refused = tenant::scope(a, || write("Mounts/plate", "return box(1,1,1);")).unwrap_err();
        assert!(refused.contains("Mounts is a link to"), "a folder about to be written into is judged too: {refused}");
        assert!(!tenants.join("b/plate.parcad").exists(), "nothing landed in the other account");

        let local = tenant::tests::local_at(&tenants.join("a"));
        assert_eq!(tenant::scope(local.clone(), || read("leak")).unwrap(), "return box(2,2,2);");
        assert_eq!(tenant::scope(local, list).unwrap(), vec!["Mounts/bracket", "leak"]);
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// Nobody opens an editor on a server, and nothing is copied into a
    /// hosted account: its folder is made with neither declarations nor
    /// seeded parts, and the parts the server ships are listed from the one
    /// folder they are in.
    #[test]
    fn a_hosted_root_gets_no_copies_and_no_editor_declarations() {
        let tenants = tenant::tests::fresh_root("tenants");
        let examples = seed_folder(&tenants.join("shipped"), &[("bracket", "return box(1,1,1);")]);
        let a = tenant::tests::hosted_shipping("a", &tenants, crate::limits::Limits::hosted(), None, Some(examples.clone()));
        tenant::scope(a, || {
            seed_from(&examples).expect("the seed");
            assert_eq!(list().unwrap(), vec!["bracket"], "listed from the shipped folder");
        });
        assert!(!tenants.join("a/bracket.parcad").exists(), "and not copied");
        assert!(!tenants.join("a/.seeded").exists());
        assert!(!tenants.join("a/jsconfig.json").exists());
        assert!(!tenants.join("a/.types").exists());

        scoped(|root| {
            seed_from(&examples).expect("the seed");
            assert!(root.join("jsconfig.json").is_file(), "a local folder gets them");
            assert!(root.join("bracket.parcad/part.js").is_file(), "and its own copy of each part");
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// A shipped part reads, builds and imports like the account's own, is
    /// listed as shipped with no expiry, and cannot be moved or removed; a
    /// save under its name makes the account a copy that is listed in its
    /// place, expires, and leaves the shipped one as it was.
    #[test]
    fn a_shipped_part_is_read_only_until_a_save_makes_it_a_copy_of_ones_own() {
        let tenants = tenant::tests::fresh_root("tenants");
        let shipped = seed_folder(
            &tenants.join("shipped"),
            &[("bracket", "return box(1,1,1);"), ("templates/standoff", "return cylinder(3, 6);")],
        );
        let a = tenant::tests::hosted_shipping("a", &tenants, crate::limits::Limits::hosted(), None, Some(shipped.clone()));
        tenant::scope(a.clone(), || {
            assert_eq!(read("templates/standoff").unwrap(), "return cylinder(3, 6);");
            assert_eq!(list().unwrap(), vec!["bracket", "templates/standoff"]);
            let listed = kept().unwrap().expect("a hosted account");
            assert_eq!(listed.shipped, vec!["bracket", "templates/standoff"]);
            assert!(listed.expires.is_empty(), "a shipped part never expires");
            for refused in [remove("bracket"), rename("bracket", "mine"), convert("bracket"), set_title("bracket", "x").map(|_| String::new())] {
                let refused = refused.unwrap_err();
                assert!(refused.contains("\"bracket\" is a part this server ships: it is read-only"), "{refused}");
                assert!(refused.contains("save_project or edit_part it"), "the refusal names what changes it: {refused}");
            }
            assert!(create("bracket", "x").unwrap_err().contains("already exists"), "a new part may not shadow one by accident");

            snapshot("bracket", By::Model).unwrap().expect("the shipped text is kept as the first version");
            write("bracket", "return box(2,2,2);").unwrap();
            assert_eq!(read("bracket").unwrap(), "return box(2,2,2);");
            let listed = kept().unwrap().unwrap();
            assert_eq!(listed.shipped, vec!["templates/standoff"]);
            assert_eq!(listed.expires.len(), 1);
            assert_eq!(listed.expires[0].0, "bracket");
            assert_eq!(listed.expires[0].1, crate::limits::date_of(crate::limits::unix_now() + 30 * 86_400));
            assert_eq!(snapshots("bracket").unwrap().len(), 1);
            remove("bracket").expect("one's own copy can go");
            assert_eq!(read("bracket").unwrap(), "return box(1,1,1);", "and the shipped part shows through again");
        });
        assert_eq!(std::fs::read_to_string(shipped.join("bracket.js")).unwrap(), "return box(1,1,1);", "the shipped file is untouched");
        let local = tenant::tests::local_at(&tenants.join("b"));
        tenant::scope(local, || {
            assert!(read("bracket").is_err(), "a local user is shipped nothing beside their folder");
            assert_eq!(kept().unwrap(), None);
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// A save the account has no room for is refused before anything is
    /// written, naming the fix.
    #[test]
    fn a_save_over_the_quota_writes_nothing() {
        let tenants = tenant::tests::fresh_root("tenants");
        let mut limits = crate::limits::Limits::hosted();
        limits.storage_bytes = Some(1024);
        let a = tenant::tests::hosted_with("a", &tenants, limits, None);
        tenant::scope(a.clone(), || {
            write("small", "return box(1,1,1);").unwrap();
            let refused = write("large", &"x".repeat(2048)).unwrap_err();
            assert!(refused.starts_with("Not saved: this account's parts already hold"), "{refused}");
            assert!(!a.root.join("large.parcad").exists(), "nothing was made for it");
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// Versions and removed parts are kept under the account's own root, so
    /// another account lists neither.
    #[test]
    fn history_and_trash_stay_with_their_account() {
        let tenants = tenant::tests::fresh_root("tenants");
        let a = tenant::tests::hosted_at("a", &tenants);
        let b = tenant::tests::hosted_at("b", &tenants);
        tenant::scope(a, || {
            write("bracket", "return box(1,1,1);").unwrap();
            snapshot("bracket", By::Model).unwrap().expect("a version to keep");
            write("bracket", "return box(2,2,2);").unwrap();
            assert_eq!(snapshots("bracket").unwrap().len(), 1);
            remove("bracket").unwrap();
        });
        tenant::scope(b, || {
            assert!(snapshots("bracket").unwrap().is_empty(), "another account's versions");
            assert!(list().unwrap().is_empty());
        });
        assert!(tenants.join("a/.trash/bracket.parcad.history").is_dir(), "its versions go with it");
        assert!(!tenants.join("a/.history/bracket").exists(), "and are not the next bracket's");
        assert!(tenants.join("a/.trash/bracket.parcad/part.js").is_file());
        assert!(!tenants.join("b/.history").exists());
        assert!(!tenants.join("b/.trash").exists());
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// The bug this replaced: the desktop wrote to the relative path
    /// `"part.stl"`, which a bundled `.app` resolved against whatever working
    /// directory macOS had handed it. Both forms of project must resolve to an
    /// absolute path beside the source, named after the part.
    #[test]
    fn an_export_lands_beside_the_part_it_came_from() {
        scoped(|root| {
            create("Mounts/bracket", "return box(1,1,1);").unwrap();
            std::fs::write(root.join("flange.js"), "return box(1,1,1);").unwrap();

            assert_eq!(
                export_path("Mounts/bracket", None, "stl").unwrap(),
                root.join("Mounts/bracket.parcad/bracket.stl"),
                "a bundle keeps its export inside itself, where tree() never looks",
            );
            // A loose script has no folder of its own; the export goes beside it
            // rather than conjuring a bundle the user did not ask for.
            assert_eq!(
                export_path("flange", None, "step").unwrap(),
                root.join("flange.step"),
            );
            assert!(
                export_path("nothing-here", None, "stl").is_err(),
                "an export must not invent a destination for a part that is not there",
            );
        });
    }

    #[test]
    fn a_path_cannot_address_a_location() {
        for path in [
            "../secrets",
            "..",
            "",
            "/etc/passwd",
            "a\\b",
            "a/../b",
            "a//b",
            ".hidden",
            "bracket.js",
            "bracket.parcad",
            "Mounts/../../etc",
        ] {
            let error = safe(path).expect_err(&format!("{path:?} was accepted"));
            assert!(error.contains("is not a project path"), "{error}");
        }
    }

    #[test]
    fn a_nested_name_stays_under_the_project_folder() {
        scoped(|root| {
            let path = safe("Mounts/bracket").expect("a plain nested name is fine");
            assert_eq!(path, root.join("Mounts").join("bracket"));
        })
    }

    #[test]
    fn a_new_project_is_a_bundle_and_reads_back() {
        scoped(|root| {
            write("Mounts/bracket", "// hi\nreturn box(1,1,1);").expect("a new project");
            assert!(root.join("Mounts/bracket.parcad/part.js").is_file());
            assert!(root.join("Mounts/bracket.parcad/parcad.json").is_file());
            assert_eq!(read("Mounts/bracket").unwrap(), "// hi\nreturn box(1,1,1);");
            assert_eq!(list().unwrap(), vec!["Mounts/bracket".to_string()]);
        })
    }

    #[test]
    fn a_loose_script_is_a_project_too_and_saving_keeps_it_loose() {
        scoped(|root| {
            std::fs::write(root.join("flange.js"), "return box(1,1,1);").unwrap();
            assert_eq!(list().unwrap(), vec!["flange".to_string()]);
            write("flange", "return box(2,2,2);").expect("saving over a loose part");
            assert!(root.join("flange.js").is_file(), "it must stay loose");
            assert!(!root.join("flange.parcad").exists());
            assert_eq!(read("flange").unwrap(), "return box(2,2,2);");
        })
    }

    #[test]
    fn converting_keeps_the_script_and_removes_the_loose_file() {
        scoped(|root| {
            std::fs::write(root.join("vee.js"), "// A vee block.\nreturn box(1,1,1);").unwrap();
            convert("vee").expect("a conversion");
            assert!(!root.join("vee.js").exists());
            assert_eq!(read("vee").unwrap(), "// A vee block.\nreturn box(1,1,1);");
            let readme = std::fs::read_to_string(root.join("vee.parcad/README.md")).unwrap();
            assert!(readme.contains("A vee block."), "{readme}");
        })
    }

    #[test]
    fn creating_refuses_to_overwrite_and_saving_does_not() {
        scoped(|_| {
            create("knob", "return box(1,1,1);").expect("a new part");
            let error = create("knob", "return box(2,2,2);").expect_err("the second create");
            assert!(error.contains("already exists"), "{error}");
            assert_eq!(read("knob").unwrap(), "return box(1,1,1);");
            write("knob", "return box(2,2,2);").expect("a save");
            assert_eq!(read("knob").unwrap(), "return box(2,2,2);");
        })
    }

    #[test]
    fn removing_moves_to_the_trash_rather_than_unlinking() {
        scoped(|root| {
            write("Mounts/bracket", "return box(1,1,1);").unwrap();
            remove("Mounts/bracket").expect("a removal");
            assert!(list().unwrap().is_empty());
            let trashed = root.join(".trash/bracket.parcad/part.js");
            assert!(trashed.is_file(), "the script must still be recoverable");
        })
    }

    #[test]
    fn renaming_moves_between_folders_and_refuses_a_collision() {
        scoped(|root| {
            write("bracket", "return box(1,1,1);").unwrap();
            write("Mounts/plate", "return box(2,2,2);").unwrap();
            rename("bracket", "Mounts/bracket").expect("a move into a folder");
            assert!(root.join("Mounts/bracket.parcad/part.js").is_file());
            let error = rename("Mounts/bracket", "Mounts/plate").expect_err("a collision");
            assert!(error.contains("already exists"), "{error}");
        })
    }

    #[test]
    fn the_tree_puts_folders_first_and_reports_a_title() {
        scoped(|_| {
            write("pipe-tee", "return box(1,1,1);").unwrap();
            create_folder("Mounts").expect("a folder");
            let tree = tree().unwrap();
            assert!(matches!(tree[0], Entry::Folder { .. }), "{tree:?}");
            let Entry::Part(part) = &tree[1] else {
                panic!("{tree:?}")
            };
            assert_eq!(part.title, "pipe tee");
            assert!(part.bundle);
            assert_eq!(part.thumbnail, None);
        })
    }

    /// The regression that motivated `.seeded`: a part moved into a folder of
    /// the user's own came back at the root on the next launch.
    #[test]
    fn seeding_does_not_restore_a_part_the_user_moved_or_deleted() {
        scoped(|root| {
            let examples = seed_folder(
                root,
                &[("bracket", "// A bracket.\nreturn box(1,1,1);"), ("flange", "return box(1,1,1);")],
            );
            seed_from(&examples).expect("the first seed");
            assert_eq!(list().unwrap(), vec!["bracket", "flange"]);

            create_folder("Mounts").unwrap();
            rename("bracket", "Mounts/bracket").unwrap();
            remove("flange").unwrap();

            seed_from(&examples).expect("the second seed");
            // And once more, to cover a folder that predates the record: the
            // first run adopts what is already there rather than reseeding it.
            seed_from(&examples).expect("the third seed");
            assert_eq!(
                list().unwrap(),
                vec!["Mounts/bracket"],
                "a moved part must not be restored, and a deleted one must stay gone"
            );
            let _ = std::fs::remove_dir_all(examples.parent().unwrap());
        })
    }

    /// Linux and Windows install an app's resources away from the macOS
    /// `../Resources` beside the binary, and their first launch seeded nothing.
    #[test]
    fn an_app_seeds_from_the_resource_folder_its_packager_names() {
        scoped(|root| {
            let examples = seed_folder(root, &[("bracket", "return box(1,1,1);")]);
            let resources = examples.parent().unwrap().to_path_buf();
            seed_bundled(Some(resources.clone())).expect("the seed");
            assert_eq!(list().unwrap(), vec!["bracket"]);
            let _ = std::fs::remove_dir_all(&resources);
        })
    }

    /// The seed folder has structure — `examples/fusion360` holds recreations of
    /// real Fusion 360 documents — and it has to survive into the project list
    /// as a folder. Two parts sharing a leaf name across folders must also not
    /// collide, which is why `.seeded` keys on the relative path.
    #[test]
    fn seeding_keeps_the_seed_folders_structure() {
        scoped(|root| {
            // The same leaf as a top-level part, to prove the record is keyed
            // on the whole path and not the stem.
            let examples = seed_folder(
                root,
                &[
                    ("bracket", "return box(1,1,1);"),
                    ("fusion360/retainer", "// Retainer.\nreturn box(2,2,2);"),
                    ("fusion360/bracket", "return box(3,3,3);"),
                ],
            );
            seed_from(&examples).expect("the first seed");
            assert_eq!(
                list().unwrap(),
                vec!["bracket", "fusion360/bracket", "fusion360/retainer"],
                "a seed subfolder becomes a project folder, and leaf names may repeat in it"
            );

            // The guarantee that motivated `.seeded` has to hold one level down
            // too: a target the user deletes must stay deleted.
            remove("fusion360/retainer").unwrap();
            seed_from(&examples).expect("the second seed");
            assert_eq!(
                list().unwrap(),
                vec!["bracket", "fusion360/bracket"],
                "a deleted part inside a seeded folder must not come back"
            );
            let _ = std::fs::remove_dir_all(examples.parent().unwrap());
        })
    }

    #[test]
    fn a_preview_is_written_into_the_bundle_and_read_back_with_what_it_shows() {
        scoped(|_| {
            write("knob", "return box(1,1,1);").unwrap();
            let source = crate::service::script_sha256("return box(1,1,1);");
            write_preview("knob", &crate::png_text::pixel(), &source, 3).unwrap();
            assert!(preview("knob").unwrap().starts_with(b"\x89PNG"));
            let Entry::Part(part) = &tree().unwrap()[0] else {
                panic!()
            };
            assert_eq!(part.source, source);
            assert_eq!(
                part.thumbnail,
                Some(Drawn {
                    source: Some(source.clone()),
                    look: Some(3)
                })
            );

            write("knob", "return box(2,2,2);").unwrap();
            let Entry::Part(part) = &tree().unwrap()[0] else {
                panic!()
            };
            assert_ne!(part.thumbnail.as_ref().unwrap().source.as_ref(), Some(&part.source), "an edit leaves it stale");
        })
    }

    #[test]
    fn a_preview_of_an_older_script_is_refused() {
        scoped(|_| {
            write("knob", "return box(2,2,2);").unwrap();
            let drawn_from = crate::service::script_sha256("return box(1,1,1);");
            let refused = write_preview("knob", &crate::png_text::pixel(), &drawn_from, 1).unwrap_err();
            assert!(refused.contains("changed since"), "{refused}");
            assert!(preview("knob").is_err(), "nothing was written");
        })
    }

    #[test]
    fn a_preview_from_before_keys_reads_as_drawn_from_nothing() {
        scoped(|root| {
            write("knob", "return box(1,1,1);").unwrap();
            std::fs::write(root.join("knob.parcad").join(PREVIEW), crate::png_text::pixel()).unwrap();
            let Entry::Part(part) = &tree().unwrap()[0] else {
                panic!()
            };
            assert_eq!(part.thumbnail, Some(Drawn::default()));
        })
    }

    #[test]
    fn a_loose_part_swallows_a_preview_rather_than_failing() {
        scoped(|root| {
            std::fs::write(root.join("flange.js"), "return box(1,1,1);").unwrap();
            let source = crate::service::script_sha256("return box(1,1,1);");
            write_preview("flange", &crate::png_text::pixel(), &source, 1).expect("a loose part has nowhere to put it");
            write_readme("flange", "# flange").expect("nor a readme");
            assert!(preview("flange").is_err());
        })
    }

    #[test]
    fn a_save_keeps_the_version_it_replaces_once() {
        scoped(|_| {
            write("knob", "return box(1,1,1);").unwrap();
            let first = snapshot("knob", By::Model).unwrap().expect("there was a script to keep");
            write("knob", "return box(2,2,2);").unwrap();
            let second = snapshot("knob", By::Model).unwrap();
            assert_eq!(snapshot("knob", By::Model).unwrap(), second, "unchanged text is not kept twice");
            let kept = snapshots("knob").unwrap();
            assert_eq!(kept.len(), 2);
            assert_eq!(read_snapshot("knob", &kept[1].id).unwrap(), "return box(1,1,1);");
            assert_eq!(kept[1].path, first);
            assert!(list().unwrap().iter().all(|p| !p.contains("history")), "history stays out of the picker");
        })
    }

    #[test]
    fn a_project_that_does_not_exist_has_nothing_to_keep() {
        scoped(|_| {
            assert_eq!(snapshot("new-part", By::Model).unwrap(), None);
            assert!(snapshots("new-part").unwrap().is_empty());
        })
    }

    /// A project's other files are listed beside part.js, kept in its
    /// snapshots, counted in its digest, and removed into the trash.
    #[test]
    fn a_project_in_several_files_is_listed_snapshotted_digested_and_trashed() {
        scoped(|root| {
            create("plate", "import { W } from \"./lib.js\";\nreturn box(W, 1, 1);").unwrap();
            let alone = digest("plate").unwrap();
            assert_eq!(alone, crate::service::script_sha256(&read("plate").unwrap()), "one file keeps its script's digest");
            write_file("plate", "lib.js", "export const W = 40;\n").unwrap();
            write_file("plate", "bodies/key.js", "export const K = 1;\n").unwrap();
            let listed: Vec<String> = files("plate").unwrap().into_iter().map(|f| f.file).collect();
            assert_eq!(listed, ["part.js", "bodies/key.js", "lib.js"]);
            assert_ne!(digest("plate").unwrap(), alone, "a module counts in the digest");
            // The window computes the same digest (`projectSourceOf`), held to this value in projects-digest.test.ts.
            let files = BTreeMap::from([("lib.js".to_string(), "export const W = 40;\n".to_string())]);
            assert_eq!(crate::service::project_sha256("import { W } from \"./lib.js\";\nreturn box(W, 1, 1);", &files), "fb88cc94a0ab");
            assert!(read_file("plate", "lbi.js").unwrap_err().contains("there is no lbi.js in plate; its files are bodies/key.js, lib.js"));
            assert!(write_file("plate", "../out.js", "x").is_err());
            assert!(write_file("plate", ".hidden.js", "x").is_err());

            snapshot("plate", By::Model).unwrap();
            let kept = snapshots("plate").unwrap();
            assert_eq!(read_snapshot_files("plate", &kept[0].id).unwrap().into_keys().collect::<Vec<_>>(), ["bodies/key.js", "lib.js"]);
            write_file("plate", "lib.js", "export const W = 50;\n").unwrap();
            assert_eq!(read_snapshot_files("plate", &kept[0].id).unwrap()["lib.js"], "export const W = 40;\n");

            let trashed = remove_file("plate", "lib.js").unwrap();
            assert!(trashed.contains(".trash"), "{trashed}");
            assert!(!root.join("plate.parcad/lib.js").exists());
            assert!(remove_file("plate", "part.js").is_err(), "part.js is the project");
            assert!(write_file("loose", "lib.js", "x").is_err(), "no project, no file beside it");
        })
    }
}
