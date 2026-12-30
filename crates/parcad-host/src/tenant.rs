//! Whose parts a request touches.
//!
//! A tenant is an id and a root folder. The desktop, the CLI, `parcad mcp`
//! and a browser tab have one, `local`: the parts folder and the export folder
//! as they have always been. A hosted `parcad serve` has one per account,
//! rooted at `<tenants dir>/<id>`, and a request's tenant is the one the host
//! that authenticated it attached to the request: [`Accounts`] turns the
//! request's bearer token into it, from a file of token hashes — or, on the
//! export route alone, a signed link's query (`signing.rs`) — and makes the
//! account's folder on its first request.
//!
//! The tenant is ambient. [`current`] answers from the request's task, or from
//! the thread a `blocking()` helper re-entered it on, and nothing in `service`,
//! `projects` or `session` takes it as an argument: `projects::dir()` is the
//! root, every path in that module is joined onto it, and so bundles,
//! `.history`, `.trash` and `.seeded` are per tenant by construction. The
//! live session and the two host caches are keyed by the id.
//!
//! One rule a contributor has to know: a task-local does not cross
//! `spawn_blocking`. Capture [`current`] before spawning and re-enter it with
//! [`scope`] inside, as the two `blocking()` helpers do. In a hosted process a
//! request that reaches the service outside either scope panics rather than
//! falling through to `local`, which would put one account's files in the
//! operator's own folder.

mod id;

pub use id::TenantId;

use crate::signing::{LinkQuery, Links};
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Whether this tenant is the machine's own user or one account of many on a
/// server. Everything hosted mode refuses asks this, at the capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Local,
    Hosted,
}

pub use crate::limits::Limits;

/// Where a hosted server is reached from outside: `https://cad.example.com`
/// behind a TLS front, or `http://127.0.0.1:4398` for a host under test. A
/// reply's `url` starts with it; rmcp's host allow-list takes the authority alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicHost {
    scheme: &'static str,
    authority: http::uri::Authority,
}

impl PublicHost {
    /// `--public-host`'s value: a host with an optional port, under `https://`
    /// unless `http://` is written. Another scheme, a path, a query, a trailing
    /// slash or a user name is refused naming the accepted forms.
    pub fn parse(text: &str) -> Result<PublicHost, String> {
        let (scheme, rest) = match text.split_once("://") {
            None => ("https", text),
            Some((scheme, rest)) => match scheme.to_ascii_lowercase().as_str() {
                "https" => ("https", rest),
                "http" => ("http", rest),
                other => return Err(not_a_public_host(text, &format!("{other}:// is neither https:// nor http://"))),
            },
        };
        let authority = match rest.parse::<http::uri::Authority>() {
            Ok(authority) => authority,
            Err(_) if rest.is_empty() => return Err(not_a_public_host(text, "it names no host")),
            Err(_) if rest.ends_with('/') => return Err(not_a_public_host(text, "it ends in a slash")),
            Err(_) if rest.contains('/') => return Err(not_a_public_host(text, "it carries a path")),
            Err(_) if rest.contains('?') => return Err(not_a_public_host(text, "it carries a query")),
            Err(e) => return Err(not_a_public_host(text, &e.to_string())),
        };
        let port = authority.port_u16().map_or_else(String::new, |port| format!(":{port}"));
        if authority.port_u16() == Some(0) || format!("{}{port}", authority.host()) != authority.as_str() {
            return Err(not_a_public_host(text, "only a host and a port from 1 to 65535 may follow the scheme"));
        }
        Ok(PublicHost { scheme, authority })
    }

    /// The host and port alone, as a `Host` header carries them.
    pub fn authority(&self) -> &str {
        self.authority.as_str()
    }
}

impl std::fmt::Display for PublicHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}://{}", self.scheme, self.authority)
    }
}

fn not_a_public_host(text: &str, why: &str) -> String {
    format!(
        "{text:?} is not a public host: {why}. Give the host clients reach the server by, with its port \
         if it has one, under https:// unless http:// is written — cad.example.com, \
         https://cad.example.com or http://127.0.0.1:4398 — with no path, query or trailing slash"
    )
}

#[derive(Debug)]
pub struct Tenant {
    pub id: TenantId,
    /// The parts folder: what `projects::dir()` answers.
    pub root: PathBuf,
    /// Where `export_part` and the renders land.
    pub exports: PathBuf,
    pub mode: Mode,
    pub limits: Limits,
    /// On a hosted server, where it is reached from outside and how a reply's
    /// `url` is signed; a local user has the files and needs no URL.
    pub links: Option<Arc<Links>>,
    /// Where its parts can be shared by a public link, on a server that has
    /// such pages (`shared.rs`).
    pub shares: Option<Arc<crate::shared::Shares>>,
    /// What this account has in progress and has spent (`limits.rs`).
    pub account: crate::limits::Account,
    /// The server's builds in flight, shared by every account on it.
    pub server: Option<Arc<crate::limits::Gate>>,
    /// The parts a hosted server ships, read-only and listed beside the
    /// account's own instead of copied into its folder (`projects.rs`).
    pub shipped: Option<PathBuf>,
    /// The server's daily totals, shared by every account but the service
    /// ones (`service_accounts.rs`), which have none.
    pub stats: Option<Arc<crate::stats::Stats>>,
    /// The person whose account this is, on a server that follows how people
    /// get on (`people.rs`).
    pub person: Option<crate::people::Person>,
    /// The storage that keeps the account, on a server that has one (`bucket.rs`).
    pub bucket: Option<Arc<crate::bucket::Bucket>>,
    /// Where a part made before signing in waits for its account, on a
    /// server that has guests (`guests.rs`).
    pub guests: Option<PathBuf>,
}

/// What a hosted server holds every account to, set once when it starts.
#[derive(Debug, Clone)]
pub struct Policy {
    pub limits: Limits,
    /// The server's cap on builds in flight, `--builds N`.
    pub server: Arc<crate::limits::Gate>,
    pub spare: crate::spare::Spare,
    /// The shipped parts, `PARCAD_SEED_DIR` or where the binary finds them.
    pub shipped: Option<PathBuf>,
    /// Where the daily totals go, `--stats-dir DIR`; none counted without it.
    pub stats: Option<Arc<crate::stats::Stats>>,
    /// What becomes of the people who sign up, kept in the same folder.
    pub people: Option<Arc<crate::people::People>>,
    /// The accounts neither count includes.
    pub service: crate::service_accounts::ServiceAccounts,
    /// The storage every account is kept in; none on a server whose disk is all there is.
    pub bucket: Option<Arc<crate::bucket::Bucket>>,
}

impl Policy {
    /// The hosted defaults: [`Limits::hosted`], a build per core, the
    /// examples where `projects::seed` would have copied them from.
    pub fn hosted() -> Policy {
        let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
        Policy {
            limits: Limits::hosted(),
            server: Arc::new(crate::limits::Gate::new(Some(cores))),
            spare: Default::default(),
            shipped: crate::projects::shipped_dir(),
            stats: None,
            people: None,
            service: crate::service_accounts::ServiceAccounts::default(),
            bucket: None,
        }
    }
}

impl Tenant {
    /// The process's own user. `PARCAD_PROJECTS_DIR` and `PARCAD_EXPORT_DIR`
    /// override the two folders, which is also how a scratch host gets folders
    /// of its own; nothing else reads either variable.
    pub fn local() -> Tenant {
        Tenant::new(
            TenantId::local(),
            std::env::var_os("PARCAD_PROJECTS_DIR").map_or_else(
                // The platform's application-data folder rather than Documents:
                // macOS guards Documents per app, so an editor the user never
                // granted it could not open a part there. docs/DEV_GOTCHAS.md,
                // "Parts are not in Documents".
                || dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("parcad"),
                PathBuf::from,
            ),
            std::env::var_os("PARCAD_EXPORT_DIR")
                .map_or_else(|| std::env::temp_dir().join("parcad-exports"), PathBuf::from),
            Mode::Local,
            Limits::local(),
            None,
        )
    }

    /// One account on a server whose replies link out through `links`,
    /// rooted in its own folder under `tenants`, under the server's
    /// `policy`. The folder is created the first time the account is
    /// resolved; exports go in `.exports` under it, dotted so the parts
    /// picker walks past them.
    pub fn hosted(id: TenantId, tenants: &Path, links: &Arc<Links>, policy: &Policy) -> Tenant {
        let root = tenants.join(id.as_str());
        let exports = root.join(".exports");
        let counted = !policy.service.includes(&id);
        let person = policy
            .people
            .as_ref()
            .filter(|_| counted && id.signed_up())
            .map(|people| crate::people::Person::new(people.clone(), root.clone()));
        let mut tenant = Tenant::new(id, root, exports, Mode::Hosted, policy.limits, Some(links.clone()));
        tenant.server = Some(policy.server.clone());
        tenant.shipped = policy.shipped.clone();
        tenant.stats = policy.stats.clone().filter(|_| counted);
        tenant.person = person;
        tenant.bucket = policy.bucket.clone();
        tenant
    }

    pub(crate) fn new(
        id: TenantId,
        root: PathBuf,
        exports: PathBuf,
        mode: Mode,
        limits: Limits,
        links: Option<Arc<Links>>,
    ) -> Tenant {
        Tenant {
            id,
            root,
            exports,
            mode,
            limits,
            links,
            shares: None,
            account: crate::limits::Account::new(&limits),
            server: None,
            shipped: None,
            stats: None,
            person: None,
            bucket: None,
            guests: None,
        }
    }

    /// Refuse a path under this root that a link carries outside it. A path
    /// about to be created is judged by the nearest folder that exists, since
    /// only that can be resolved.
    pub fn confine(&self, path: &Path) -> Result<(), String> {
        let root = self.root.canonicalize().map_err(|e| {
            format!(
                "the folder for account {} is missing ({e}); it is made when the account is resolved",
                self.id
            )
        })?;
        let mut nearest = path;
        let real = loop {
            if let Ok(real) = nearest.canonicalize() {
                break real;
            }
            nearest = nearest
                .parent()
                .ok_or_else(|| format!("{} is under no folder at all", path.display()))?;
        };
        if real.starts_with(&root) {
            return Ok(());
        }
        Err(format!(
            "{} is a link to a place outside this account's folder, and a hosted parcad does \
             not follow one: ask the server's operator to replace the link with the files",
            shown(nearest)
        ))
    }
}

// ----------------------------------------------------------------- accounts

/// Why a hosted request was turned away before it reached the service. Each
/// message names the fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The request carried no `Authorization` header.
    NoToken,
    /// It carries the edge's word that nobody has signed in yet, and may make a
    /// first part (`guests.rs`).
    NotSignedIn,
    /// It carried one, and the token matches no line of the tokens file.
    Unknown,
    /// It carried a signed link whose signature, expiry, path or account is
    /// not what this host signed; `good_for` is how long a fresh one holds.
    StaleLink { good_for: Duration },
    /// The token is good, and the account's folder could not be made ready.
    Unready(String),
}

impl Refused {
    pub fn message(&self) -> String {
        match self {
            Refused::NoToken | Refused::NotSignedIn => "this parcad is hosted, and every request needs \
                 `Authorization: Bearer <token>`. Ask whoever runs this server for a token, or run \
                 parcad on your own machine (brew install parcad), which needs none."
                .to_string(),
            Refused::Unknown => "the token was not recognised; it may have been revoked — ask \
                 whoever runs this server for a new one"
                .to_string(),
            Refused::StaleLink { good_for } => format!(
                "this link is no longer valid: a link fetches one file for {} from the reply that \
                 carried it, and this one has expired or was altered. Export the part again, or \
                 evaluate it with views, for a fresh link; the bearer that wrote the file still \
                 fetches it at the bare path.",
                crate::signing::shown(*good_for)
            ),
            Refused::Unready(why) => why.clone(),
        }
    }
}

/// One line of the tokens file: the account a token opens, and the SHA-256 of
/// the token, because the file is readable by whoever can read the server.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TokenLine {
    tenant: TenantId,
    hash: [u8; 32],
}

impl TokenLine {
    fn of(tenant: TenantId, token: &str) -> TokenLine {
        TokenLine {
            tenant,
            hash: hash_token(token),
        }
    }

    fn parse(line: &str) -> Result<TokenLine, String> {
        let (id, hex) = line
            .split_once(char::is_whitespace)
            .ok_or_else(|| format!("{line:?} is not `<tenant-id> <sha256 hex>`"))?;
        let tenant = TenantId::new(id)?;
        let hex = hex.trim();
        let digits = hex.as_bytes();
        if digits.len() != 64 || !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(format!(
                "{hex:?} after {id} is not a SHA-256 in hex: 64 hex digits, as `parcad token new` writes"
            ));
        }
        let mut hash = [0u8; 32];
        for (byte, pair) in hash.iter_mut().zip(digits.chunks(2)) {
            let pair = std::str::from_utf8(pair).map_err(|e| format!("{hex:?}: {e}"))?;
            *byte = u8::from_str_radix(pair, 16).map_err(|e| format!("{hex:?}: {e}"))?;
        }
        Ok(TokenLine { tenant, hash })
    }
}

impl std::fmt::Display for TokenLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ", self.tenant)?;
        for byte in self.hash {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// A token is 256 random bits; its SHA-256 is what the file keeps and what a
/// presented token is reduced to before any comparison.
fn hash_token(token: &str) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(token.as_bytes()).into()
}

/// Issue a token for `tenant`: 32 bytes from the operating system, as
/// base64url, appended to `tokens` as its hash. The file is created readable
/// by its owner only. The token is returned once and kept nowhere.
pub fn issue(tenant: TenantId, tokens: &Path) -> Result<String, String> {
    use std::io::Write;

    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| format!("the system gave no random bytes: {e}"))?;
    let token = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, secret);
    let line = TokenLine::of(tenant, &token);

    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(tokens)
        .map_err(|e| format!("opening the tokens file {}: {e}", tokens.display()))?;
    writeln!(file, "{line}").map_err(|e| format!("writing the tokens file {}: {e}", tokens.display()))?;
    Ok(token)
}

/// The accounts a hosted parcad serves: every token's line, the folder each
/// account's root is under, and how the links their replies carry are made.
/// Read once, when the host starts.
#[derive(Debug)]
pub struct Accounts {
    tenants: PathBuf,
    links: Arc<Links>,
    tokens: Vec<TokenLine>,
    policy: Policy,
    /// The edge whose passes open accounts no token names; none on a server
    /// reached directly.
    edge: Option<crate::edge::Edge>,
    /// Accounts refused however they arrive, links included: what ends an
    /// edge account's links before they expire.
    revoked: Vec<TenantId>,
    /// Whether a request with no bearer may list what `/mcp` offers.
    lists_to_visitors: bool,
    /// People who make a first part before they sign in.
    guests: Option<crate::guests::Guests>,
    /// The page where an account's user opens their parts, `--window URL`.
    window: Option<&'static str>,
    /// Where a shared part's page is reached, `--shared-at URL`; no part is shared without it.
    shared_at: Option<String>,
    shares: std::sync::OnceLock<Option<Arc<crate::shared::Shares>>>,
    /// Each account's tenant, made on its first request, so its
    /// `Arc<Tenant>`, its folder and its slots exist once.
    resolved: Mutex<HashMap<TenantId, Arc<Tenant>>>,
}

impl Accounts {
    /// Read the tokens file: one `<tenant-id> <sha256 hex>` per line, blank
    /// lines and `#` comments allowed. A line that is neither refuses the
    /// whole file, with its number. `links` is where clients reach the server,
    /// behind whatever terminates TLS, and what signs the URLs replies carry.
    pub fn read(tokens: &Path, tenants: &Path, links: Links) -> Result<Accounts, String> {
        let text = std::fs::read_to_string(tokens).map_err(|e| {
            format!(
                "reading the tokens file {}: {e}. Create it with `parcad token new <tenant-id> \
                 --tokens {}`",
                tokens.display(),
                tokens.display()
            )
        })?;
        let mut lines = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parsed = TokenLine::parse(line)
                .map_err(|e| format!("{}:{}: {e}", tokens.display(), index + 1))?;
            lines.push(parsed);
        }
        Ok(Accounts {
            tenants: tenants.to_path_buf(),
            links: Arc::new(links),
            tokens: lines,
            policy: Policy::hosted(),
            edge: None,
            revoked: Vec::new(),
            lists_to_visitors: false,
            guests: None,
            window: None,
            shared_at: None,
            shares: std::sync::OnceLock::new(),
            resolved: Mutex::new(HashMap::new()),
        })
    }

    /// Open the account a pass from `edge` names, besides those the tokens
    /// file does (parcad-infra's ACCOUNTS.md, "Phase 2, settled").
    pub fn trusting(mut self, edge: crate::edge::Edge) -> Accounts {
        self.edge = Some(edge);
        self
    }

    /// Answer a request with no bearer that only lists what `/mcp` offers,
    /// behind an edge ([`Accounts::visitor`]). Off by default: a client that
    /// signs in only when `initialize` is refused never signs in with it on
    /// (docs/HOSTING.md, "Listing before sign-in").
    pub fn listing_without_sign_in(mut self) -> Accounts {
        self.lists_to_visitors = true;
        self
    }

    /// Let a person make a first part before they sign in, kept in `folder`
    /// (docs/HOSTING.md, "A first part before sign-in"). After
    /// [`Accounts::governed`], whose policy it reads.
    pub fn welcoming_guests(mut self, folder: PathBuf) -> Result<Accounts, String> {
        self.guests = Some(crate::guests::Guests::open(folder, &self.tenants, &self.policy)?);
        Ok(self)
    }

    pub(crate) fn guests(&self) -> Option<&crate::guests::Guests> {
        self.guests.as_ref()
    }

    /// The guests a request turned away for `why` may be one of: the edge says
    /// whose calls may come without a sign-in, and nobody else's word counts.
    pub(crate) fn guests_for(&self, why: &Refused) -> Option<&crate::guests::Guests> {
        self.guests().filter(|_| *why == Refused::NotSignedIn)
    }

    /// Whoever made `visit`, in a folder apart from the accounts'.
    pub(crate) fn guest(&self, guests: &crate::guests::Guests, visit: crate::guests::Visit) -> Arc<Tenant> {
        let policy = guests.policy(&self.policy, &visit);
        let mut guest = Tenant::hosted(visit.id, guests.folder(), &self.links, &policy);
        guest.account.build_in(guests.line());
        // `share_part` asks them to sign in; the page says beforehand what that gives.
        guest.shares = self.shares();
        Arc::new(guest)
    }

    /// Tell each account's model where its user opens and edits their parts:
    /// a page that signs in to this server, such as ParCAD web.
    pub fn with_window(mut self, url: &str) -> Accounts {
        // Kept for the server's life, as the rest of what a handler is built from is.
        self.window = Some(Box::leak(url.to_string().into_boxed_str()));
        self
    }

    pub fn window(&self) -> Option<&'static str> {
        self.window
    }

    /// Let an account share a part by a public link, whose page is under `url`: `https://parcad.dev/p`.
    pub fn sharing(mut self, url: &str) -> Accounts {
        self.shared_at = Some(url.trim_end_matches('/').to_string());
        self
    }

    /// The server's public pages, once everything they depend on is set.
    pub fn shares(&self) -> Option<Arc<crate::shared::Shares>> {
        let made = || {
            Some(Arc::new(crate::shared::Shares {
                at: self.shared_at.clone()?,
                tenants: self.tenants.clone(),
                revoked: self.revoked.clone(),
                window: self.window,
                reports: self.edge.is_some(),
            }))
        };
        self.shares.get_or_init(made).clone()
    }

    /// Refuse these accounts, by token, pass or link.
    pub fn revoking(mut self, revoked: Vec<TenantId>) -> Accounts {
        self.revoked = revoked;
        self
    }

    /// The `Host` names rmcp answers: the public host's, and the origin's an
    /// edge forwards to.
    pub fn hosts(&self) -> Vec<String> {
        let mut hosts = vec![self.links.host().authority().to_string()];
        hosts.extend(self.edge.as_ref().map(|edge| edge.origin().authority().to_string()));
        hosts
    }

    pub fn edge(&self) -> Option<&crate::edge::Edge> {
        self.edge.as_ref()
    }

    /// The tenant a request nobody has signed in for runs as, behind an edge,
    /// where signing in is one 401 away: `http.rs` lets it list what `/mcp`
    /// offers. It owns no folder, and none is made for it. `None` where the
    /// server lists to nobody, and `why` is not the edge's word for a guest.
    pub fn visitor(&self, why: &Refused) -> Option<Arc<Tenant>> {
        self.edge.as_ref()?;
        let let_in = match why {
            Refused::NoToken => self.lists_to_visitors,
            Refused::NotSignedIn => self.lists_to_visitors || self.guests.is_some(),
            _ => false,
        };
        if !let_in {
            return None;
        }
        Some(Arc::new(Tenant::hosted(TenantId::visitor(), &self.tenants, &self.links, &self.policy)))
    }

    /// Hold every account to `policy` rather than [`Policy::hosted`]. Set
    /// before the first request: an account resolved earlier keeps its own.
    pub fn governed(mut self, policy: Policy) -> Accounts {
        self.policy = policy;
        self
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn tenants(&self) -> &Path {
        &self.tenants
    }

    pub fn tokens(&self) -> usize {
        self.tokens.len()
    }

    pub fn links(&self) -> &Links {
        &self.links
    }

    /// The account an `Authorization` header opens. The presented token is
    /// hashed and compared against every line, each in constant time and none
    /// skipped, so neither the time taken nor the line order says anything
    /// about the file. The first request of an account makes and seeds its
    /// folder.
    pub fn resolve(&self, authorization: Option<&str>) -> Result<Arc<Tenant>, Refused> {
        let Some(authorization) = authorization else {
            return Err(Refused::NoToken);
        };
        let token = bearer(authorization).ok_or(Refused::Unknown)?;
        if let Some(edge) = self.edge.as_ref().filter(|_| token.contains('.')) {
            let id = edge.verify(token, crate::limits::unix_now()).map_err(|why| {
                eprintln!("parcad: refused a pass from the edge: {why}");
                Refused::Unknown
            })?;
            if id.is_visitor() {
                return Err(Refused::NotSignedIn);
            }
            if self.revoked.contains(&id) {
                return Err(Refused::Unknown);
            }
            return self.open(&id);
        }
        let hash = hash_token(token);
        let mut matched = None;
        for line in &self.tokens {
            if bool::from(subtle::ConstantTimeEq::ct_eq(&line.hash[..], &hash[..])) {
                matched = Some(&line.tenant);
            }
        }
        self.open(matched.ok_or(Refused::Unknown)?)
    }

    /// The account a signed link opens: one this host signed for exactly
    /// `path`, not yet expired at `now`, naming an account some token still
    /// opens — so revoking an account's tokens ends its links too — or, behind
    /// an edge, an account whose folder a pass has already made, unless it is
    /// revoked. Any other link is one refusal, naming the fix.
    pub fn resolve_link(&self, path: &str, query: &LinkQuery<'_>, now: u64) -> Result<Arc<Tenant>, Refused> {
        let stale = || Refused::StaleLink {
            good_for: self.links.lifetime(),
        };
        let named = self.links.verify(path, query, now).ok_or_else(stale)?;
        if named.guest_key().is_some() {
            let guests = self.guests().filter(|guests| guests.has(&named)).ok_or_else(stale)?;
            return Ok(self.guest(guests, crate::guests::Visit { id: named, pressed: false }));
        }
        let by_token = self.tokens.iter().any(|line| line.tenant == named);
        let by_edge = self.edge.is_some() && self.tenants.join(named.as_str()).is_dir();
        if self.revoked.contains(&named) || !(by_token || by_edge) {
            return Err(stale());
        }
        self.open(&named)
    }

    /// The account's tenant, made on its first request.
    fn open(&self, id: &TenantId) -> Result<Arc<Tenant>, Refused> {
        let mut resolved = self.resolved.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tenant) = resolved.get(id) {
            return Ok(tenant.clone());
        }
        let mut tenant = Tenant::hosted(id.clone(), &self.tenants, &self.links, &self.policy);
        tenant.shares = self.shares();
        tenant.guests = self.guests().map(|guests| guests.folder().to_path_buf());
        let tenant = Arc::new(tenant);
        let new = !tenant.root.exists();
        scope(tenant.clone(), crate::projects::seed).map_err(|e| {
            Refused::Unready(format!(
                "preparing the folder for account {id}: {e}. The server's operator has to make \
                 the tenants folder writable by parcad"
            ))
        })?;
        if let Some(person) = &tenant.person {
            person.enrol(new.then(crate::limits::unix_now));
        }
        resolved.insert(id.clone(), tenant.clone());
        Ok(tenant)
    }
}

/// The token of a `Bearer` header, whatever the scheme's case.
fn bearer(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.trim().split_once(char::is_whitespace)?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

tokio::task_local! {
    static TASK: Arc<Tenant>;
}

thread_local! {
    static THREAD: RefCell<Option<Arc<Tenant>>> = const { RefCell::new(None) };
}

/// Set once by a host that serves tenants: from then on a request outside
/// every scope is a bug, never `local`.
static REQUIRED: AtomicBool = AtomicBool::new(false);

/// From now on every request must carry a tenant. `parcad serve --hosted`
/// calls this before it listens.
pub fn require() {
    REQUIRED.store(true, Ordering::Relaxed);
}

/// What a `spawn_blocking` must carry over: the tenant, and the call it is
/// part of, whose slots the blocking work holds (`limits.rs`). Capture it on
/// the request's task and [`Handoff::run`] the work inside.
pub struct Handoff {
    tenant: Arc<Tenant>,
    call: Option<Arc<crate::limits::Call>>,
}

pub fn handoff() -> Handoff {
    Handoff {
        tenant: current(),
        call: crate::limits::current(),
    }
}

impl Handoff {
    pub fn run<T>(self, work: impl FnOnce() -> T) -> T {
        scope(self.tenant, || crate::limits::enter(self.call, work))
    }
}

/// The tenant of the work in progress: the innermost [`scope`] on this
/// thread, else the [`scoped`] task, else the process's own user.
pub fn current() -> Arc<Tenant> {
    if let Some(tenant) = THREAD.with(|slot| slot.borrow().clone()) {
        return tenant;
    }
    if let Ok(tenant) = TASK.try_with(Arc::clone) {
        return tenant;
    }
    if REQUIRED.load(Ordering::Relaxed) {
        panic!("a hosted request reached the service outside tenant::scoped/scope: wrap the spawn_blocking");
    }
    Arc::new(Tenant::local())
}

/// The tenant a request carries, attached by the host that authenticated it,
/// or the process's own. Read where a transport hands a request to the
/// service.
pub fn carried(extensions: &http::Extensions) -> Arc<Tenant> {
    extensions.get::<Arc<Tenant>>().cloned().unwrap_or_else(current)
}

/// `of` as a key only the current tenant's requests produce. The host's two
/// caches are process-wide; keyed this way a hit is never another account's
/// build, and a script that imports a saved part is cached beside the copy of
/// that part its own account holds.
pub fn key(of: &str) -> String {
    format!("{}\n{of}", current().id)
}

/// `path` as a reply or a refusal shows it: relative to the account's root on
/// a hosted server, whose layout is the operator's and not the account's to
/// see, and the path itself for a local user, who can open it. The root is
/// `.`, and a path under no root shows its name alone. A relative path is a
/// name the client quotes back and a URL carries, so it is joined by `/` on
/// every platform; a local path is the file as the machine names it.
pub fn shown(path: &Path) -> String {
    let tenant = current();
    match tenant.mode {
        Mode::Local => path.to_string_lossy().into_owned(),
        Mode::Hosted => match path.strip_prefix(&tenant.root) {
            Ok(relative) if relative.as_os_str().is_empty() => ".".to_string(),
            Ok(relative) => slash_joined(relative),
            Err(_) => path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
        },
    }
}

/// `relative`'s components joined by `/`, whatever the platform joined them
/// with: `Path` displays itself with `\` on Windows, and a name does not.
fn slash_joined(relative: &Path) -> String {
    relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Run `work` as `tenant` on this thread. For the inside of a `spawn_blocking`,
/// which no task-local reaches.
pub fn scope<T>(tenant: Arc<Tenant>, work: impl FnOnce() -> T) -> T {
    let _entered = Entered(THREAD.with(|slot| slot.replace(Some(tenant))));
    work()
}

/// Puts the thread's previous tenant back when the scope ends, panic
/// included: the blocking pool reuses its threads.
struct Entered(Option<Arc<Tenant>>);

impl Drop for Entered {
    fn drop(&mut self) {
        THREAD.with(|slot| slot.replace(self.0.take()));
    }
}

/// Run `work` as `tenant`, across every await in it.
pub async fn scoped<F: Future>(tenant: Arc<Tenant>, work: F) -> F::Output {
    TASK.scope(tenant, work).await
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static NTH: AtomicUsize = AtomicUsize::new(0);

    /// A new empty folder of this process's own, named for the test using it.
    pub(crate) fn fresh_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "parcad-{label}-{}-{}",
            std::process::id(),
            NTH.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a test directory");
        root
    }

    /// The name every hosted test tenant is reached by, under the default scheme.
    pub(crate) const PUBLIC_HOST: &str = "cad.example.test";

    pub(crate) fn public_host() -> PublicHost {
        PublicHost::parse(PUBLIC_HOST).expect("the test host parses")
    }

    /// That host, signing with the one test secret for the default day.
    pub(crate) fn links() -> Links {
        crate::signing::tests::links(public_host())
    }

    /// A local-mode tenant of its own on `root`: its own session and caches,
    /// so tests sharing a process never see each other's.
    pub(crate) fn local_at(root: &Path) -> Arc<Tenant> {
        let id = TenantId::new(&format!("test-{}", NTH.fetch_add(1, Ordering::Relaxed))).expect("a test id");
        Arc::new(Tenant::new(id, root.to_path_buf(), root.join(".exports"), Mode::Local, Limits::local(), None))
    }

    /// A hosted tenant under `tenants`, its folder created as a resolve would.
    pub(crate) fn hosted_at(id: &str, tenants: &Path) -> Arc<Tenant> {
        hosted_with(id, tenants, Limits::hosted(), None)
    }

    /// `work` as `tenant`, inside a build admitted for it: how a test calls a
    /// hosted tool function directly, as `call_tool` would have let it in.
    pub(crate) fn as_build<T>(tenant: Arc<Tenant>, work: impl FnOnce() -> T) -> T {
        let call = crate::limits::build_call(&tenant);
        scope(tenant, || crate::limits::enter(Some(call), work))
    }

    /// The same, held to `limits`, its builds counted against `server`, on
    /// a server that ships no parts.
    pub(crate) fn hosted_with(id: &str, tenants: &Path, limits: Limits, server: Option<Arc<crate::limits::Gate>>) -> Arc<Tenant> {
        hosted_shipping(id, tenants, limits, server, None)
    }

    /// The same, on a server that ships the parts in `shipped`.
    pub(crate) fn hosted_shipping(
        id: &str,
        tenants: &Path,
        limits: Limits,
        server: Option<Arc<crate::limits::Gate>>,
        shipped: Option<PathBuf>,
    ) -> Arc<Tenant> {
        let policy = Policy {
            limits,
            server: server.unwrap_or_else(|| Arc::new(crate::limits::Gate::new(None))),
            shipped,
            ..Policy::hosted()
        };
        let tenant = Tenant::hosted(TenantId::new(id).expect("a test id"), tenants, &Arc::new(links()), &policy);
        std::fs::create_dir_all(&tenant.root).expect("the tenant's folder");
        Arc::new(tenant)
    }

    #[test]
    fn nothing_set_is_the_local_user_in_the_folders_of_today() {
        let tenant = current();
        assert_eq!(tenant.id.as_str(), "local");
        assert_eq!(tenant.mode, Mode::Local);
        let expected_root = match std::env::var_os("PARCAD_PROJECTS_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("parcad"),
        };
        assert_eq!(tenant.root, expected_root);
        let expected_exports = match std::env::var_os("PARCAD_EXPORT_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => std::env::temp_dir().join("parcad-exports"),
        };
        assert_eq!(tenant.exports, expected_exports);
        assert!(tenant.links.is_none(), "a local user's files need no URL");
    }

    #[test]
    fn a_hosted_tenant_lives_in_its_own_folder_under_the_tenants_dir() {
        let reached = PublicHost::parse("cad.example.com").unwrap();
        let links = Arc::new(crate::signing::tests::links(reached.clone()));
        let tenant = Tenant::hosted(TenantId::new("acme").unwrap(), Path::new("/srv/parcad/tenants"), &links, &Policy::hosted());
        assert_eq!(tenant.root, Path::new("/srv/parcad/tenants/acme"));
        assert_eq!(tenant.exports, Path::new("/srv/parcad/tenants/acme/.exports"));
        assert_eq!(tenant.mode, Mode::Hosted);
        assert_eq!(tenant.links.as_ref().map(|links| links.host()), Some(&reached));
    }

    /// `--public-host` is a host with an optional port, `https://` unless
    /// `http://` is written; a reply's `url` starts with the whole and rmcp's
    /// allow-list gets the host and port alone.
    #[test]
    fn a_public_host_is_https_unless_http_is_written_and_nothing_but_a_host_and_port() {
        for (given, shown, authority) in [
            ("cad.example.com", "https://cad.example.com", "cad.example.com"),
            ("https://cad.example.com", "https://cad.example.com", "cad.example.com"),
            ("HTTPS://cad.example.com:8443", "https://cad.example.com:8443", "cad.example.com:8443"),
            ("http://127.0.0.1:4398", "http://127.0.0.1:4398", "127.0.0.1:4398"),
            ("http://[::1]:4398", "http://[::1]:4398", "[::1]:4398"),
        ] {
            let host = PublicHost::parse(given).expect(given);
            assert_eq!(host.to_string(), shown, "{given}");
            assert_eq!(host.authority(), authority, "{given}");
        }
        for (given, why) in [
            ("ftp://cad.example.com", "ftp:// is neither https:// nor http://"),
            ("https://", "it names no host"),
            ("", "it names no host"),
            ("cad.example.com/", "it ends in a slash"),
            ("https://cad.example.com/", "it ends in a slash"),
            ("https://cad.example.com/mcp", "it carries a path"),
            ("cad.example.com?x=1", "it carries a query"),
            ("cad.example.com#mcp", "invalid uri character"),
            ("cad example.com", "invalid uri character"),
            ("ops@cad.example.com", "only a host and a port from 1 to 65535"),
            ("cad.example.com:", "only a host and a port from 1 to 65535"),
            ("cad.example.com:mcp", "only a host and a port from 1 to 65535"),
            ("cad.example.com:70000", "only a host and a port from 1 to 65535"),
            ("cad.example.com:0", "only a host and a port from 1 to 65535"),
        ] {
            let refused = PublicHost::parse(given).expect_err(given);
            assert!(refused.contains(why), "{given:?}: {refused}");
            assert!(refused.starts_with(&format!("{given:?} is not a public host")), "{refused}");
            assert!(
                refused.contains("cad.example.com, https://cad.example.com or http://127.0.0.1:4398"),
                "the refusal names the accepted forms: {refused}"
            );
        }
    }

    /// The blocking pool reuses threads, so a scope that leaked its tenant
    /// would hand the next job another account's root.
    #[test]
    fn a_scope_restores_what_it_replaced_even_through_a_panic() {
        let root = fresh_root("tenant");
        let outer = local_at(&root);
        let inner = local_at(&root);
        scope(outer.clone(), || {
            assert_eq!(current().id, outer.id);
            scope(inner.clone(), || assert_eq!(current().id, inner.id));
            assert_eq!(current().id, outer.id, "the inner scope put the outer back");
            let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                scope(inner.clone(), || panic!("inside"))
            }));
            assert!(unwound.is_err());
            assert_eq!(current().id, outer.id, "a panic inside a scope leaves no tenant behind");
        });
        assert_eq!(current().id.as_str(), "local");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The one rule: a task-local stays on the task, so a `spawn_blocking`
    /// sees the tenant only through `scope`.
    #[test]
    fn a_blocking_task_sees_the_tenant_only_through_scope() {
        let root = fresh_root("tenant");
        let tenant = local_at(&root);
        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("a runtime");
        runtime.block_on(scoped(tenant.clone(), async {
            assert_eq!(current().id, tenant.id, "the task sees it across awaits");
            tokio::task::yield_now().await;
            assert_eq!(current().id, tenant.id);

            let forgotten = tokio::task::spawn_blocking(|| current().id.clone()).await.expect("the task ran");
            assert_eq!(forgotten.as_str(), "local", "nothing crosses spawn_blocking on its own");

            let captured = current();
            let entered = tokio::task::spawn_blocking(move || scope(captured, || current().id.clone()))
                .await
                .expect("the task ran");
            assert_eq!(entered, tenant.id);
        }));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A token opens one account: the file keeps its hash, a request carries
    /// it as a bearer, and the account's first request makes its folder.
    #[test]
    fn a_token_resolves_to_its_account_and_makes_its_folder_once() {
        let dir = fresh_root("tokens");
        let tenants = dir.join("tenants");
        let file = dir.join("tokens");
        let acme = issue(TenantId::new("acme").unwrap(), &file).unwrap();
        let bolt = issue(TenantId::new("bolt").unwrap(), &file).unwrap();
        assert_eq!(acme.len(), 43, "32 bytes as base64url without padding: {acme}");
        assert_ne!(acme, bolt);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(text.starts_with("acme "), "{text}");
        assert!(!text.contains(&acme), "the file holds the hash, never the token: {text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }

        let accounts = Accounts::read(&file, &tenants, links()).unwrap();
        assert_eq!(accounts.tokens(), 2);
        assert_eq!(accounts.links().host().authority(), PUBLIC_HOST);
        let tenant = accounts.resolve(Some(&format!("Bearer {acme}"))).unwrap();
        assert_eq!(tenant.id.as_str(), "acme");
        assert_eq!(tenant.root, tenants.join("acme"));
        assert_eq!(tenant.mode, Mode::Hosted);
        assert_eq!(tenant.links.as_ref().map(|links| links.host()), Some(&public_host()));
        assert!(tenant.root.is_dir(), "the first request makes the folder");
        assert!(!tenant.root.join("jsconfig.json").exists(), "and seeds no editor declarations");
        let again = accounts.resolve(Some(&format!("bearer  {acme} "))).unwrap();
        assert!(Arc::ptr_eq(&tenant, &again), "one Arc per account, whatever the scheme's case");
        assert_eq!(accounts.resolve(Some(&format!("Bearer {bolt}"))).unwrap().id.as_str(), "bolt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_request_without_a_token_or_with_a_wrong_one_is_refused_naming_the_fix() {
        let dir = fresh_root("tokens");
        let file = dir.join("tokens");
        let acme = issue(TenantId::new("acme").unwrap(), &file).unwrap();
        let accounts = Accounts::read(&file, &dir.join("tenants"), links()).unwrap();

        assert_eq!(accounts.resolve(None).map(|t| t.id.clone()), Err(Refused::NoToken));
        let message = Refused::NoToken.message();
        assert!(message.contains("Authorization: Bearer <token>"), "{message}");
        assert!(message.contains("brew install parcad"), "the local way out is named: {message}");

        let mut off_by_one = acme.clone();
        off_by_one.replace_range(0..1, if acme.starts_with('A') { "B" } else { "A" });
        for header in ["Bearer nope", &format!("Basic {acme}"), "Bearer", "", &acme, &format!("Bearer {off_by_one}")] {
            assert_eq!(accounts.resolve(Some(header)).map(|t| t.id.clone()), Err(Refused::Unknown), "{header:?}");
        }
        assert!(Refused::Unknown.message().contains("revoked"));
        assert!(!dir.join("tenants").exists(), "a refused request makes no folder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A link this host signed opens its account the way its bearer does,
    /// folder and all; a link for an account no token opens, or one altered
    /// in any field, is stale, and the refusal names the fix.
    #[test]
    fn a_signed_link_opens_its_account_and_a_link_for_a_revoked_one_is_stale() {
        let dir = fresh_root("links");
        let file = dir.join("tokens");
        let tenants = dir.join("tenants");
        let acme = issue(TenantId::new("acme").unwrap(), &file).unwrap();
        let accounts = Accounts::read(&file, &tenants, links()).unwrap();
        let path = "/api/exports/renders/x.png";
        let now = 1_700_000_000;
        let fields = |url: &str| -> Vec<(String, String)> {
            url.split_once('?')
                .expect("a query")
                .1
                .split('&')
                .map(|pair| pair.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())).expect("a pair"))
                .collect()
        };
        let signed = fields(&links().signed(&TenantId::new("acme").unwrap(), path, now));
        let query = LinkQuery {
            tenant: Some(&signed[0].1),
            exp: Some(&signed[1].1),
            sig: Some(&signed[2].1),
        };

        let tenant = accounts.resolve_link(path, &query, now).unwrap();
        assert_eq!(tenant.id.as_str(), "acme");
        assert!(tenant.root.is_dir(), "the first request by link makes the folder too");
        let by_bearer = accounts.resolve(Some(&format!("Bearer {acme}"))).unwrap();
        assert!(Arc::ptr_eq(&tenant, &by_bearer), "one Arc per account, however it is reached");

        let stale = Refused::StaleLink {
            good_for: Links::DEFAULT_LIFETIME,
        };
        let refused = |path: &str, query: LinkQuery<'_>, now: u64| accounts.resolve_link(path, &query, now).map(|t| t.id.clone());
        assert_eq!(refused(path, query, now + 86_401), Err(stale.clone()), "expired");
        assert_eq!(refused("/api/exports/renders/y.png", query, now), Err(stale.clone()), "another path");
        assert_eq!(refused(path, LinkQuery { sig: Some("AAAA"), ..query }, now), Err(stale.clone()), "altered");
        assert_eq!(refused(path, LinkQuery { tenant: None, ..query }, now), Err(stale.clone()), "no account");
        let bolt = fields(&links().signed(&TenantId::new("bolt").unwrap(), path, now));
        let no_token = LinkQuery {
            tenant: Some(&bolt[0].1),
            exp: Some(&bolt[1].1),
            sig: Some(&bolt[2].1),
        };
        assert_eq!(refused(path, no_token, now), Err(stale.clone()), "signed for an account no token opens");
        assert!(!tenants.join("bolt").exists(), "and no folder is made for it");
        let message = stale.message();
        assert!(message.starts_with("this link is no longer valid"), "{message}");
        assert!(message.contains("for 24 h"), "{message}");
        assert!(message.contains("Export the part again, or evaluate it with views"), "the fix is named: {message}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tokens_file_allows_comments_and_refuses_a_malformed_line_by_number() {
        let dir = fresh_root("tokens");
        let file = dir.join("tokens");
        let line = TokenLine::of(TenantId::new("acme").unwrap(), "secret");
        assert_eq!(TokenLine::parse(&line.to_string()).unwrap(), line, "a line round-trips");

        std::fs::write(&file, format!("# ops\n\n{line}\n")).unwrap();
        assert_eq!(Accounts::read(&file, &dir, links()).unwrap().tokens(), 1);

        std::fs::write(&file, format!("# ops\n\nacme not-a-hash\n{line}\n")).unwrap();
        let refused = Accounts::read(&file, &dir, links()).unwrap_err();
        assert!(refused.contains("tokens:3:"), "the line is numbered: {refused}");
        assert!(refused.contains("64 hex digits"), "{refused}");

        std::fs::write(&file, "Acme 00\n").unwrap();
        assert!(Accounts::read(&file, &dir, links()).unwrap_err().contains("not a tenant id"));

        let missing = Accounts::read(&dir.join("nowhere"), &dir, links()).unwrap_err();
        assert!(missing.contains("parcad token new"), "the refusal names the command: {missing}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A hosted reply shows a path relative to the account's root and
    /// nothing of the server's layout, joined by `/` whatever `join` wrote
    /// between the components; a local one shows the path itself. Only
    /// Windows writes anything but `/`, so the separator half bites there.
    #[test]
    fn shown_strips_exactly_the_root_on_a_hosted_account() {
        let tenants = fresh_root("tenants");
        let a = hosted_at("a", &tenants);
        scope(a.clone(), || {
            assert_eq!(shown(&a.root), ".");
            assert_eq!(
                shown(&a.root.join("Mounts").join("bracket.parcad").join("part.js")),
                "Mounts/bracket.parcad/part.js",
                "joined a component at a time, as a project path is resolved"
            );
            assert_eq!(shown(&a.exports.join("part.stl")), ".exports/part.stl");
            assert_eq!(shown(&tenants.join("ab/part.js")), "part.js", "a sibling's folder is a prefix of the string, not of the path");
        });
        let local = local_at(&tenants.join("a"));
        let file = local.root.join("x.js");
        scope(local, || assert_eq!(shown(&file), file.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// In a hosted process the fall-through to `local` is a bug and says so.
    /// `require` is process-wide, so the half that panics runs in a child.
    #[test]
    fn a_required_tenant_that_is_missing_panics_naming_the_rule() {
        const CHILD: &str = "PARCAD_TENANT_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            require();
            let root = fresh_root("tenant");
            let scoped_id = scope(local_at(&root), || current().id.clone());
            assert!(scoped_id.as_str().starts_with("test-"), "a scope still answers");
            let _ = current();
            unreachable!("current() outside a scope answered in a hosted process");
        }
        let child = std::process::Command::new(std::env::current_exe().expect("this test binary"))
            .args([
                "--exact",
                "tenant::tests::a_required_tenant_that_is_missing_panics_naming_the_rule",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .expect("the child ran");
        let stderr = String::from_utf8_lossy(&child.stderr);
        assert!(!child.status.success(), "the child did not panic: {stderr}");
        assert!(
            stderr.contains("outside tenant::scoped/scope: wrap the spawn_blocking"),
            "the panic names the rule: {stderr}"
        );
        assert!(!stderr.contains("unreachable"), "{stderr}");
    }

    /// Behind an edge, a pass opens the account it names with no token, and
    /// makes its folder; a link for that account then opens it too. A static
    /// token still works beside it, a pass is nothing to a server with no edge,
    /// and a revoked account is refused by pass and by link.
    #[test]
    fn a_pass_from_the_edge_opens_its_account_and_then_its_links() {
        let dir = fresh_root("edge");
        let file = dir.join("tokens");
        let tenants = dir.join("tenants");
        let acme = issue(TenantId::new("acme").unwrap(), &file).unwrap();
        let (pair, edge) = crate::edge::tests::edge();
        let accounts = Accounts::read(&file, &tenants, links()).unwrap().trusting(edge.clone());
        let now = crate::limits::unix_now();
        let path = "/api/exports/renders/x.png";
        let link_for = |id: &str| -> Vec<String> {
            links()
                .signed(&TenantId::new(id).unwrap(), path, now)
                .split_once('?')
                .unwrap()
                .1
                .split('&')
                .map(|pair| pair.split_once('=').unwrap().1.to_string())
                .collect()
        };
        fn query(fields: &[String]) -> LinkQuery<'_> {
            LinkQuery {
                tenant: Some(&fields[0]),
                exp: Some(&fields[1]),
                sig: Some(&fields[2]),
            }
        }

        let fresh = link_for("u-k3x9q2mf7a");
        assert!(accounts.resolve_link(path, &query(&fresh), now).is_err(), "no pass has made this account yet");
        let bearer = format!("Bearer {}", crate::edge::tests::pass(&pair, "u-k3x9q2mf7a", now));
        let tenant = accounts.resolve(Some(&bearer)).unwrap();
        assert_eq!(tenant.id.as_str(), "u-k3x9q2mf7a");
        assert!(tenant.root.is_dir(), "the pass made the folder");
        assert!(Arc::ptr_eq(&tenant, &accounts.resolve_link(path, &query(&fresh), now).unwrap()), "and now its link opens it");
        assert_eq!(accounts.resolve(Some(&format!("Bearer {acme}"))).unwrap().id.as_str(), "acme", "a static token still works");
        assert_eq!(accounts.hosts(), vec!["cad.example.test".to_string(), "origin.example.test".to_string()]);

        let (stranger, _) = crate::edge::tests::edge();
        let forged = format!("Bearer {}", crate::edge::tests::pass(&stranger, "u-forged", now));
        assert_eq!(accounts.resolve(Some(&forged)).map(|t| t.id.clone()), Err(Refused::Unknown));
        assert!(!tenants.join("u-forged").exists(), "a refused pass makes no folder");

        let direct = Accounts::read(&file, &tenants, links()).unwrap();
        assert_eq!(direct.resolve(Some(&bearer)).map(|t| t.id.clone()), Err(Refused::Unknown), "no edge, no pass");
        assert!(direct.resolve_link(path, &query(&fresh), now).is_err(), "nor its links");
        assert_eq!(direct.hosts(), vec!["cad.example.test".to_string()]);

        let revoked = Accounts::read(&file, &tenants, links())
            .unwrap()
            .trusting(edge)
            .revoking(vec![TenantId::new("u-k3x9q2mf7a").unwrap(), TenantId::new("acme").unwrap()]);
        assert_eq!(revoked.resolve(Some(&bearer)).map(|t| t.id.clone()), Err(Refused::Unknown));
        assert!(revoked.resolve_link(path, &query(&fresh), now).is_err(), "a revoked account's links end at once");
        assert!(revoked.resolve_link(path, &query(&link_for("acme")), now).is_err(), "a token account's too");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
