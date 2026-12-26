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
/// uses a sliver of this; see docs/DEV_GOTCHAS.md, "A script's budget is counted".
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
                "{} {} s by the clock, inside its work budget, and was stopped; \
                 a single native call that long — joining, sorting or serialising millions of values — \
                 is the usual cause. Build smaller arrays, or {}",
                crate::unbuilt::RAN_PAST_THE_CLOCK, self.backstop_ms.load(Ordering::Relaxed) / 1000,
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
    // measured one; this limit trips first (docs/DEV_GOTCHAS.md).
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
#[path = "script_tests.rs"]
mod tests;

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
