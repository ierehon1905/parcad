//! The automatic check of shared parts: which version to look at next, what is
//! asked of the model, what its answer does, and what may be spent on it.
//!
//! It runs in a process of its own beside the server (`parcad shared check`),
//! and the two meet on the disk alone: a link with no mark for the version it
//! shows is one still to check, which is all the queue there is. How a question
//! reaches the model and a message the developer is the caller's ([`Model`],
//! [`Developer`]). The decisions, and why: docs/notes/share-a-part/README.md,
//! "The automatic check".

mod money;
mod pictures;
mod question;

pub use money::{Caps, Micro, Over, Tokens};
pub use pictures::Picture;
pub use question::{Judgement, Question, Rule, Verdict, LONGEST_ANSWER, MODEL, MOST_OF_ONE, TOOL, TOOL_SAYS};

use super::{is_id, put, put_back_at, record, service, take_down, Record, Version, FOLDER, MESH, PICTURE, POINTERS, SOURCES};
use crate::limits::date_of;
use crate::tenant::TenantId;
use money::Money;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Checks one account gets in a UTC day, so that nobody spends everyone's.
pub const CHECKS_PER_ACCOUNT: u32 = 10;
/// How often one version is asked about before a person is told instead.
const TRIES: u8 = 3;
/// Minutes between tries while the service gives no answer; the last one repeats.
const WAITS_MIN: [u64; 5] = [1, 2, 4, 8, 15];
/// How long the service may be silent before the developer is told.
const SILENCE_H: u64 = 6;
/// How often the folder is looked at when there is nothing to do.
const IDLE_S: u64 = 20;
/// Said after the reason when the link shows something else by now.
const CHANGED: &str = " (The link has a newer version now.)";
const MINUTE: u64 = 60;
const HOUR: u64 = 3_600;

/// Whoever carries a question to the model, once: trying again is decided here.
pub trait Model {
    fn ask(&self, question: &Question) -> Answer;
}

/// What came back.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The model's own text, which should be the form.
    Said { text: String, tokens: Tokens },
    /// The model would not look at the part.
    Declined { tokens: Tokens },
    /// Nothing that can be read; with no `tokens`, nobody knows what it cost.
    Nothing { why: String, tokens: Option<Tokens> },
    /// The question went out and no answer came: it may be billed, and either the part or the service is the cause.
    Lost { why: String },
    /// The service did not take the question, so it cost nothing and says nothing of the part.
    Down { why: String },
}

/// Whoever carries a message to the person who runs the server.
pub trait Developer {
    fn tell(&self, message: &Message) -> Result<(), String>;
}

/// What the developer is told. The edge puts it in words (`edge/src/checked.ts`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", rename_all = "snake_case")]
pub enum Message {
    Part {
        /// The last part of its link.
        slug: String,
        verdict: Verdict,
        rule: Rule,
        reason: String,
        /// Whether the check closed the link.
        closed: bool,
    },
    /// The money of a day or a month is spent, and parts wait unchecked.
    Spent { over: Over, usd: f64 },
    /// The service has not answered for hours, and parts wait unchecked.
    Silent { hours: u64, why: String },
}

/// What is remembered of a link, in `.shared/<id>.checked`.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Mark {
    /// The version last looked at: its folder, and a digest of what a visitor gets.
    #[serde(default)]
    folder: String,
    #[serde(default)]
    digest: String,
    /// How often it was asked about without an answer; `None` once it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tries: Option<u8>,
    /// What its answer still has to tell the developer, once a weapon is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left: Option<Message>,
}

/// A link and whose it is.
struct Linked {
    account: TenantId,
    root: PathBuf,
    record: Record,
}

fn mark_at(root: &Path, id: &str) -> PathBuf {
    root.join(FOLDER).join(format!("{id}.checked"))
}

impl Linked {
    /// Every link but those of revoked accounts, which show nothing.
    fn all(Settings { tenants, revoked, .. }: &Settings) -> Vec<Linked> {
        let pointers = std::fs::read_dir(tenants.join(POINTERS)).into_iter().flatten().filter_map(Result::ok);
        pointers
            .filter_map(|pointer| {
                let id = pointer.file_name().to_str().filter(|id| is_id(id))?.to_string();
                let account = TenantId::new(std::fs::read_to_string(pointer.path()).ok()?.trim()).ok().filter(|account| !revoked.contains(account))?;
                let root = tenants.join(account.as_str());
                let record = record(&root, &id)?;
                Some(Linked { account, root, record })
            })
            .collect()
    }

    fn mark(&self) -> Mark {
        let text = std::fs::read_to_string(mark_at(&self.root, &self.record.id)).ok();
        text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    fn keep(&self, mark: &Mark) -> Result<(), String> {
        put(&mark_at(&self.root, &self.record.id), &serde_json::to_string(mark).map_err(|e| format!("encoding what was checked: {e}"))?)
    }

    /// The version a visitor sees now.
    fn open(&self) -> Option<&Version> {
        self.record.version.as_ref().filter(|_| self.record.taken_down.is_none())
    }

    fn file(&self, version: &Version, name: &str) -> Result<Vec<u8>, String> {
        let at = self.root.join(FOLDER).join(&self.record.id).join(&version.folder).join(name);
        std::fs::read(at).map_err(|e| format!("reading {name} of a shared part: {e}"))
    }

    /// One digest for everything a visitor gets, whenever it was shared.
    fn digest(&self, version: &Version) -> Result<String, String> {
        let mut all = version.title.clone().into_bytes();
        for name in [SOURCES, MESH] {
            all.push(0);
            all.extend(self.file(version, name)?);
        }
        Ok(service::sha256_12(&all))
    }

    fn put_back(&self) -> bool {
        put_back_at(&self.root, &self.record.id).exists()
    }

    fn question(&self, version: &Version) -> Result<Question, String> {
        let sources: BTreeMap<String, String> =
            serde_json::from_slice(&self.file(version, SOURCES)?).map_err(|e| format!("reading the script of a shared part: {e}"))?;
        // A page from before a change of the mesh's format still has the picture it was shared with.
        let pictures = pictures::of(&self.file(version, MESH)?).or_else(|_| {
            self.file(version, PICTURE).map(|jpeg| vec![Picture { shows: "The part from the front right, the only picture there is of it".to_string(), jpeg }])
        })?;
        Question::of(version, &sources, pictures)
    }
}

/// How the check is set up, by whoever runs it.
pub struct Settings {
    pub tenants: PathBuf,
    /// Accounts the server refuses, whose pages are closed already.
    pub revoked: Vec<TenantId>,
    pub caps: Caps,
    /// Where the owner of a closed link writes if that was wrong.
    pub contact: Option<String>,
}

/// A silence of the service.
struct Down {
    why: String,
    since: u64,
    waits: usize,
    until: u64,
    told: bool,
}

pub struct Check<'a> {
    settings: Settings,
    model: &'a dyn Model,
    developer: &'a dyn Developer,
    money: Money,
    down: Option<Down>,
    /// A message did not get through: nothing is sent before this.
    quiet_until: u64,
    /// Checks of each account on the day named.
    today: (String, HashMap<TenantId, u32>),
    /// Held while this runs: two checks would pay twice.
    _alone: std::fs::File,
}

/// What a round found to do next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Next {
    AtOnce,
    In(u64),
}

/// One part judged, for whoever measures the check.
#[derive(Debug, Serialize)]
pub struct Judged {
    pub slug: String,
    #[serde(flatten)]
    pub judgement: Judgement,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub usd: f64,
}

/// How asking about one version ended.
enum Asked {
    Judged(Judgement, Tokens),
    /// This version got no answer that can be read.
    Unread(String),
    Lost(String),
    Down(String),
    Spent(Over),
}

impl<'a> Check<'a> {
    pub fn new(settings: Settings, model: &'a dyn Model, developer: &'a dyn Developer) -> Result<Check<'a>, String> {
        const LOCK: &str = ".checks.lock";
        let at = settings.tenants.join(LOCK);
        let alone = std::fs::File::create(&at).map_err(|e| format!("{}: {e}. Name the server's --tenants-dir", at.display()))?;
        alone.try_lock().map_err(|_| format!("another check of {} is running, and two would pay for every part twice: stop one", settings.tenants.display()))?;
        let money = Money::open(&settings.tenants, settings.caps)?;
        Ok(Check { settings, model, developer, money, down: None, quiet_until: 0, today: Default::default(), _alone: alone })
    }

    /// Finish what earlier answers left to do, then ask about one version at most.
    pub fn round(&mut self, now: u64) -> Next {
        let links = Linked::all(&self.settings);
        for link in &links {
            self.finish(link, now);
        }
        let Some((link, digest)) = self.next(&links, now) else {
            // Nothing is asked now, so nobody knows whether the service answers.
            self.down = None;
            return Next::In(IDLE_S);
        };
        self.tell_silence(now);
        if let Some(down) = self.down.as_ref().filter(|down| down.until > now) {
            return Next::In((down.until - now).min(IDLE_S));
        }
        self.check(link, digest, now).unwrap_or_else(|e| {
            eprintln!("parcad shared check: {e}");
            Next::In(IDLE_S)
        })
    }

    /// The version to ask about: accounts checked least today come first, then what has waited longest.
    fn next<'l>(&mut self, links: &'l [Linked], now: u64) -> Option<(&'l Linked, String)> {
        let today = date_of(now);
        if self.today.0 != today {
            self.today = (today, HashMap::new());
        }
        let had = |link: &Linked| self.today.1.get(&link.account).copied().unwrap_or(0);
        let mut waiting: Vec<(&Linked, &Version, Mark)> = links
            .iter()
            .filter_map(|link| Some((link, link.open()?, link.mark())))
            .filter(|(link, version, mark)| (mark.folder != version.folder || mark.tries.is_some()) && had(link) < CHECKS_PER_ACCOUNT)
            // Its last answer is not acted on yet, and a new mark would lose it.
            .filter(|(_, _, mark)| mark.left.is_none())
            .collect();
        waiting.sort_by_key(|(link, version, mark)| (mark.tries.unwrap_or(0), had(link), version.on));
        for (link, version, mut mark) in waiting {
            let digest = match link.digest(version) {
                Ok(digest) => digest,
                // Stopped or shared again a moment ago: the next round reads what it is now.
                Err(_) => continue,
            };
            if mark.digest != digest || mark.tries.is_some() {
                return Some((link, digest));
            }
            // The same thing shared again.
            mark.folder = version.folder.clone();
            if let Err(e) = link.keep(&mark) {
                eprintln!("parcad shared check: {e}");
            }
        }
        None
    }

    fn check(&mut self, link: &Linked, digest: String, now: u64) -> Result<Next, String> {
        let version = link.open().ok_or("the link was closed")?;
        let before = link.mark();
        let tried = before.tries.filter(|_| before.digest == digest).unwrap_or(0);
        let mut mark = Mark { folder: version.folder.clone(), digest, tries: Some(tried + 1), left: None };
        if tried >= TRIES {
            return self.conclude(link, mark, Judgement::unsure("The check got no answer about this part in three tries."), now);
        }
        // Counted before it is asked, so a part that stops this process is not asked about for ever.
        link.keep(&mark)?;
        let question = match link.question(version) {
            Ok(question) => question,
            Err(e) => {
                eprintln!("parcad shared check: a part could not be put to the model, try {} of {TRIES}: {e}", tried + 1);
                return Ok(Next::AtOnce);
            }
        };
        match self.ask(&question, now)? {
            Asked::Judged(judgement, _) => {
                self.answered(link);
                self.conclude(link, mark, judgement, now)
            }
            Asked::Unread(why) => {
                self.answered(link);
                eprintln!("parcad shared check: no usable answer about a part, try {} of {TRIES}: {why}", tried + 1);
                Ok(Next::AtOnce)
            }
            // The try stays counted: a part that is itself the cause must not be paid for without end.
            Asked::Lost(why) => Ok(self.wait(why, now)),
            Asked::Down(why) => {
                mark.tries = Some(tried);
                link.keep(&mark)?;
                Ok(self.wait(why, now))
            }
            Asked::Spent(over) => {
                mark.tries = Some(tried);
                link.keep(&mark)?;
                self.down = None;
                self.tell_spent(over, now);
                Ok(Next::In(IDLE_S))
            }
        }
    }

    /// The service gave no answer: longer each time before it is asked again.
    fn wait(&mut self, why: String, now: u64) -> Next {
        let down = self.down.get_or_insert(Down { why: String::new(), since: now, waits: 0, until: 0, told: false });
        let minutes = WAITS_MIN[down.waits.min(WAITS_MIN.len() - 1)];
        down.waits += 1;
        down.until = now + minutes * MINUTE;
        eprintln!("parcad shared check: the model's service gives no answer ({why}); trying again in {minutes} min");
        down.why = why;
        self.tell_silence(now);
        Next::In(IDLE_S)
    }

    fn answered(&mut self, link: &Linked) {
        self.down = None;
        *self.today.1.entry(link.account.clone()).or_default() += 1;
    }

    fn ask(&mut self, question: &Question, now: u64) -> Result<Asked, String> {
        let most = question.most();
        if let Err(over) = self.money.reserve(now, most)? {
            return Ok(Asked::Spent(over));
        }
        let answer = self.model.ask(question);
        // Without tokens the reservation stands: the answer may have been written, and billed, to nobody.
        let (asked, tokens) = match answer {
            Answer::Said { text, tokens } => match Judgement::read(&text) {
                Ok(judgement) => (Asked::Judged(judgement, tokens), Some(tokens)),
                Err(e) => (Asked::Unread(e), Some(tokens)),
            },
            Answer::Declined { tokens } => (Asked::Judged(Judgement::unsure("The model declined to look at this part."), tokens), Some(tokens)),
            Answer::Nothing { why, tokens } => (Asked::Unread(why), tokens),
            Answer::Lost { why } => (Asked::Lost(why), None),
            Answer::Down { why } => (Asked::Down(why), Some(Tokens::default())),
        };
        if let Some(tokens) = tokens {
            self.money.settle(now, most, tokens.cost())?;
        }
        Ok(asked)
    }

    /// Write the answer down as what is left to do, then do it: whatever stops this process in between, the next one goes on from there.
    fn conclude(&mut self, link: &Linked, mut mark: Mark, judgement: Judgement, now: u64) -> Result<Next, String> {
        let Judgement { reason, rule, verdict } = judgement;
        mark.tries = None;
        if verdict != Verdict::Fine {
            mark.left = Some(Message::Part { slug: link.record.slug(), verdict, rule, reason, closed: false });
        }
        link.keep(&mark)?;
        self.finish(link, now);
        Ok(Next::AtOnce)
    }

    fn finish(&mut self, link: &Linked, now: u64) {
        if let Err(e) = self.act(link, now) {
            eprintln!("parcad shared check: {e}");
        }
    }

    /// Do what an answer left to do. The link is read again: its owner may have changed it while the model thought.
    fn act(&mut self, link: &Linked, now: u64) -> Result<(), String> {
        let mut mark = link.mark();
        let Some(Message::Part { slug, verdict, rule, mut reason, mut closed }) = mark.left.clone() else { return Ok(()) };
        let Some(record) = record(&link.root, &link.record.id) else { return Ok(()) };
        let link = Linked { account: link.account.clone(), root: link.root.clone(), record };
        let Some(version) = &link.record.version else {
            // Stopped, and it may be shared again as it was: the answer waits for that. The link of a deleted part never opens again.
            if link.record.project.is_none() {
                mark.left = None;
                link.keep(&mark)?;
            }
            return Ok(());
        };
        let same = version.folder == mark.folder || link.digest(version)? == mark.digest;
        let to_owner = self.to_its_owner(&reason);
        match &link.record.taken_down {
            // By this check, which may have been stopped before it wrote that down.
            Some(down) if down.why == to_owner => closed = true,
            // By a person, who needs no telling.
            Some(_) => {
                mark.left = None;
                return link.keep(&mark);
            }
            // Put back once, a link is closed by a person or not at all.
            None if verdict == Verdict::Breaks && rule == Rule::Weapon && same && !link.put_back() => {
                take_down(&self.settings.tenants, &link.record.id, Some(&to_owner))?;
                closed = true;
            }
            None => {}
        }
        mark.left = Some(Message::Part { slug: slug.clone(), verdict, rule, reason: reason.clone(), closed });
        link.keep(&mark)?;
        if !same {
            reason.push_str(CHANGED);
        }
        if self.tell(&Message::Part { slug, verdict, rule, reason, closed }, now) {
            mark.left = None;
            link.keep(&mark)?;
        }
        Ok(())
    }

    fn to_its_owner(&self, reason: &str) -> String {
        let closed = format!("An automatic check closed this link: {reason}");
        match &self.settings.contact {
            Some(contact) => format!("{closed} If that is wrong, write to {contact}."),
            None => closed,
        }
    }

    /// Whether the message got through. One that did not keeps the others back for a minute.
    fn tell(&mut self, message: &Message, now: u64) -> bool {
        if now < self.quiet_until {
            return false;
        }
        match self.developer.tell(message) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("parcad shared check: a message for the developer did not get through and is sent again later: {e}");
                self.quiet_until = now + MINUTE;
                false
            }
        }
    }

    fn tell_spent(&mut self, over: Over, now: u64) {
        let cap = if over == Over::Day { self.money.caps.day } else { self.money.caps.month };
        if self.money.told(over) || !self.tell(&Message::Spent { over, usd: usd(cap) }, now) {
            return;
        }
        if let Err(e) = self.money.tell(over) {
            eprintln!("parcad shared check: {e}");
        }
    }

    fn tell_silence(&mut self, now: u64) {
        let Some(down) = self.down.as_ref().filter(|down| !down.told && now >= down.since + SILENCE_H * HOUR) else { return };
        let message = Message::Silent { hours: (now - down.since) / HOUR, why: super::one_line(&down.why, 200) };
        if self.tell(&message, now) {
            if let Some(down) = &mut self.down {
                down.told = true;
            }
        }
    }

    /// Ask about every version shown now and act on none: for measuring the check on parts of one's own.
    pub fn rehearse(&mut self, mut judged: impl FnMut(Judged)) -> Result<(), String> {
        for link in Linked::all(&self.settings) {
            let Some(version) = link.open() else { continue };
            match self.ask(&link.question(version)?, crate::limits::unix_now())? {
                Asked::Judged(judgement, tokens) => judged(Judged {
                    slug: link.record.slug(),
                    judgement,
                    input_tokens: tokens.input,
                    output_tokens: tokens.output,
                    usd: usd(tokens.cost()),
                }),
                Asked::Unread(why) | Asked::Lost(why) => eprintln!("parcad shared check: no usable answer about {}: {why}", link.record.slug()),
                Asked::Down(why) => return Err(format!("the model's service gives no answer: {why}")),
                Asked::Spent(_) => return Err("the money set for this is spent: raise --daily-usd and --monthly-usd, or stop here".to_string()),
            }
        }
        Ok(())
    }
}

fn usd(micro: Micro) -> f64 {
    micro as f64 / 1e6
}
