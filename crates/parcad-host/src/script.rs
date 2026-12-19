//! Running a script somebody else wrote.
//!
//! The editor executes DSL scripts with `new Function` in the webview, which is
//! fine for a script a human typed into their own editor. It stops being fine
//! the moment an agent authors one: that code would run in the page, with the
//! Tauri bridge, the DOM, `fetch`, and the user's session all in reach. This
//! module is the reason the MCP server can exist at all.
//!
//! The realm here is created empty. QuickJS on its own has no `fetch`, no
//! `require`, no filesystem, and no console — those come from `quickjs-libc`,
//! which is not linked. The only host functions this file adds are in
//! [`install_native`]: arithmetic on the numbers each is handed, `readPart`,
//! which returns a saved part's source by name for `importPart` — read-only,
//! and only what `projects::read` would hand the parts list — and `readFont`,
//! the glyph table of a font file in a part's own folder. So
//! the sandbox is not a list of things that are blocked, which would need to be
//! complete to be worth anything; it is a runtime that never had them. The only
//! values a script can see are the DSL's own and its fellow parts' sources.
//!
//! Two things QuickJS *can* still do to us, and their answers:
//!
//! - **Never return.** `while (true) {}` is not an error, it is a valid program.
//!   An interrupt handler counts the interpreter's work and stops it at a
//!   budget — counted, not timed, so a part passes or fails the same way on a
//!   busy machine as on an idle one — with a generous wall-clock backstop
//!   behind it for a script whose steps are far heavier than the count assumes.
//! - **Allocate without bound.** A memory cap turns that into an exception in
//!   the script rather than an OOM in the application.
//!
//! Both are enforced by the runtime rather than checked for in the source,
//! because a scanner for hostile source is a guess and a limit is a fact.

use crate::generative;
use rquickjs::{Context, Ctx, Function, Object, Runtime};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// The DSL, bundled from `app/src/dsl.ts` at compile time by `build.rs`.
///
/// The same authoring layer the editor and `tools/run.ts` run, so a script that
/// works in one works in all three. It cannot drift: there is no committed copy
/// to go stale.
const DSL_BUNDLE: &str = include_str!(concat!(env!("OUT_DIR"), "/dsl.bundle.js"));

/// acorn and the rewrite of a project's files (`app/src/modules.ts`), bundled
/// apart by `build.rs` and evaluated only when a file must be rewritten and its
/// rewrite is not already kept ([`BODIES`]).
const MODULES_BUNDLE: &str = include_str!(concat!(env!("OUT_DIR"), "/modules.bundle.js"));

/// Enough for graphs far larger than anything the DSL produces today, and small
/// enough that a runaway allocation is the script's problem rather than ours.
const MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;

/// QuickJS polls the interrupt handler once per this many calls and loop
/// iterations (`JS_INTERRUPT_COUNTER_INIT`), so one poll is this many steps.
const STEPS_PER_POLL: u64 = 10_000;

/// The work every script may do without asking, in interpreter steps (calls
/// plus loop iterations). A script only builds a graph, so a hand-written part
/// uses a sliver of this; see docs/GOTCHAS.md, "A script's budget is counted".
pub const WORK_STEPS: u64 = 600_000_000;

/// The most a script may raise its budget to, as a multiple of [`WORK_STEPS`].
pub const MAX_WORK_MULTIPLE: u32 = 10;

/// How long a script may run by the clock before it is stopped whatever its
/// count says, per multiple of its work budget. The count sees calls and loop
/// iterations, not the arithmetic between them, so only a script whose every
/// step is unusually heavy should ever reach this.
pub const BACKSTOP: Duration = Duration::from_secs(120);

/// The clock backstop is never raised past this, whoever asks.
const MAX_BACKSTOP: Duration = Duration::from_secs(600);

/// The runner, evaluated inside the sandbox.
///
/// Deliberately mirrors `engine.ts`'s `buildGraph` and `tools/run.ts`: the DSL is
/// passed as named parameters rather than as globals, so a script cannot reach
/// anything the realm happens to be holding — including the source string and
/// the result of the previous call. Its refusals are worded for whoever caused
/// them, which here is usually a model.
const RUNNER: &str = r#"
(() => {
  const dsl = globalThis.__parcadDsl;
  const native = globalThis.__parcadNative;
  const source = globalThis.__parcadSource;
  const names = Object.keys(dsl);

  // Every file compiles with its own name, which QuickJS puts in a stack only
  // through the filename it is evaluated under: `new Function` names them all
  // `<input>` and reads no `sourceURL`.
  dsl.__parcadReadFilesWith({
    read: (part, file) => native.readFile(part ?? "", file),
    body: (part, file, text, isModule) => {
      const kept = native.keptBody(file, isModule, text);
      if (kept !== null && kept !== undefined) return kept;
      if (!globalThis.__parcadModules) native.loadModules();
      const body = globalThis.__parcadModules.readFile(file, text, isModule).body;
      native.keepBody(file, isModule, text, body);
      return body;
    },
    compile: (params, body, url) => native.compile(params, body, url),
  });
  const failed = (what, e) => {
    const failure = dsl.__parcadFailure(what, e, source);
    return JSON.stringify({ error: failure.message, line: failure.line, file: failure.file });
  };

  // Notes from a run that threw before this one must not be read as this one's.
  dsl.__parcadTakeNotes();
  let fn;
  try {
    fn = dsl.__parcadCompile(names, dsl.__parcadPartBody(dsl.__parcadFileBody(undefined, "part.js", source)), undefined, "part.js");
  } catch (e) {
    return failed("the script did not parse", e);
  }
  const [label] = dsl.__parcadLabelledPartKeys(source);
  if (label) return JSON.stringify({ error: label.message });

  dsl.__parcadReadPartsWith(native.readPart, dsl);
  dsl.__parcadReadFontsWith((file, characters, part) =>
    JSON.parse(native.readFont(file, characters, part ?? "")));
  const attempt = () => {
    dsl.__parcadTakeNotes();
    let result;
    try {
      result = fn(...names.map((n) => dsl[n]));
    } catch (e) {
      if (dsl.__parcadRunsAgain(e)) throw e;
      // QuickJS says "clearance is not initialized", with no line and no word of
      // why: a part's own `const clearance` hides parcad's above it too.
      const shadowed = e instanceof ReferenceError ? dsl.__parcadShadowedBuiltins(source, names) : [];
      if (shadowed.length) {
        return {
          failure: failed("the script threw", {
            message: dsl.__parcadShadowedBuiltinMessage(shadowed, e.message),
            stack: e.stack,
          }),
        };
      }
      return { failure: failed("the script threw", e) };
    }

    if (!(result instanceof dsl.Shape) && (typeof result !== "object" || result === null)) {
      return {
        failure: JSON.stringify({
          error: "the script must return a shape, or an object of named shapes for a part in several bodies.\nEnd it with something like:  return body.cut(hole)   or   return { base, lid }",
        }),
      };
    }

    try {
      const stacks = [];
      return { graph: dsl.build(result, undefined, stacks), stacks };
    } catch (e) {
      if (dsl.__parcadRunsAgain(e)) throw e;
      return { failure: failed("building the intent graph failed", e) };
    }
  };
  const { graph, stacks, failure } = dsl.__parcadRunPart(attempt, () => native.roomToRunAgain(), globalThis.__parcadVariant ?? undefined);
  if (failure) return failure;
  const holes = dsl.__parcadTakeHoles();
  const variants = dsl.__parcadTakeVariants();
  const notes = dsl.__parcadTakeNotes();
  return JSON.stringify({
    graph,
    lines: Array.from(graph.nodes, (_, i) => {
      const at = dsl.__parcadFrames(stacks[i]).find((frame) => frame.part === undefined);
      return at ? { line: at.line, file: at.file === "part.js" ? undefined : at.file } : null;
    }),
    notes: notes.values.length || notes.dropped ? notes : undefined,
    holes,
    variants,
  });
})()
"#;

#[derive(serde::Deserialize)]
struct Outcome {
    graph: Option<serde_json::Value>,
    #[serde(default)]
    lines: Vec<Option<NodeLine>>,
    #[serde(default)]
    notes: Option<Taken>,
    #[serde(default)]
    holes: Vec<parcad_evaluation::SizedHole>,
    #[serde(default)]
    variants: Option<parcad_evaluation::variants::Declared>,
    error: Option<String>,
}

/// What `__parcadTakeNotes` hands over: the values kept and how many the
/// cap dropped.
#[derive(serde::Deserialize)]
struct Taken {
    values: Vec<parcad_evaluation::Note>,
    #[serde(default)]
    dropped: usize,
}

/// The line of the project that made a node: of `part.js`, or of `file`.
#[derive(serde::Deserialize, Clone, Debug, PartialEq)]
pub struct NodeLine {
    pub line: u32,
    /// Another file of the project; absent for `part.js`.
    #[serde(default)]
    pub file: Option<String>,
}

/// A script's graph, and the line of the script that made each node.
#[derive(Clone)]
pub struct Script {
    pub graph: serde_json::Value,
    lines: Vec<Option<NodeLine>>,
    /// What the script reported with `note()`, for the reply to carry as
    /// requested and not measured. Absent when it noted nothing.
    pub notes: Option<parcad_evaluation::Notes>,
    /// The holes the script's hole helpers sized, with the nodes drawn at
    /// each, for the reply to measure. Beside the graph and never in it, so a
    /// part that sizes holes is one any host reads.
    pub holes: Vec<parcad_evaluation::SizedHole>,
    /// The variants the part declares and the one this graph is; `None` for a
    /// part made in one.
    pub variants: Option<parcad_evaluation::variants::Declared>,
    /// Interpreter steps the script took, measured to the nearest poll.
    pub work_steps: u64,
    /// Whether this came from [`CACHE`] rather than from running the script.
    pub reused: bool,
}

impl Script {
    /// Name the script line beside every `node N (label)` a refusal mentions,
    /// so a message about node 80 points at the line that wrote it.
    pub fn locate(&self, message: String) -> String {
        let mut out = String::with_capacity(message.len() + 16);
        let mut rest = message.as_str();
        while let Some(at) = rest.find("node ") {
            let (before, after) = rest.split_at(at + 5);
            out.push_str(before);
            let digits = after.chars().take_while(char::is_ascii_digit).count();
            let line = after[..digits]
                .parse::<usize>()
                .ok()
                .and_then(|node| self.lines.get(node).cloned().flatten());
            match (line, after[digits..].strip_prefix(" (")) {
                (Some(at), Some(label)) => {
                    out.push_str(&after[..digits]);
                    match at.file {
                        Some(file) => out.push_str(&format!(" (line {} of {file}, ", at.line)),
                        None => out.push_str(&format!(" (line {}, ", at.line)),
                    }
                    rest = label;
                }
                _ => rest = after,
            }
        }
        out.push_str(rest);
        out
    }
}

/// Run a DSL script and return the intent graph it builds.
///
/// Blocking, and meant to be: it is CPU-bound and short. Callers on an async
/// runtime hand it to a blocking thread.
pub fn build_graph(source: &str) -> Result<serde_json::Value, String> {
    build(source).map(|script| script.graph)
}

/// [`build_graph`], keeping which line made each node, within the default
/// clock backstop.
pub fn build(source: &str) -> Result<Script, String> {
    build_within(source, BACKSTOP)
}

/// [`build`] for the saved part `part`, whose folder a `text(…, { font })` reads its font from.
pub fn build_in(source: &str, part: Option<&str>) -> Result<Script, String> {
    build_part(source, part, BACKSTOP)
}

/// Why the interrupt handler stopped a script.
const RUNNING: u8 = 0;
const OVER_BUDGET: u8 = 1;
const PAST_BACKSTOP: u8 = 2;

/// What the interrupt handler reads and `scriptBudget` writes, shared because
/// the handler is owned by the runtime and the hook by the realm.
struct Meter {
    polls: AtomicU64,
    /// Steps charged by native helpers, which the interpreter never polls in.
    charged: AtomicU64,
    budget_steps: AtomicU64,
    started: Instant,
    backstop_ms: AtomicU64,
    floor: Duration,
    /// The account's cap on the backstop, which no `scriptBudget` raises.
    ceiling: Duration,
    stopped: AtomicU8,
    /// The script read the clock or `Math.random`, so its result is not a
    /// function of its source and must not be cached.
    impure: AtomicBool,
    /// The run reached an answer — a graph or the script's own error — rather
    /// than failing to start.
    finished: AtomicBool,
    /// Every saved part the script imported, with what reading it gave, so a
    /// cached result is only reused while each still reads the same.
    parts: Mutex<Vec<PartRead>>,
    /// The saved part this script is, whose folder its own fonts are in.
    part: Option<String>,
    /// Every font the script read, by part and file, with its digest.
    fonts: Mutex<Vec<FontRead>>,
    /// Every file of a project the script imported, with what reading it gave.
    files: Mutex<Vec<FileRead>>,
    /// Files of the script's own project as the caller holds them, read in
    /// place of the folder's: an edit not saved yet, or the window's tabs.
    overrides: BTreeMap<String, String>,
}

/// A part's name and what [`crate::projects::read`] gave for it.
type PartRead = (String, Result<String, String>);

/// A font's part and file, and what [`crate::fonts::digest`] gave for it.
type FontRead = ((String, String), Result<String, String>);

/// A project and one of its files, and what [`crate::projects::read_file`] gave for it.
type FileRead = ((String, String), Result<String, String>);

fn read_part(name: &str) -> Result<String, String> {
    crate::projects::read(name).map_err(|e| format!("importPart({name:?}): {e}"))
}

impl Meter {
    fn new(floor: Duration, ceiling: Duration, part: Option<String>, overrides: BTreeMap<String, String>) -> Self {
        let meter = Meter {
            polls: AtomicU64::new(0),
            charged: AtomicU64::new(0),
            budget_steps: AtomicU64::new(0),
            started: Instant::now(),
            backstop_ms: AtomicU64::new(0),
            floor: floor.min(ceiling),
            ceiling,
            stopped: AtomicU8::new(RUNNING),
            impure: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            parts: Mutex::new(Vec::new()),
            part,
            fonts: Mutex::new(Vec::new()),
            files: Mutex::new(Vec::new()),
            overrides,
        };
        meter.allow(1);
        meter
    }

    /// Let the script do `multiple` times the default work, and give the clock
    /// backstop the same multiple so a counted budget is never cut short by it.
    fn allow(&self, multiple: u32) {
        let multiple = multiple.clamp(1, MAX_WORK_MULTIPLE);
        self.budget_steps.fetch_max(WORK_STEPS * u64::from(multiple), Ordering::Relaxed);
        let backstop = (BACKSTOP * multiple).max(self.floor).min(MAX_BACKSTOP).min(self.ceiling);
        self.backstop_ms.fetch_max(backstop.as_millis() as u64, Ordering::Relaxed);
    }

    fn multiple(&self) -> u64 {
        self.budget_steps.load(Ordering::Relaxed) / WORK_STEPS
    }

    fn over_budget(&self) -> bool {
        self.steps() > self.budget_steps.load(Ordering::Relaxed)
    }

    /// Charge a native helper's work before it runs, and refuse it — as the
    /// interpreter would at its next poll — when that is past the budget.
    fn charge(&self, steps: u64) -> Result<(), String> {
        self.charged.fetch_add(steps, Ordering::Relaxed);
        if self.over_budget() {
            self.stopped.store(OVER_BUDGET, Ordering::Relaxed);
            return Err(self.refusal().unwrap_or_default());
        }
        Ok(())
    }

    fn poll(&self) -> bool {
        self.polls.fetch_add(1, Ordering::Relaxed);
        let reason = if self.over_budget() {
            OVER_BUDGET
        } else if self.started.elapsed().as_millis() as u64 > self.backstop_ms.load(Ordering::Relaxed) {
            PAST_BACKSTOP
        } else {
            return false;
        };
        self.stopped.store(reason, Ordering::Relaxed);
        true
    }

    /// Whether the run's result is a function of the source alone. A budget
    /// refusal is — the count is — but the clock backstop is not.
    fn cacheable(&self) -> bool {
        let stopped = self.stopped.load(Ordering::Relaxed);
        !self.impure.load(Ordering::Relaxed)
            && (stopped == OVER_BUDGET || (stopped == RUNNING && self.finished.load(Ordering::Relaxed)))
    }

    fn steps(&self) -> u64 {
        self.polls.load(Ordering::Relaxed) * STEPS_PER_POLL + self.charged.load(Ordering::Relaxed)
    }

    /// Whether the script could run once more and stay well inside what it
    /// may use, so a run that only traces its holes never stops a part.
    fn room_to_run_again(&self) -> bool {
        self.steps() * 3 < self.budget_steps.load(Ordering::Relaxed)
            && self.started.elapsed() * 3 < Duration::from_millis(self.backstop_ms.load(Ordering::Relaxed))
    }

    /// The refusal for a script the handler stopped, naming the fix.
    fn refusal(&self) -> Option<String> {
        match self.stopped.load(Ordering::Relaxed) {
            OVER_BUDGET => {
                let multiple = self.multiple();
                let ask = if multiple >= u64::from(MAX_WORK_MULTIPLE) {
                    format!(
                        "It is already at the most a script may ask for, scriptBudget({MAX_WORK_MULTIPLE}); \
                         do the heavy loop in fewer steps"
                    )
                } else {
                    format!(
                        "If the part genuinely computes this much — a simulation run to produce its \
                         sections — put scriptBudget({}) on the script's first line (up to {MAX_WORK_MULTIPLE}); \
                         an unbounded loop is the usual cause otherwise",
                        (multiple * 4).min(u64::from(MAX_WORK_MULTIPLE))
                    )
                };
                Some(format!(
                    "the script used its whole work budget of {} steps ({}x the default) and was stopped. \
                     Work is counted, not timed, so this fails the same way on every machine and every run. \
                     {ask}. {HOT_LOOPS}",
                    self.budget_steps.load(Ordering::Relaxed),
                    multiple,
                ))
            }
            PAST_BACKSTOP => Some(format!(
                "the script ran for more than {} s by the clock, inside its work budget, and was stopped; \
                 a single native call that long — joining, sorting or serialising millions of values — \
                 is the usual cause. Build smaller arrays, or {}",
                self.backstop_ms.load(Ordering::Relaxed) / 1000,
                if self.ceiling < MAX_BACKSTOP {
                    format!(
                        "build the part with parcad on your own machine (brew install parcad): this server \
                         stops every script at {} s",
                        self.ceiling.as_secs()
                    )
                } else {
                    format!("pass a larger timeout_s (up to {})", MAX_BACKSTOP.as_secs())
                }
            )),
            _ => None,
        }
    }
}

/// Where the refusal points a script that ran out of work.
const HOT_LOOPS: &str = "The loops generative parts spend their work in — a reaction-diffusion field, \
     an outline's self-crossings, the gaps between its parts — have native helpers that cost a \
     fraction of it: simulateReactionDiffusion, outlineCrossings, outlineGaps";

/// [`build`] with the clock backstop raised to at least `backstop` — a
/// caller's `timeout_s`, so it covers the whole call. The work budget is not
/// the caller's to raise: it belongs to the source (`scriptBudget`), so every
/// route that builds the part — MCP, the CLI, a thumbnail — agrees on it.
pub fn build_within(source: &str, backstop: Duration) -> Result<Script, String> {
    build_part(source, None, backstop)
}

/// [`build_within`] for the saved part `part` ([`build_in`]).
pub fn build_part(source: &str, part: Option<&str>, backstop: Duration) -> Result<Script, String> {
    build_with(source, part, &BTreeMap::new(), None, backstop)
}

/// [`build_part`], with `files` of the part's project read in place of what
/// is saved: the module an edit changed, or the window's open tabs; and in
/// the `variant` named, of those the part's `partParams` declares.
pub fn build_with(
    source: &str,
    part: Option<&str>,
    files: &BTreeMap<String, String>,
    variant: Option<&str>,
    backstop: Duration,
) -> Result<Script, String> {
    crate::limits::script_fits(source)?;
    // The same script in two parts can read two different fonts, and two
    // different files beside it.
    let mut keyed = part.map_or_else(|| source.to_string(), |part| format!("{part}\0{source}"));
    for (file, text) in files {
        keyed.push_str(&format!("\0{file}\0{text}"));
    }
    if let Some(variant) = variant {
        keyed.push_str(&format!("\0\0{variant}"));
    }
    let key = crate::tenant::key(&keyed);
    if let Some(known) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        crate::limits::build_reused();
        return known.map(|script| Script { reused: true, ..script });
    }
    crate::limits::script_ran();
    let ceiling = crate::tenant::current().limits.script_backstop_max.min(MAX_BACKSTOP);
    let meter = Arc::new(Meter::new(
        backstop.clamp(BACKSTOP, MAX_BACKSTOP),
        ceiling,
        part.map(str::to_string),
        files.clone(),
    ));
    let outcome = run(source, variant, &meter);
    if meter.cacheable() {
        let weight = source.len() + outcome.as_ref().map_or(0, |(_, json_len)| *json_len);
        let read = Reads {
            parts: std::mem::take(&mut *meter.parts.lock().unwrap_or_else(|e| e.into_inner())),
            fonts: std::mem::take(&mut *meter.fonts.lock().unwrap_or_else(|e| e.into_inner())),
            files: std::mem::take(&mut *meter.files.lock().unwrap_or_else(|e| e.into_inner())),
        };
        CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(&key, outcome.clone().map(|(script, _)| script), weight, read);
    }
    outcome.map(|(script, _)| script)
}

/// Run a script once, returning its result and the size of the JSON it made.
fn run(source: &str, variant: Option<&str>, meter: &Arc<Meter>) -> Result<(Script, usize), String> {
    let runtime = Runtime::new().map_err(|e| format!("could not start the script sandbox: {e}"))?;
    runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
    // Under Emscripten the engine's own call stack runs out before QuickJS's
    // measured one; this limit trips first (docs/GOTCHAS.md).
    #[cfg(target_os = "emscripten")]
    runtime.set_max_stack_size(256 * 1024);

    // The handler is polled by the interpreter, so this stops a bare
    // `while (true)` that no timeout on an outer future could reach.
    let polled = meter.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || polled.poll())));

    let context =
        Context::full(&runtime).map_err(|e| format!("could not start the script sandbox: {e}"))?;

    let json = context.with(|ctx| -> Result<String, String> {
        install_native(&ctx, meter.clone())
            .and_then(|()| watch_for_impurity(&ctx, meter.clone()))
            .map_err(|e| format!("could not start the script sandbox: {}", describe(&ctx, e)))?;
        ctx.eval::<(), _>(DSL_BUNDLE)
            .map_err(|e| format!("the bundled DSL did not load: {}", describe(&ctx, e)))?;
        // Loading the DSL is the host's work, not the script's.
        meter.polls.store(0, Ordering::Relaxed);
        meter.charged.store(0, Ordering::Relaxed);

        // The script travels as a JS string literal rather than being spliced
        // into the runner's source: a script containing a quote or a newline is
        // ordinary here, not a way to write the runner.
        let literal = |value: serde_json::Value| value.to_string();
        let assignment = format!("globalThis.__parcadSource = {}; globalThis.__parcadVariant = {};", literal(source.into()), literal(variant.into()));
        ctx.eval::<(), _>(assignment)
            .map_err(|e| format!("could not pass the script in: {}", describe(&ctx, e)))?;

        ctx.eval::<String, _>(RUNNER)
            .map_err(|e| format!("the script did not finish: {}", describe(&ctx, e)))
    });

    // The interrupt arrives as an ordinary exception, so the thrown value says
    // only "interrupted". Which limit tripped is a fact we hold, and it is the
    // one the caller needs: name the limit rather than the symptom.
    let json = json.map_err(|e| meter.refusal().unwrap_or(e))?;
    if let Some(refusal) = meter.refusal() {
        return Err(refusal);
    }
    let json_len = json.len();

    let outcome: Outcome = serde_json::from_str(&json)
        .map_err(|e| format!("the sandbox returned something unreadable: {e}"))?;

    meter.finished.store(true, Ordering::Relaxed);
    match (outcome.graph, outcome.error) {
        (Some(graph), _) => Ok((
            Script {
                graph,
                lines: outcome.lines,
                notes: outcome.notes.map(|taken| parcad_evaluation::Notes::of(taken.values, taken.dropped)),
                holes: outcome.holes,
                variants: outcome.variants,
                work_steps: meter.steps(),
                reused: false,
            },
            json_len,
        )),
        (None, Some(error)) => Err(error),
        (None, None) => Err("the sandbox returned neither a graph nor an error".into()),
    }
}

/// Every result a script reached, by its account and exact source, so asking
/// again — an export after an evaluation, a thumbnail after a save — skips the
/// interpreter. Sound because a script sees nothing but its source and the
/// DSL: the realm is empty, the budget is counted, and a run that read the
/// clock or `Math.random` is never kept ([`watch_for_impurity`]).
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache::default()));

/// At most this much graph JSON is kept; a parsed graph is a few times larger.
const CACHE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
struct Cache {
    entries: HashMap<String, (Result<Script, String>, usize, Reads)>,
    order: VecDeque<String>,
    weight: usize,
}

/// What a run read besides its source, each with what reading it gave.
struct Reads {
    parts: Vec<PartRead>,
    fonts: Vec<FontRead>,
    files: Vec<FileRead>,
}

impl Reads {
    fn still_read_the_same(&self) -> bool {
        self.parts.iter().all(|(name, read)| read_part(name) == *read)
            && self.fonts.iter().all(|((part, file), read)| crate::fonts::digest(part, file) == *read)
            && self.files.iter().all(|((part, file), read)| crate::projects::read_file(part, file) == *read)
    }
}

/// Every file's rewrite (`modules.ts`'s `readFile`), by a digest of the file's
/// path and text, so acorn runs once per version of a file in a process
/// rather than once per build of every part that imports it.
static BODIES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// At most this much rewritten source is kept; past it the whole map is dropped.
const BODIES_BYTES: usize = 16 * 1024 * 1024;

fn body_key(file: &str, is_module: bool, text: &str) -> String {
    use sha2::Digest;
    let mut hash = sha2::Sha256::new();
    hash.update(file.as_bytes());
    hash.update([0, u8::from(is_module), 0]);
    hash.update(text.as_bytes());
    hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Cache {
    fn get(&mut self, key: &str) -> Option<Result<Script, String>> {
        let (result, _, reads) = self.entries.get(key)?;
        if !reads.still_read_the_same() {
            self.remove(key);
            return None;
        }
        let result = result.clone();
        if let Some(at) = self.order.iter().position(|s| s == key) {
            let key = self.order.remove(at).expect("position is in range");
            self.order.push_back(key);
        }
        Some(result)
    }

    fn insert(&mut self, key: &str, result: Result<Script, String>, weight: usize, reads: Reads) {
        if weight > CACHE_BYTES || self.entries.contains_key(key) {
            return;
        }
        while self.weight + weight > CACHE_BYTES {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some((_, w, _)) = self.entries.remove(&oldest) {
                self.weight -= w;
            }
        }
        self.entries.insert(key.to_string(), (result, weight, reads));
        self.order.push_back(key.to_string());
        self.weight += weight;
    }

    fn remove(&mut self, key: &str) {
        if let Some((_, w, _)) = self.entries.remove(key) {
            self.weight -= w;
            self.order.retain(|s| s != key);
        }
    }
}

/// What `modules.ts` reads of one file of a project without running it: the
/// files it imports, what a module exports, and `part.js`'s own declarations.
#[derive(serde::Deserialize, Clone, Debug)]
pub struct FileSyntax {
    pub imports: Vec<FileImport>,
    pub exports: Vec<Declared>,
    #[serde(default)]
    pub declarations: Vec<Declared>,
    /// The anchors the file declares by a name written out, `.anchor("usb", frame)`.
    #[serde(default)]
    pub anchors: Vec<NameDeclared>,
    /// The variants `partParams` declares there with their names written out.
    #[serde(default)]
    pub variants: Vec<NameDeclared>,
}

/// An anchor or a variant a file declares by a literal name, and the line it is on.
#[derive(serde::Deserialize, Clone, Debug)]
pub struct NameDeclared {
    pub name: String,
    pub line: u32,
}

#[derive(serde::Deserialize, Clone, Debug)]
pub struct FileImport {
    pub file: String,
    pub line: u32,
}

/// One exported or declared name: its signature as written and where it is.
#[derive(serde::Deserialize, Clone, Debug)]
pub struct Declared {
    pub name: String,
    pub kind: String,
    pub line: u32,
    pub end: u32,
    pub signature: String,
    #[serde(default)]
    pub doc: Option<String>,
}

/// Every file's syntax read so far, by the same digest as [`BODIES`].
static SYNTAX: LazyLock<Mutex<HashMap<String, Result<FileSyntax, String>>>> = LazyLock::new(Default::default);

/// How a file of a project reads: its imports and exports, by acorn in a realm
/// of its own that runs none of the file. Kept by the file's text.
pub fn file_syntax(file: &str, text: &str, is_module: bool) -> Result<FileSyntax, String> {
    let key = body_key(file, is_module, text);
    if let Some(known) = SYNTAX.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return known.clone();
    }
    let read = read_syntax(file, text, is_module);
    let mut kept = SYNTAX.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() > 512 {
        kept.clear();
    }
    kept.insert(key, read.clone());
    read
}

fn read_syntax(file: &str, text: &str, is_module: bool) -> Result<FileSyntax, String> {
    let runtime = Runtime::new().map_err(|e| format!("could not start the script sandbox: {e}"))?;
    runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
    let started = Instant::now();
    runtime.set_interrupt_handler(Some(Box::new(move || started.elapsed() > BACKSTOP)));
    let context = Context::full(&runtime).map_err(|e| format!("could not start the script sandbox: {e}"))?;
    let json = context.with(|ctx| -> Result<String, String> {
        ctx.eval::<(), _>(MODULES_BUNDLE).map_err(|e| format!("the module reader did not load: {}", describe(&ctx, e)))?;
        let globals = ctx.globals();
        globals.set("__parcadFile", file).map_err(|e| e.to_string())?;
        globals.set("__parcadText", text).map_err(|e| e.to_string())?;
        globals.set("__parcadIsModule", is_module).map_err(|e| e.to_string())?;
        ctx.eval::<String, _>(
            r#"(() => {
              try {
                const read = globalThis.__parcadModules.readFile(__parcadFile, __parcadText, __parcadIsModule);
                const { readAnchors, readVariants } = globalThis.__parcadModules;
                return JSON.stringify({ imports: read.imports, exports: read.exports, declarations: read.declarations, anchors: readAnchors(__parcadText), variants: readVariants(__parcadText) });
              } catch (e) {
                return JSON.stringify({ error: (e.line ? `line ${e.line} of ${e.file || __parcadFile}: ` : "") + e.message });
              }
            })()"#,
        )
        .map_err(|e| describe(&ctx, e))
    })?;
    #[derive(serde::Deserialize)]
    struct Read {
        error: Option<String>,
        #[serde(flatten)]
        syntax: Option<FileSyntax>,
    }
    let read: Read = serde_json::from_str(&json).map_err(|e| format!("the module reader returned something unreadable: {e}"))?;
    match (read.error, read.syntax) {
        (Some(error), _) => Err(error),
        (None, Some(syntax)) => Ok(syntax),
        (None, None) => Err("the module reader returned nothing".to_string()),
    }
}

/// The realm's only sources of a different answer on a different run —
/// `Math.random` (QuickJS seeds it from the clock), `Date` and `performance`
/// — still work, and mark the run as not worth keeping when they are read.
const IMPURE: &str = r#"
((mark) => {
  const random = Math.random;
  Math.random = () => { mark(); return random(); };
  const RealDate = Date;
  const now = RealDate.now;
  RealDate.now = () => { mark(); return now(); };
  globalThis.Date = new Proxy(RealDate, {
    construct(target, args, newTarget) {
      if (args.length === 0) mark();
      return Reflect.construct(target, args, newTarget);
    },
    apply(target, self, args) {
      mark();
      return Reflect.apply(target, self, args);
    },
  });
  if (typeof performance === "object") {
    const clock = performance.now.bind(performance);
    const origin = performance.timeOrigin;
    globalThis.performance = {
      now() { mark(); return clock(); },
      get timeOrigin() { mark(); return origin; },
    };
  }
})
"#;

fn watch_for_impurity<'js>(ctx: &Ctx<'js>, meter: Arc<Meter>) -> rquickjs::Result<()> {
    let mark = Function::new(ctx.clone(), move || meter.impure.store(true, Ordering::Relaxed))?;
    ctx.eval::<Function, _>(IMPURE)?.call::<_, ()>((mark,))
}

/// The host functions the DSL reaches through `globalThis.__parcadNative`.
/// Each is arithmetic on the arguments it is handed, except `readPart`, which
/// reads one saved part's source and nothing else, and `readFont`, which reads
/// one font file in a part's folder into its glyph table.
/// The DSL validates arguments before calling, so these only refuse what
/// would be unsafe to run; its JavaScript twins are what a script's mistakes
/// are worded by.
fn install_native<'js>(ctx: &Ctx<'js>, meter: Arc<Meter>) -> rquickjs::Result<()> {
    let native = Object::new(ctx.clone())?;
    let m = meter.clone();
    native.set(
        "readPart",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, name: String| -> rquickjs::Result<String> {
            let read = read_part(&name);
            m.parts.lock().unwrap_or_else(|e| e.into_inner()).push((name, read.clone()));
            read.map_err(|e| throw(&ctx, e))
        })?,
    )?;

    // `part` is "" for the script's own project, or the imported part importing the file.
    let m = meter.clone();
    native.set(
        "readFile",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, part: String, file: String| -> rquickjs::Result<String> {
            if part.is_empty() {
                if let Some(text) = m.overrides.get(&file) {
                    return Ok(text.clone());
                }
            }
            let part = if part.is_empty() { m.part.clone() } else { Some(part) };
            let Some(part) = part else {
                return Err(throw(
                    &ctx,
                    "this script is not a saved part, so no file is beside it: save it as a project, put the \
                     file in its folder, and build it by its project name"
                        .to_string(),
                ));
            };
            let read = crate::projects::read_file(&part, &file);
            m.files.lock().unwrap_or_else(|e| e.into_inner()).push(((part, file), read.clone()));
            read.map_err(|e| throw(&ctx, e))
        })?,
    )?;
    native.set(
        "keptBody",
        Function::new(ctx.clone(), move |file: String, is_module: bool, text: String| -> Option<String> {
            BODIES.lock().unwrap_or_else(|e| e.into_inner()).get(&body_key(&file, is_module, &text)).cloned()
        })?,
    )?;
    native.set(
        "keepBody",
        Function::new(ctx.clone(), move |file: String, is_module: bool, text: String, body: String| {
            let mut kept = BODIES.lock().unwrap_or_else(|e| e.into_inner());
            if kept.values().map(String::len).sum::<usize>() + body.len() > BODIES_BYTES {
                kept.clear();
            }
            kept.insert(body_key(&file, is_module, &text), body);
        })?,
    )?;
    let running = meter.clone();
    native.set("roomToRunAgain", Function::new(ctx.clone(), move || running.room_to_run_again())?)?;
    native.set(
        "loadModules",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>| -> rquickjs::Result<()> {
            ctx.eval::<(), _>(MODULES_BUNDLE)
        })?,
    )?;
    // A file compiled under its own name: QuickJS gives every `new Function`
    // frame the name `<input>`, and a stack is how an error finds its file.
    native.set(
        "compile",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, params: Vec<String>, body: String, url: String| -> rquickjs::Result<Function<'js>> {
                let mut options = rquickjs::context::EvalOptions::default();
                options.global = true;
                options.strict = false;
                options.filename = Some(url);
                ctx.eval_with_options(format!("(function ({}) {{\n{body}\n}})", params.join(", ")), options)
            },
        )?,
    )?;

    // `part` is "" for the script itself, or the imported part laying the text out.
    let m = meter.clone();
    native.set(
        "readFont",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, file: String, characters: String, part: String| -> rquickjs::Result<String> {
                let part = if part.is_empty() { m.part.clone() } else { Some(part) };
                let Some(part) = part else {
                    return Err(throw(
                        &ctx,
                        format!(
                            "text's font {file:?} is read from the part's own folder, and this script is not a saved part: \
                             save it as a project, put the font in its folder, and build it by its project name"
                        ),
                    ));
                };
                let read = crate::fonts::read(&part, &file, &characters);
                let digest = read.as_ref().map(|read| read.digest.clone()).map_err(String::clone);
                m.fonts.lock().unwrap_or_else(|e| e.into_inner()).push(((part, file), digest));
                let read = read.map_err(|e| throw(&ctx, e))?;
                m.charge(read.work).map_err(|e| throw(&ctx, e))?;
                serde_json::to_string(&read.table).map_err(|e| throw(&ctx, format!("encoding a font's table: {e}")))
            },
        )?,
    )?;

    let m = meter.clone();
    native.set(
        "scriptBudget",
        Function::new(ctx.clone(), move |multiple: u32| m.allow(multiple))?,
    )?;

    // `numbers` is [width, height, dt, steps, Da, Db, then the model's own].
    let m = meter.clone();
    native.set(
        "reactionDiffusion",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, model: String, mut a: Vec<f64>, mut b: Vec<f64>, numbers: Vec<f64>|
                  -> rquickjs::Result<Vec<Vec<f64>>> {
                let kinetics = match (model.as_str(), numbers.get(6..).unwrap_or(&[])) {
                    ("gierer-meinhardt", &[rho, kappa, da, db, sa, sb]) => {
                        generative::Kinetics::GiererMeinhardt { rho, kappa, decay: [da, db], source: [sa, sb] }
                    }
                    ("gray-scott", &[feed, kill]) => generative::Kinetics::GrayScott { feed, kill },
                    _ => return Err(throw(&ctx, format!("reactionDiffusion: bad arguments for {model:?}"))),
                };
                let (width, height) = (numbers[0] as usize, numbers[1] as usize);
                let (dt, steps) = (numbers[2], numbers[3]);
                let cells = width * height;
                if cells == 0 || a.len() != cells || b.len() != cells || !(steps >= 0.0) {
                    return Err(throw(&ctx, "reactionDiffusion: fields must match their size".into()));
                }
                let steps = steps as u64;
                m.charge(steps.saturating_mul(cells as u64)).map_err(|e| throw(&ctx, e))?;
                generative::reaction_diffusion(
                    kinetics, width, height, &mut a, &mut b, [numbers[4], numbers[5]], dt, steps,
                );
                Ok(vec![a, b])
            },
        )?,
    )?;

    let m = meter.clone();
    native.set(
        "outlineCrossings",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, points: Vec<Vec<f64>>| -> rquickjs::Result<Vec<Vec<u32>>> {
                let points = plane_points(&ctx, &points)?;
                let (pairs, work) = generative::outline_crossings(&points);
                m.charge(work).map_err(|e| throw(&ctx, e))?;
                Ok(pairs.into_iter().map(Vec::from).collect())
            },
        )?,
    )?;

    let m = meter;
    native.set(
        "outlineGaps",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, points: Vec<Vec<f64>>, ignore_within: f64, up_to: f64|
                  -> rquickjs::Result<Vec<f64>> {
                let points = plane_points(&ctx, &points)?;
                let (gaps, work) = generative::outline_gaps(&points, ignore_within, up_to);
                m.charge(work).map_err(|e| throw(&ctx, e))?;
                Ok(gaps)
            },
        )?,
    )?;
    ctx.globals().set("__parcadNative", native)
}

fn plane_points(ctx: &Ctx<'_>, points: &[Vec<f64>]) -> rquickjs::Result<Vec<[f64; 2]>> {
    points
        .iter()
        .map(|p| match p.as_slice() {
            &[x, y] => Ok([x, y]),
            _ => Err(throw(ctx, "an outline point is [x, y]".into())),
        })
        .collect()
}

fn throw(ctx: &Ctx<'_>, message: String) -> rquickjs::Error {
    rquickjs::Exception::throw_message(ctx, &message)
}

/// Every name the bundled DSL hands a script, and the methods of the classes
/// among them.
///
/// Deliberately taken from the *running* bundle rather than from the
/// TypeScript: it is the second reading that `docs.rs` checks its generated
/// reference against, and two readings of one source is the whole point. It is
/// also the list `editor_types.rs` declares, so what another editor offers is
/// what `new Function` binds rather than what a parser thought it saw.
#[derive(serde::Deserialize)]
pub struct Surface {
    pub exports: Vec<String>,
    pub methods: std::collections::BTreeMap<String, Vec<String>>,
}

pub fn surface() -> Result<Surface, String> {
    const NAMES: &str = r#"
(() => {
  const dsl = globalThis.__parcadDsl;
  const methods = {};
  for (const name of Object.keys(dsl)) {
    const value = dsl[name];
    const own = typeof value === "function" && value.prototype
      ? Object.getOwnPropertyNames(value.prototype) : [];
    // A plain function's prototype carries nothing but its constructor.
    if (own.length > 1) methods[name] = own;
  }
  return JSON.stringify({ exports: Object.keys(dsl), methods });
})()
"#;

    let runtime = Runtime::new().map_err(|e| format!("could not start the script sandbox: {e}"))?;
    let context =
        Context::full(&runtime).map_err(|e| format!("could not start the script sandbox: {e}"))?;
    let json = context.with(|ctx| -> Result<String, String> {
        ctx.eval::<(), _>(DSL_BUNDLE)
            .map_err(|e| format!("the bundled DSL did not load: {}", describe(&ctx, e)))?;
        ctx.eval::<String, _>(NAMES)
            .map_err(|e| format!("reading the DSL's exports: {}", describe(&ctx, e)))
    })?;
    serde_json::from_str(&json).map_err(|e| format!("the export list was unreadable: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GRAPH_FEATURES` in dsl.ts and `envelope::FEATURES` are one list kept
    /// in two languages: every id the DSL can stamp is one this host reads,
    /// and every id the host reads is one the DSL stamps when it is used.
    #[test]
    fn every_graph_feature_is_stamped_and_read() {
        let triangle = "[[0, 0], [10, 0], [0, 10]]";
        let cases = [
            ("section-curves", "return extrude([[0, 0], [10, 0], { through: [7.07, 7.07] }, [0, 10]], 2);".to_owned()),
            (
                "fitted-sections",
                "const p = []; for (let i = 0; i < 12; i++) { const a = i * Math.PI / 6; p.push([5 * Math.cos(a), 5 * Math.sin(a)]); }\n\
                 return extrude([{ fit: p, tolerance: 0.01 }], 2);"
                    .to_owned(),
            ),
            ("inset-sections", format!("return extrude(inset({triangle}, 1), 2);")),
            ("sweep-spline", "return pipe({ spline: [[0, 0, 0], [30, 20, 0], [60, 0, 0]] }, 4);".to_owned()),
            ("loft-point", format!("return loft([{{ z: 0, outline: {triangle} }}, {{ z: 10, point: [3, 3] }}]);")),
            (
                "bspline-knots",
                "return extrude([[0, 0], { bspline: [[3, 5], [7, 5]], degree: 3, knots: [0, 0, 0, 0, 1, 1, 1, 1] }, [10, 0], [5, -5]], 2);"
                    .to_owned(),
            ),
            (
                "held-curves",
                "return extrude([{ curve: (t) => [5 * Math.cos(t), 5 * Math.sin(t)], from: 0, to: Math.PI, tolerance: 0.01 }], 2);"
                    .to_owned(),
            ),
            (
                "loft-wall",
                "const ring = (r) => { const p = []; for (let i = 0; i < 24; i++) { const a = i * Math.PI / 12; p.push([r * Math.cos(a), r * Math.sin(a)]); } return [{ fit: p, tolerance: 0.01 }]; };\n\
                 return loft([{ z: 0, outline: ring(20) }, { z: 30, outline: ring(15) }], { wall: 2 });"
                    .to_owned(),
            ),
            (
                "surfaces",
                "return surfaceExtrude([[0, 0], { through: [5, 3] }, [10, 0]], 5).thicken(1);".to_owned(),
            ),
            (
                "expect-range",
                "return box(10, 10, 10).edges(\"|Z\").expect({ atLeast: 1 }).fillet(1);".to_owned(),
            ),
            (
                "part-checks",
                "return { top: box(10, 10, 2), stack: cylinder(3, 5).at(0, 0, 4), checks: [{ clear: [\"top\", \"stack\"], atLeast: 0.2 }] };"
                    .to_owned(),
            ),
            (
                "reference-bodies",
                "return { top: box(10, 10, 2), stack: cylinder(3, 5).at(0, 0, 4).reference() };".to_owned(),
            ),
            (
                "print-orientation",
                "return { top: box(10, 10, 2).printedUp(\"-z\"), base: box(10, 10, 5).at(0, 0, -4) };".to_owned(),
            ),
            (
                "part-brief",
                "brief({ envelope: [95, 70, 16], budgetCm3: 12 });\nreturn box(10, 10, 10);".to_owned(),
            ),
            (
                "query-not",
                "return box(10, 10, 10).fillet(1, { dihedral: \"convex\", not: { parallel: \"z\" } });".to_owned(),
            ),
            (
                "request-checks",
                "return { plate: box(80, 50, 6), checks: [{ holes: { diameter: 6, count: 4 } }] };".to_owned(),
            ),
            (
                "motion-checks",
                "return { base: box(40, 40, 5), lid: box(40, 40, 3).at(0, -42, 1.5), checks: [{ turns: { body: \"lid\", about: \"x\", at: [0, -21, 3], degrees: [0, 180] }, clearOf: [\"base\"], atLeast: 0.5 }] };"
                    .to_owned(),
            ),
            (
                "mechanism",
                "return { base: box(40, 40, 5), lever: box(30, 6, 4).at(15, 0, 10), slider: box(6, 6, 6).at(34, 0, 3), \
                 mechanism: { lever: { turns: { about: \"y\", at: [0, 0, 10], degrees: [0, -18] } }, slider: { slides: { along: \"x\", mm: [0, 5] } } }, \
                 checks: [{ moves: \"all\", atLeast: 0.3 }] };"
                    .to_owned(),
            ),
            ("shell-corners", "return box(10, 10, 10).shell(1, { corners: \"sharp\" });".to_owned()),
            ("inset-past-axis", "return revolve([[0, 0], [10, 0], [10, 20], [0, 20]], { wall: 1 });".to_owned()),
            (
                "body-process",
                "return { top: box(10, 10, 2).made(sheet(2)), magnet: cylinder(3, 2).at(0, 0, 2).bought(\"magnet\") };".to_owned(),
            ),
            (
                "bridge-holes",
                "return box(20, 20, 8).at(0, 0, 4).cut(cylinder(3.25, 3.5).at(0, 0, 1.75), cylinder(1.7, 10).at(0, 0, 4)).bridgeHoles();".to_owned(),
            ),
            ("overhang-angle", "brief({ overhangFromBedDeg: 30 });\nreturn box(10, 10, 10);".to_owned()),
            (
                "teardrop-holes",
                "return box(20, 12, 16).at(0, 0, 8).cut(cylinder(2.25, 22).rotate(\"y\", 90).at(0, 0, 8)).teardropHoles();".to_owned(),
            ),
            (
                "split-at",
                "const [under, over] = union(box(6, 6, 20).at(-12, 0, 10), box(6, 6, 20).at(12, 0, 10), box(30, 6, 4).at(0, 0, 22)).splitAt(20); const [left, right] = under.pieces(2); return { over, left, right };".to_owned(),
            ),
            ("chamfer-legs", "return box(20, 20, 6).at(0, 0, 3).edges(\"<Z\").chamfer(1.2, { face: \"-z\", other: 0.4 });".to_owned()),
            (
                "stated-asymmetry",
                "brief({ asymmetric: \"the left screw clears the cable\" });\nreturn box(10, 10, 10);".to_owned(),
            ),
            (
                "teardrop-holes-on",
                "return box(20, 12, 16).at(0, 0, 8).cut(cylinder(2.25, 22).rotate(\"y\", 90).at(0, 0, 8).tag(\"pin\")).teardropHoles({ on: \"pin\" });".to_owned(),
            ),
            (
                "bridge-holes-on",
                "return box(20, 20, 8).at(0, 0, 4).cut(cylinder(3.25, 3.5).at(0, 0, 1.75), cylinder(1.7, 10).at(0, 0, 4).tag(\"bolt\")).bridgeHoles({ on: \"bolt\" });".to_owned(),
            ),
            ("anchors", "const b = box(10, 10, 10); return b.anchor(\"top\", b.face(\"+z\"));".to_owned()),
            (
                "printed-together",
                "return { keychain: printedTogether({ base: box(20, 20, 2), logo: box(8, 8, 1).at(0, 0, 1.5) }) };".to_owned(),
            ),
        ];
        let stamped: Vec<&str> = cases.iter().map(|(id, _)| *id).collect();
        assert_eq!(stamped, parcad_core::envelope::FEATURES, "the host's feature list and this table differ");
        for (id, source) in &cases {
            let graph = build_graph(source).unwrap_or_else(|e| panic!("{id}: {e}"));
            let requires: Vec<&str> = graph["requires"]
                .as_array()
                .unwrap_or_else(|| panic!("{id}: the graph requires nothing: {graph}"))
                .iter()
                .filter_map(|r| r["feature"].as_str())
                .collect();
            assert!(requires.contains(id), "{id} was not stamped: {requires:?}");
            parcad_core::envelope::parse_doc(graph.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        let plain = build_graph(&format!("return extrude({triangle}, 2).cut(box(1, 1, 9));")).unwrap();
        assert!(plain.get("requires").is_none(), "a graph using nothing new requires nothing: {plain}");
    }

    /// `note()` is the one channel out of the sandbox for a number the
    /// script computed: kept beside the graph, capped with the excess
    /// counted, and never on the graph itself.
    #[test]
    fn notes_come_back_beside_the_graph_and_truncate_with_a_count() {
        let script = "note(\"mouth 2€\", 23.75);\nnote(\"mouths\", [13.85, 15.05]);\nnote(\"finish\", \"PETG\");\nreturn box(10, 10, 10);";
        let built = build(script).expect("builds");
        let notes = built.notes.as_ref().expect("noted");
        assert_eq!(notes.source, "from the script, not measured");
        let values: Vec<(&str, &serde_json::Value)> = notes.values.iter().map(|n| (n.label.as_str(), &n.value)).collect();
        assert_eq!(
            values,
            [
                ("mouth 2€", &serde_json::json!(23.75)),
                ("mouths", &serde_json::json!([13.85, 15.05])),
                ("finish", &serde_json::json!("PETG")),
            ]
        );
        assert_eq!(notes.dropped, 0);
        assert!(built.graph.get("notes").is_none(), "a note is not part of the graph");
        assert!(build("return box(1, 1, 1);").expect("builds").notes.is_none(), "nothing noted, nothing carried");

        let many = "for (let i = 0; i < 50; i++) note(`n${i}`, i);\nreturn box(1, 1, 1);";
        let notes = build(many).expect("builds").notes.expect("noted");
        assert_eq!((notes.values.len(), notes.dropped), (40, 10));
        let long = "note(\"a\", \"x\".repeat(1990));\nnote(\"b\", \"y\".repeat(100));\nnote(\"c\", 1);\nreturn box(1, 1, 1);";
        let notes = build(long).expect("builds").notes.expect("noted");
        let labels: Vec<&str> = notes.values.iter().map(|n| n.label.as_str()).collect();
        assert_eq!((labels, notes.dropped), (vec!["a", "c"], 1), "the cap is on characters, and a short note still fits after a long one is dropped");
        let error = build("note(3, 4); return box(1, 1, 1);").err().expect("refused");
        assert!(error.contains("note() takes a label first"), "{error}");
        let error = build("note(\"x\", { y: 1 }); return box(1, 1, 1);").err().expect("refused");
        assert!(error.contains("takes a finite number, a string or a list of numbers"), "{error}");
        // A run that threw leaves nothing for the next run to pick up.
        build("note(\"stale\", 1); throw new Error(\"no\");").err().expect("threw");
        assert!(build("return box(2, 2, 2);").expect("builds").notes.is_none());
    }

    /// The claim this module exists to make. Asserted rather than described,
    /// because "there is no filesystem in there" is exactly the kind of belief
    /// that survives being false.
    #[test]
    fn the_realm_has_nothing_worth_reaching() {
        for name in [
            "fetch",
            "require",
            "process",
            "globalThis.process",
            "XMLHttpRequest",
            "WebSocket",
            "importScripts",
            "console",
            "window",
            "document",
            "localStorage",
            "__TAURI__",
            "__TAURI_INTERNALS__",
            "Deno",
            "Bun",
        ] {
            let source = format!("return typeof ({name}) !== 'undefined' ? box(1,1,1) : 0;");
            let error =
                build_graph(&source).expect_err(&format!("{name} is reachable in the sandbox"));
            // Reaching a *missing* global throws a ReferenceError; the script
            // failing to return a shape means the typeof was "undefined".
            assert!(
                error.contains("must return a shape"),
                "{name}: unexpected failure {error}"
            );
        }
    }

    #[test]
    fn a_script_builds_the_same_graph_the_editor_would() {
        let graph = build_graph(
            "const plate = box(80, 60, 8).tag(\"plate\");\n\
             const hole = cylinder(3, 40);\n\
             return plate.cut(hole);",
        )
        .expect("the script should build");

        assert_eq!(graph["units"], "mm");
        let tags: Vec<_> = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n.get("tag").and_then(|t| t.as_str()))
            .collect();
        assert!(tags.contains(&"plate"), "graph lost its tags: {graph}");
    }

    #[test]
    fn an_endless_script_is_stopped_rather_than_waited_for() {
        let error = build_graph("while (true) {}").expect_err("an endless loop should be stopped");
        assert!(
            error.contains("whole work budget of 600000000 steps")
                && error.contains("scriptBudget(4)")
                && error.contains("unbounded loop"),
            "unhelpful refusal: {error}"
        );
    }

    /// The point of counting: the same source takes the same number of steps
    /// on every run, so it passes or fails the same way however busy the machine.
    #[test]
    fn work_is_counted_the_same_on_every_run() {
        let script = "let s = 0;\nfor (let i = 0; i < 2000000; i++) s += Math.sqrt(i);\nreturn box(1, 1, 1);";
        let fresh = || run(script, None, &Arc::new(Meter::new(BACKSTOP, MAX_BACKSTOP, None, BTreeMap::new()))).expect("builds").0.work_steps;
        let first = fresh();
        assert!(first >= 2_000_000, "{first}");
        for _ in 0..3 {
            assert_eq!(fresh(), first);
        }
        assert_eq!(build("return box(1, 1, 1);").expect("builds").work_steps, 0);
    }

    /// Past the default only with `scriptBudget`, which the source carries, so
    /// every route that builds the part agrees; a caller's clock cannot buy work.
    #[test]
    fn a_script_asks_for_more_work_in_its_own_source() {
        let heavy = "for (let i = 0; i < 400000000; i++) {}\nreturn box(1, 1, 1);";
        let Err(error) = build_within(heavy, Duration::from_secs(600)) else {
            panic!("past the default budget");
        };
        assert!(error.contains("1x the default"), "{error}");
        let used = build(&format!("scriptBudget(2);\n{heavy}")).expect("a raised budget covers it").work_steps;
        assert!(used > WORK_STEPS && used <= 2 * WORK_STEPS, "{used}");

        let refused = build_graph("scriptBudget(11);\nreturn box(1, 1, 1);").expect_err("past the most");
        assert!(refused.contains("from 1 to 10") && refused.contains("at line 1"), "{refused}");
        let meter = Meter::new(BACKSTOP, MAX_BACKSTOP, None, BTreeMap::new());
        meter.allow(1000);
        assert_eq!(meter.multiple(), u64::from(MAX_WORK_MULTIPLE));
    }

    /// The editor runs the helpers' JavaScript twins; the sandbox runs Rust.
    /// A part must be the same part in both, so the answers must match to the bit.
    #[test]
    fn native_helpers_give_the_same_bits_as_their_javascript() {
        let script = r#"
let s = 7;
const rand = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
const n = 100;
const noise = Array.from({ length: n }, () => 1 + 0.1 * (rand() - 0.5));
const ring = Array.from({ length: 180 }, (_, i) => {
  const t = (2 * Math.PI * i) / 180;
  return [30 * Math.sin(t) + rand(), 15 * Math.sin(2 * t) + rand()];
});
const run = () => [
  simulateReactionDiffusion({ model: "gierer-meinhardt", size: n, a: noise, b: noise.map((v) => 2 - v),
    diffusion: [0.3, 60], dt: 0.2 / 60, steps: 3000, kappa: 0.05, decay: [1, 1.2], source: [0.01, 0] }),
  simulateReactionDiffusion({ model: "gray-scott", size: [10, 10], a: noise, b: noise.map((v) => (v - 0.9) * 2),
    diffusion: [0.2, 0.1], dt: 1, steps: 200, feed: 0.037, kill: 0.06 }),
  outlineCrossings(ring),
  outlineGaps(ring, { ignoreWithin: 5 }),
  outlineGaps(ring, { ignoreWithin: 0, upTo: 4 }),
];
const native = run();
const saved = globalThis.__parcadNative;
globalThis.__parcadNative = undefined;
const script = run();
globalThis.__parcadNative = saved;
const flat = (v) => JSON.stringify(v, (_, x) => (typeof x === "number" ? [x].map(String)[0] + ":" + Object.is(x, -0) : x));
if (flat(native) !== flat(script)) throw new Error("native and script disagree");
if (native[2].length === 0) throw new Error("the test outline should cross itself");
return box(1, 1, 1);
"#;
        build(script).expect("both routes agree");
    }

    #[test]
    fn native_work_is_charged_and_cannot_be_caught() {
        let cheap = "simulateReactionDiffusion({ model: 'gray-scott', size: 100, a: Array(100).fill(1), \
                     b: Array(100).fill(0), diffusion: [0.2, 0.1], dt: 1, steps: 1000, feed: 0.03, kill: 0.06 });\n\
                     return box(1, 1, 1);";
        let used = build(cheap).expect("builds").work_steps;
        assert!((100_000..200_000).contains(&used), "{used}");

        let spent = "try {\n  simulateReactionDiffusion({ model: 'gray-scott', size: 100, a: Array(100).fill(1), \
                     b: Array(100).fill(0), diffusion: [0.2, 0.1], dt: 1, steps: 7000000, feed: 0.03, kill: 0.06 });\n\
                     } catch (e) {}\nreturn box(1, 1, 1);";
        let started = Instant::now();
        let error = build_graph(spent).expect_err("past the budget, charged before it runs");
        assert!(started.elapsed() < Duration::from_secs(2), "the work ran: {:?}", started.elapsed());
        assert!(error.contains("whole work budget") && error.contains("scriptBudget(4)"), "{error}");
    }

    #[test]
    fn the_same_source_is_run_once() {
        let script = "// the_same_source_is_run_once\nlet s = 0;\nfor (let i = 0; i < 3000000; i++) s += i;\nreturn box(1, 1, 1).at(s % 7, 0, 0);";
        let first = build(script).expect("builds");
        assert!(!first.reused);
        let started = Instant::now();
        let second = build(script).expect("builds");
        assert!(second.reused && started.elapsed() < Duration::from_millis(5), "{:?}", started.elapsed());
        assert_eq!(second.graph, first.graph);
        assert_eq!(second.work_steps, first.work_steps);

        let refused = "// kept too\nwhile (true) {}";
        let error = build_graph(refused).expect_err("over budget");
        let started = Instant::now();
        assert_eq!(build_graph(refused).expect_err("still over budget"), error);
        assert!(started.elapsed() < Duration::from_millis(5), "a budget refusal is a fact of the source");
    }

    /// A script that reads the clock or the random generator is not a function
    /// of its source, so it is run again every time — and those still work.
    #[test]
    fn a_script_that_reads_the_clock_or_chance_is_never_reused() {
        for read in [
            "Math.random()",
            "Date.now()",
            "new Date().getTime()",
            "Date().length",
            "performance.now()",
            "performance.timeOrigin",
        ] {
            let script = format!("const x = {read};\nif (!(x > 0)) throw new Error('no value');\nreturn box(1, 1, 1);");
            build(&script).unwrap_or_else(|e| panic!("{read}: {e}"));
            assert!(!build(&script).expect("builds").reused, "{read} was reused");
        }
        let fixed = "class Day extends Date {}\n\
                     const d = new Day(2020, 0, 1);\n\
                     if (!(d instanceof Date) || new Date(0).getTime() !== 0 || Date.UTC(2020, 0) <= 0) throw new Error('Date broke');\n\
                     return box(1, 1, 1);";
        build(fixed).expect("a fixed date is ordinary");
        assert!(build(fixed).expect("builds").reused, "a fixed date is a function of the source");
    }

    #[test]
    fn the_clock_backstop_names_itself() {
        let meter = Meter::new(BACKSTOP, MAX_BACKSTOP, None, BTreeMap::new());
        assert!(!meter.poll());
        meter.backstop_ms.store(0, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(2));
        assert!(meter.poll());
        let refusal = meter.refusal().expect("stopped");
        assert!(refusal.contains("by the clock") && refusal.contains("timeout_s"), "{refusal}");
    }

    #[test]
    fn a_script_that_returns_nothing_is_told_what_to_write() {
        let error = build_graph("const a = box(1,1,1);").expect_err("no shape was returned");
        assert!(
            error.contains("return body.cut(hole)"),
            "unhelpful refusal: {error}"
        );
    }

    /// The line arithmetic depends on how QuickJS wraps `new Function`; this
    /// goes red if that ever changes, rather than every line being off by one.
    #[test]
    fn an_error_names_the_line_of_the_script_that_caused_it() {
        let threw = build_graph("const a = 1;\nconst b = 2;\nnope();\nreturn box(1,1,1);")
            .expect_err("nope is not defined");
        assert!(threw.contains("at line 3:") && threw.contains("3 | nope();"), "{threw}");

        let refused = build_graph("const a = 1;\n\nreturn box(1,1,1).fillet(1, {});")
            .expect_err("an empty edge query");
        assert!(refused.contains("at line 3:"), "a DSL refusal points at the calling line: {refused}");

        let unparsed = build_graph("const a = 1;\nreturn box(1,1;").expect_err("does not parse");
        assert!(unparsed.contains("at line 2:"), "{unparsed}");
    }

    #[test]
    fn a_kernel_message_is_told_which_line_made_each_node() {
        let script = build("const plate = box(80, 60, 8);\nconst hole = cylinder(3, 40);\n\nreturn plate.cut(hole).tag(\"body\");")
            .expect("builds");
        let located = script.locate("node 2 (body) subtracts node 1 (untagged), and node 9 (x)".into());
        assert_eq!(
            located,
            "node 2 (line 4, body) subtracts node 1 (line 2, untagged), and node 9 (x)"
        );
    }

    /// A part runs inside a block of its own, so its `const clearance` shadows
    /// parcad's instead of failing to parse; the coin-holder session lost a
    /// build to that, and every new export used to break saved parts the same
    /// way. Reading parcad's `clearance` above the part's own is a
    /// ReferenceError QuickJS words as "clearance is not initialized", with no
    /// line, so the refusal names the declaration that hides it.
    #[test]
    fn a_part_may_name_a_local_after_a_builtin() {
        let built = build("const coin = 23.25;\nconst clearance = 0.6;\nreturn box(coin + clearance, 10, 10);")
            .expect("a local may shadow a DSL name");
        assert!(!built.graph.is_null());

        let error = build("const coin = 23.25;\nconst clearance = clearance(\"M5\");\nreturn box(10, 10, clearance);")
            .err()
            .expect("clearance is read before the script's own is set");
        // QuickJS puts no line on an uninitialised read, a plain variable's included.
        assert!(error.starts_with("the script threw"), "{error}");
        assert!(error.contains("This script declares its own `clearance`, which hides parcad's for the whole script"), "{error}");
    }

    /// `checks: [...]` as a statement is a label: the list is built and
    /// dropped, and the part used to build with no checks and no word of it.
    /// A Haiku 5.5 field run wrote it that way before `return part;`.
    #[test]
    fn checks_written_as_a_label_is_refused_with_the_fix() {
        let error = build("const part = box(10, 10, 10);\nchecks: [{ size: { is: [10, 10, 10] } }];\nreturn part;")
            .err()
            .expect("the label drops the checks");
        assert!(error.starts_with("`checks:` at line 2 is a JavaScript label"), "{error}");
        assert!(error.contains("return { part, checks: [...] }"), "{error}");

        let kept = build(
            "// checks: [1] in a comment, \"checks:\" in a string\nconst s = \"checks: [1]\";\nreturn {\n  part: box(10, 10, 10),\n  checks: [\n    { size: { is: [10, 10, 10] } },\n  ],\n};",
        )
        .expect("the key of the returned object is not a label");
        assert_eq!(kept.graph["checks"], serde_json::json!([{ "size": { "is": [10, 10, 10] } }]));
    }

    /// An error is read at the moment of need; the selector refusal names
    /// the tool that parses one without building anything, and only here,
    /// where that tool exists.
    #[test]
    fn a_selector_refusal_names_check_selector_with_the_selector() {
        let error = build("return box(20, 20, 20).edges(\">Z and not |Z\").fillet(1);")
            .err()
            .expect("not is not in the grammar");
        assert!(error.contains("invalid edge-selector term \"not |Z\""), "{error}");
        assert!(
            error.contains("check_selector with selector: \">Z and not |Z\" parses one without building anything."),
            "{error}"
        );
    }

    /// Overpass's own glyphs with CFF outlines (app/fonts/cubic-fixture.py).
    const CUBIC_FIXTURE: &[u8] = include_bytes!("../../../eval/scripts/cubic-fixture.otf");

    fn cubic_entries(graph: &serde_json::Value) -> usize {
        graph["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter_map(|node| node["profile"].as_array())
            .flatten()
            .filter(|entry| entry["bezier"].as_array().is_some_and(|poles| poles.len() == 2))
            .count()
    }

    #[test]
    fn a_part_lays_out_the_font_in_its_own_folder_and_builds_again_when_the_file_changes() {
        crate::projects::tests::scoped(|root| {
            let script = "return text(\"AVo\", 10, 2, { font: \"Fixture.otf\" });";
            crate::projects::write("Labels/plate", script).expect("a scratch parts folder");
            let missing = build_in(script, Some("Labels/plate")).err().expect("no font in the folder yet");
            assert!(missing.contains("text's font \"Fixture.otf\" is not in"), "{missing}");
            assert!(missing.contains("put the .ttf or .otf file there"), "{missing}");

            std::fs::write(root.join("Labels/plate.parcad/Fixture.otf"), CUBIC_FIXTURE).expect("the font beside part.js");
            let built = build_in(script, Some("Labels/plate")).expect("builds once the font is there");
            assert!(!built.reused, "a font that was missing is read again");
            assert!(cubic_entries(&built.graph) > 0, "a CFF font's curves are cubic beziers");
            assert!(build_in(script, Some("Labels/plate")).expect("builds").reused, "the same file reuses the build");

            std::fs::write(root.join("Labels/plate.parcad/Fixture.otf"), b"<svg/>").expect("replaced");
            let broken = build_in(script, Some("Labels/plate")).err().expect("not a font any more");
            assert!(broken.contains("is not a TrueType or OpenType font"), "{broken}");

            std::fs::write(root.join("Labels/plate.parcad/Fixture.otf"), CUBIC_FIXTURE).expect("restored");
            let lacking = build_in("return text(\"AVx\", 10, 2, { font: \"Fixture.otf\" });", Some("Labels/plate"))
                .err()
                .expect("the fixture draws no x");
            assert!(lacking.contains("text has no glyph for \"x\" (U+0078) in Fixture.otf"), "{lacking}");

            let unsaved = build(script).err().expect("a script sent whole has no folder");
            assert!(unsaved.contains("this script is not a saved part"), "{unsaved}");
        });
    }

    #[test]
    fn an_imported_part_reads_the_font_in_its_own_folder() {
        crate::projects::tests::scoped(|root| {
            crate::projects::write("Labels/tag", "return text(\"VA\", 6, 1, { font: \"Tag.otf\" });").expect("saved");
            std::fs::write(root.join("Labels/tag.parcad/Tag.otf"), CUBIC_FIXTURE).expect("the tag's own font");
            crate::projects::write("plate", "return box(40, 20, 3).union(importPart(\"Labels/tag\").at(0, 0, 2));").expect("saved");
            let built = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).expect("the tag's font is beside the tag");
            assert!(cubic_entries(&built.graph) > 0);
        });
    }

    const SPACER: &str = "const p = partParams({ od: 8, height: 10 });\n\
                          note(\"height\", p.height);\n\
                          return cylinder(p.od / 2, p.height).tag(\"spacer\");";

    #[test]
    fn an_imported_part_takes_the_importer_s_values_and_reports_the_importer_s_line() {
        crate::projects::tests::scoped(|_| {
            crate::projects::write("Fasteners/spacer", SPACER).expect("a scratch parts folder");
            let script = build(
                "const plate = box(40, 20, 4);\n\
                 const tall = importPart(\"Fasteners/spacer\", { height: 12 });\n\
                 return plate.union(tall.at(0, 0, 8), importPart(\"Fasteners/spacer\").at(10, 0, 7));",
            )
            .expect("builds");
            let heights: Vec<f64> = script.graph["nodes"]
                .as_array()
                .expect("nodes")
                .iter()
                .filter(|node| node["op"] == "cylinder")
                .map(|node| node["h"].as_f64().expect("a height"))
                .collect();
            assert_eq!(heights, [12.0, 10.0]);
            let cylinder = script.graph["nodes"]
                .as_array()
                .expect("nodes")
                .iter()
                .position(|node| node["op"] == "cylinder")
                .expect("a cylinder");
            assert_eq!(script.lines[cylinder].as_ref().map(|at| at.line), Some(2), "made inside the import, reported at its call");
            let notes = serde_json::to_string(&script.notes).expect("notes");
            assert!(notes.contains("Fasteners/spacer: height"), "{notes}");
        });
    }

    const PLATE_LIB: &str = "// shared by the plate's bodies\n\
        /** A plate with a hole through its middle. */\n\
        export function plate(w, d, t = 3) {\n\
          return box(w, d, t).cut(cylinder(2, t + 2));\n\
        }\n\
        export const W = 40, D = 30;\n";

    #[test]
    fn a_project_s_part_imports_a_module_beside_it() {
        crate::projects::tests::scoped(|_| {
            crate::projects::write("plate", "import { plate, W, D } from \"./lib.js\";\nreturn plate(W, D);").unwrap();
            crate::projects::write_file("plate", "lib.js", PLATE_LIB).unwrap();
            let script = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).expect("builds");
            let nodes = script.graph["nodes"].as_array().expect("nodes");
            assert_eq!(nodes[0]["size"]["x"], 40.0);
            let cylinder = nodes.iter().position(|node| node["op"] == "cylinder").expect("a cylinder");
            assert_eq!(
                script.lines[cylinder],
                Some(NodeLine { line: 4, file: Some("lib.js".into()) }),
                "made by the module's line, in the module"
            );

            // An edit to the module the build reads is a different build: the cache re-reads it.
            crate::projects::write_file("plate", "lib.js", &PLATE_LIB.replace("W = 40", "W = 44")).unwrap();
            let rebuilt = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).expect("builds");
            assert!(!rebuilt.reused, "the module changed under the cached build");
            assert_eq!(rebuilt.graph["nodes"][0]["size"]["x"], 44.0);

            // And a module held in memory stands in for the saved one.
            let held = BTreeMap::from([("lib.js".to_string(), PLATE_LIB.replace("W = 40", "W = 50"))]);
            let edited = build_with(&crate::projects::read("plate").unwrap(), Some("plate"), &held, None, BACKSTOP).expect("builds");
            assert_eq!(edited.graph["nodes"][0]["size"]["x"], 50.0);
        });
    }

    #[test]
    fn a_failure_in_a_module_names_its_file_line_and_the_line_that_called_it() {
        crate::projects::tests::scoped(|_| {
            crate::projects::write("plate", "// two files\nimport { plate } from \"./lib.js\";\nreturn plate(40, null.d);").unwrap();
            crate::projects::write_file("plate", "lib.js", PLATE_LIB).unwrap();
            let threw = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
            assert!(threw.starts_with("the script threw at line 3:"), "{threw}");

            let broken = PLATE_LIB.replace("return box(w, d, t)", "return box(w, d, t).nope()");
            crate::projects::write_file("plate", "lib.js", &broken).unwrap();
            crate::projects::write("plate", "// two files\nimport { plate } from \"./lib.js\";\nreturn plate(40, 30);").unwrap();
            let threw = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
            assert!(threw.starts_with("the script threw at line 4 of lib.js:"), "{threw}");
            assert!(threw.contains("called from line 3 of part.js"), "{threw}");

            crate::projects::write("plate", "import { plat } from \"./lib.js\";\nreturn plat(40, 30);").unwrap();
            let missing = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
            assert!(missing.contains("at line 1:") && missing.contains("./lib.js has no export plat; did you mean plate?"), "{missing}");

            crate::projects::write("plate", "import { plate } from \"./lbi.js\";\nreturn plate(40, 30);").unwrap();
            let absent = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
            assert!(absent.contains("there is no lbi.js in plate; its files are lib.js"), "{absent}");

            crate::projects::write_file("plate", "a.js", "import { B } from \"./b.js\";\nexport const A = 1;\n").unwrap();
            crate::projects::write_file("plate", "b.js", "import { A } from \"./a.js\";\nexport const B = A + 1;\n").unwrap();
            crate::projects::write("plate", "import { A } from \"./a.js\";\nreturn box(A, 1, 1);").unwrap();
            let cycle = build_in(&crate::projects::read("plate").unwrap(), Some("plate")).err().expect("refused");
            assert!(cycle.contains("at line 1 of b.js") && cycle.contains("b.js and a.js import each other (a.js → b.js → a.js)"), "{cycle}");
        });
    }

    #[test]
    fn an_import_names_the_line_of_the_part_that_failed_and_the_keys_it_takes() {
        crate::projects::tests::scoped(|_| {
            crate::projects::write("Fasteners/spacer", SPACER).expect("a scratch parts folder");
            crate::projects::write("broken", "const w = 10;\nreturn box(w, w, w).cut(holeFor(\"M99\", 3));")
                .expect("saved");
            let error = build_graph("const pad = 1;\nreturn importPart(\"broken\");").expect_err("M99 is not a size");
            assert!(error.starts_with("the script threw at line 2:\nbroken threw at line 2: no fastener data for M99"), "{error}");

            let error = build_graph("return importPart(\"Fasteners/spacer\", { heigth: 12 });").expect_err("a typo");
            assert!(error.contains("was given heigth, which Fasteners/spacer does not take; it takes od (default 8) and height (default 10)"), "{error}");

            let error = build_graph("return importPart(\"nowhere\");").expect_err("nothing saved there");
            assert!(error.contains("importPart(\"nowhere\"): no project at"), "{error}");

            crate::projects::write("a", "return importPart(\"b\");").expect("saved");
            crate::projects::write("b", "return importPart(\"a\");").expect("saved");
            let error = build_graph("return importPart(\"a\");").expect_err("a cycle");
            assert!(error.contains("would import a part into itself: a → b → a"), "{error}");
        });
    }

    #[test]
    fn a_cached_build_is_dropped_when_a_part_it_imports_changes() {
        crate::projects::tests::scoped(|_| {
            crate::projects::write("Fasteners/spacer", SPACER).expect("a scratch parts folder");
            let importer = "return importPart(\"Fasteners/spacer\").at(0, 0, 1);";
            assert!(!build(importer).expect("builds").reused);
            assert!(build(importer).expect("builds").reused, "nothing changed");
            crate::projects::write("Fasteners/spacer", &SPACER.replace("height: 10", "height: 11")).expect("saved");
            let rebuilt = build(importer).expect("builds");
            assert!(!rebuilt.reused, "the spacer changed under it");
            assert!(rebuilt.graph.to_string().contains("\"h\":11"), "{}", rebuilt.graph);
        });
    }

    #[test]
    fn a_syntax_error_names_the_script_rather_than_the_sandbox() {
        let error = build_graph("return box(").expect_err("this does not parse");
        assert!(
            error.contains("did not parse"),
            "unhelpful refusal: {error}"
        );
    }
}

/// Turn a QuickJS error into something worth reading.
///
/// `Error::Exception` carries no detail on its own — the thrown value is left
/// on the context. Without this every failure reads "Exception generated by
/// QuickJS", which tells the caller nothing about their script.
fn describe(ctx: &rquickjs::Ctx<'_>, error: rquickjs::Error) -> String {
    match error {
        rquickjs::Error::Exception => {
            let value = ctx.catch();
            match value.as_exception() {
                Some(exception) => exception
                    .message()
                    .map(|m| match exception.stack() {
                        // A stack is noise for a one-expression runner, but the
                        // line number in it is the only thing that locates an
                        // error inside the caller's own script.
                        Some(stack) if !stack.is_empty() => format!("{m}\n{stack}"),
                        _ => m,
                    })
                    .unwrap_or_else(|| format!("{exception:?}")),
                None => format!("{value:?}"),
            }
        }
        other => format!(
            "{other} — a script may allocate at most {} MB",
            MEMORY_LIMIT_BYTES / 1024 / 1024,
        ),
    }
}
