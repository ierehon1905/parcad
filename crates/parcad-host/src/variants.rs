//! Every variant of a part, built, judged and compared in one call.
//!
//! A part's script declares them (`partParams(defaults, { variants })`), and
//! each is a script run and a graph of its own. What this adds is the sweep
//! over them — in the order that shares the most work, within one call's
//! time, keeping what it finished for the next — and three things read off
//! the finished ones: what tells each from the part as it opens, whether what
//! must be the same in every one is, and, for an edit, what it moved in each
//! from the saved part. A variant not judged is named as that, never passed.

use crate::script::Script;
#[cfg(test)]
use crate::script;
use crate::service::{self, Door, Evaluated, MeshFor, Resolved};
use parcad_core::graph::Doc;
use parcad_evaluation::variants::{quoted, shapes, BodyShape, Declared, Difference, SameInEvery, Told, UNMOVED_MM};
use parcad_evaluation::Verdicts;
use serde_json::{json, Map, Value};
use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Which of a part's variants a call is about.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Which {
    /// The part as it opens.
    #[default]
    Opens,
    One(String),
    Several(Vec<String>),
    Every,
}

impl<'de> serde::Deserialize<'de> for Which {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let names = match Value::deserialize(deserializer)? {
            Value::Null => return Ok(Which::Opens),
            Value::String(name) if name == "all" => return Ok(Which::Every),
            // A client that sends every argument as text writes the list as JSON.
            Value::String(text) if text.trim_start().starts_with('[') => {
                serde_json::from_str::<Vec<String>>(&text).map_err(|_| D::Error::custom("`variant` is a name, a list of names, or \"all\""))?
            }
            Value::String(name) => return Ok(Which::One(name)),
            Value::Array(names) => names
                .into_iter()
                .map(|name| name.as_str().map(str::to_string).ok_or_else(|| D::Error::custom("`variant` is a list of names, each a string")))
                .collect::<Result<_, _>>()?,
            _ => return Err(D::Error::custom("`variant` is a name, a list of names, or \"all\"")),
        };
        Ok(match names {
            names if names.is_empty() => Which::Opens,
            names if names.iter().any(|name| name == "all") => Which::Every,
            names => Which::Several(names),
        })
    }
}

/// `variant` as a tool's schema writes it: a name, a list of names, or "all".
pub fn which_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "type": ["string", "array"], "items": { "type": "string" } })
}

// ------------------------------------------------------------- one variant

/// One variant on one text, built, measured and judged whole.
pub struct Judged {
    pub door: Door,
    pub shapes: Vec<BodyShape>,
    pub bodies: usize,
    pub size: [f64; 3],
    pub volume_mm3: Option<f64>,
}

impl Judged {
    fn of(evaluated: &Evaluated, keys: &[(String, String)]) -> Self {
        let snapshot = &evaluated.snapshot;
        Judged {
            door: Door::of(evaluated),
            shapes: keyed(shapes(evaluated), keys),
            bodies: snapshot.named_bodies.len().max(1),
            size: snapshot.size,
            volume_mm3: snapshot.volume_mm3,
        }
    }

    /// `failed` where the door would refuse it; `flagged` by the print check, or
    /// by the brief, which is no door: a part over its envelope still saves;
    /// or `passed`.
    pub fn verdict(&self) -> &'static str {
        let verdicts = &self.door.verdicts;
        if verdicts.checks_failing() || verdicts.print_failing() {
            "failed"
        } else if verdicts.brief_failing() || verdicts.print_check.as_ref().is_some_and(|print| print.verdict != "passed") || verdicts.symmetry.is_some() {
            "flagged"
        } else {
            "passed"
        }
    }
}

fn keyed(mut shapes: Vec<BodyShape>, keys: &[(String, String)]) -> Vec<BodyShape> {
    for shape in &mut shapes {
        shape.key = keys.iter().find(|(name, _)| *name == shape.name).map(|(_, key)| key.clone());
    }
    shapes
}

/// Each body's name and a digest of what it is: equal digests are one shape in one place.
fn body_keys(doc: &Doc) -> Vec<(String, String)> {
    doc.body_keys().unwrap_or_default().into_iter().map(|(name, key)| (name, service::script_sha256(&key))).collect()
}

/// Every variant judged lately, newest first, by its graph. A build keeps its
/// own verdicts, but eight builds are kept and a part may be made in more; a
/// sweep that ran out of time has to find what it finished still here.
static JUDGED: LazyLock<Mutex<VecDeque<(String, Arc<Judged>)>>> = LazyLock::new(Default::default);
const JUDGED_KEPT: usize = 64;

fn known(key: &str) -> Option<Arc<Judged>> {
    let mut kept = JUDGED.lock().unwrap_or_else(|e| e.into_inner());
    let at = kept.iter().position(|(k, _)| k == key)?;
    let found = kept.remove(at)?;
    let judged = found.1.clone();
    kept.push_front(found);
    Some(judged)
}

fn keep(key: String, judged: Arc<Judged>) {
    let mut kept = JUDGED.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|(k, _)| *k != key);
    kept.push_front((key, judged));
    kept.truncate(JUDGED_KEPT);
}

/// How one variant stands.
#[derive(Clone)]
pub enum Standing {
    Judged(Arc<Judged>),
    /// It does not build: the script's refusal or the kernel's.
    Refused(String),
    /// Not judged in this call's time, and how far it got.
    Pending(String),
}

/// A variant's script run and its graph read, ready for the kernel.
struct Ready {
    script: Script,
    doc: Doc,
    key: String,
    bodies: Vec<(String, String)>,
}

fn ready(source: &Resolved, variant: &str, backstop: Duration) -> Result<Ready, String> {
    let script = source.build_variant(Some(variant), backstop)?;
    let doc = service::parse_graph(script.graph.clone())?;
    let graph = serde_json::to_string(&doc).map_err(|e| format!("encoding the graph: {e}"))?;
    Ok(Ready { key: crate::tenant::key(&graph), bodies: body_keys(&doc), script, doc })
}

/// Keep a finished evaluation made outside a sweep, so one finds it judged.
pub fn remember(doc: &Doc, evaluated: &Evaluated) {
    if !evaluated.measuring.is_empty() {
        return;
    }
    if let Ok(graph) = serde_json::to_string(doc) {
        keep(crate::tenant::key(&graph), Arc::new(Judged::of(evaluated, &body_keys(doc))));
    }
}

fn judge(ready: &Ready, budget: Duration) -> Standing {
    if let Some(judged) = known(&ready.key) {
        return Standing::Judged(judged);
    }
    match service::evaluate_naming(&ready.doc, Some(budget), &[], MeshFor::Overview) {
        Ok(evaluated) if evaluated.measuring.is_empty() => {
            let judged = Arc::new(Judged::of(&evaluated, &ready.bodies));
            keep(ready.key.clone(), judged.clone());
            Standing::Judged(judged)
        }
        Ok(evaluated) => Standing::Pending(how_far(&evaluated.measuring)),
        Err(e) if of_the_part(&e) => Standing::Refused(ready.script.locate(e)),
        Err(e) => Standing::Pending(e),
    }
}

/// Whether a failed build says something of the part: the kernel refused or
/// died on it. A clock that ran out, a full host and a missing kernel do not,
/// and the variant is then not judged.
fn of_the_part(refusal: &str) -> bool {
    matches!(crate::mcp::error_data(refusal)["kind"].as_str(), Some("refused" | "kernel_crashed" | "script"))
}

fn how_far(measuring: &[parcad_evaluation::Pending]) -> String {
    let counted = measuring.iter().find_map(|pending| Some((pending.field, pending.done?, pending.of?, pending.needs_more_than_s)));
    match counted {
        Some((_, done, of, Some(seconds))) => format!("{done} of {of} motion pairs swept; the next takes more than {seconds} s, so pass a larger timeout_s"),
        Some(("checks", done, of, None)) => format!("{done} of {of} motion pairs swept"),
        Some((_, done, of, None)) => format!("{done} of {of} body pairs measured"),
        None => "built, not measured".to_string(),
    }
}

// ------------------------------------------------------------------ a sweep

/// The time one call gives its variants together.
#[derive(Debug, Clone, Copy)]
pub struct Within {
    started: Instant,
    total: Duration,
    script: Duration,
}

impl Within {
    /// `timeout_s` for the whole call when it is given, or else the host's
    /// default for each of `variants`, within what the account may ask for.
    pub fn of(timeout_s: Option<f64>, variants: usize) -> Self {
        let one = service::budget(timeout_s);
        let total = if timeout_s.is_some() { one.kernel } else { one.kernel * variants.max(1) as u32 };
        let most = crate::tenant::current().limits.kernel_timeout_max;
        Within { started: Instant::now(), total: total.min(most.max(one.kernel)), script: one.script }
    }

    fn left(&self) -> Duration {
        self.total.saturating_sub(self.started.elapsed())
    }
}

/// Under this a build is not started: it would be stopped before it finished.
const WORTH_STARTING: Duration = Duration::from_millis(500);

/// One variant in a sweep, in the order declared.
pub struct Row {
    pub name: String,
    pub params: Map<String, Value>,
    pub standing: Standing,
    ready: Option<Ready>,
}

impl Row {
    pub fn judged(&self) -> Option<&Arc<Judged>> {
        match &self.standing {
            Standing::Judged(judged) => Some(judged),
            _ => None,
        }
    }

    /// The script and graph this variant was judged on, for a caller that draws it.
    pub fn built(&self) -> Option<(&Script, &Doc)> {
        self.ready.as_ref().map(|ready| (&ready.script, &ready.doc))
    }
}

pub struct Sweep {
    pub declared: Declared,
    pub rows: Vec<Row>,
    pub same: SameEverywhere,
}

/// What a part declares, read by running it as it opens.
pub fn declared(source: &Resolved, backstop: Duration) -> Result<Option<Declared>, String> {
    Ok(source.build_variant(None, backstop)?.variants)
}

/// The names `which` asks for, in the order declared, refused where there is none.
fn named(which: &Which, declared: &Declared) -> Result<Vec<String>, String> {
    let asked: Vec<String> = match which {
        Which::Opens => vec![declared.default.clone()],
        Which::Every => return Ok(declared.names()),
        Which::One(name) => vec![declared.find(name)?.name.clone()],
        Which::Several(names) => names.iter().map(|name| declared.find(name).map(|found| found.name.clone())).collect::<Result<_, _>>()?,
    };
    Ok(declared.names().into_iter().filter(|name| asked.contains(name)).collect())
}

/// Every variant `which` names, judged as far as the time goes.
pub fn sweep(source: &Resolved, declared: Declared, which: &Which, within: Within) -> Result<Sweep, String> {
    let names = named(which, &declared)?;
    let mut rows = rows_of(source, &declared, &names, within);
    judge_rows(&mut rows, within);
    Ok(finish(declared, rows))
}

fn rows_of(source: &Resolved, declared: &Declared, names: &[String], within: Within) -> Vec<Row> {
    declared
        .variants
        .iter()
        .filter(|variant| names.contains(&variant.name))
        .map(|variant| {
            let (standing, ready) = match ready(source, &variant.name, within.script) {
                Ok(ready) => (Standing::Pending("not built".to_string()), Some(ready)),
                Err(refusal) => (Standing::Refused(refusal), None),
            };
            Row { name: variant.name.clone(), params: variant.params.clone(), standing, ready }
        })
        .collect()
}

/// Judge every row still pending, each after the one it shares the most
/// bodies with: the worker keeps what its last few builds used, so a variant
/// that differs in five bodies of sixty costs five when its neighbour is
/// still held, and all sixty after two others.
fn judge_rows(rows: &mut [Row], within: Within) {
    for row in rows.iter_mut() {
        if let Some(judged) = row.ready.as_ref().and_then(|ready| known(&ready.key)) {
            row.standing = Standing::Judged(judged);
        }
    }
    let mut last: Option<usize> = None;
    let mut waiting: Vec<usize> = (0..rows.len()).filter(|&i| matches!(rows[i].standing, Standing::Pending(_)) && rows[i].ready.is_some()).collect();
    while !waiting.is_empty() {
        let shared = |i: usize| last.map_or(0, |last| shared_bodies(&rows[last], &rows[i]));
        let next = waiting.iter().copied().max_by_key(|&i| (shared(i), std::cmp::Reverse(i))).expect("one is waiting");
        waiting.retain(|&i| i != next);
        if within.left() < WORTH_STARTING {
            break;
        }
        if let Some(ready) = &rows[next].ready {
            rows[next].standing = judge(ready, within.left());
        }
        last = Some(next);
    }
}

fn shared_bodies(a: &Row, b: &Row) -> usize {
    let (Some(a), Some(b)) = (&a.ready, &b.ready) else { return 0 };
    b.bodies.iter().filter(|body| a.bodies.contains(body)).count()
}

/// One variant as `sameInEvery` reads it: what it states, and its bodies once they are built.
struct Stated<'a> {
    name: &'a str,
    same: Vec<SameInEvery>,
    shapes: Option<&'a [BodyShape]>,
}

/// What `sameInEvery` came to over several variants.
#[derive(Debug, Default, serde::Serialize)]
pub struct SameEverywhere {
    /// Where it does not hold, one sentence each.
    pub unequal: Vec<String>,
    /// How many times a body was held to the first variant's.
    pub compared: usize,
    /// And how many wait for a variant that is not built.
    pub waiting: usize,
}

/// Hold the variants to each other: every body a `sameInEvery` check names is
/// compared with the first built variant that states it.
fn same_everywhere(variants: &[Stated]) -> SameEverywhere {
    let mut found = SameEverywhere::default();
    let mut bodies: Vec<&str> = Vec::new();
    for same in variants.iter().flat_map(|variant| &variant.same) {
        if !bodies.contains(&same.body.as_str()) {
            bodies.push(&same.body);
        }
    }
    for body in bodies {
        let mut first: Option<(&str, &BodyShape)> = None;
        for variant in variants {
            let Some(same) = variant.same.iter().find(|same| same.body == body) else { continue };
            let Some(shapes) = variant.shapes else {
                found.waiting += 1;
                continue;
            };
            let Some(shape) = shapes.iter().find(|shape| shape.name == body) else { continue };
            let Some((in_first, one)) = first else {
                first = Some((variant.name, shape));
                continue;
            };
            found.compared += 1;
            let apart = match one.against(shape) {
                Difference::Same => continue,
                Difference::Moved(_) if !same.in_place => continue,
                Difference::Moved(motion) => motion.said(),
                Difference::Reshaped(change) => change.said(),
            };
            let why = same.why.as_ref().map(|why| format!(" ({why})")).unwrap_or_default();
            found.unequal.push(format!("`{body}` is not the same in every variant: in {:?}, against {in_first:?}, {apart}{why}", variant.name));
        }
    }
    found
}

fn finish(declared: Declared, rows: Vec<Row>) -> Sweep {
    let stated: Vec<Stated> = rows
        .iter()
        .map(|row| Stated {
            name: &row.name,
            same: row.ready.as_ref().and_then(|ready| ready.script.variants.as_ref()).map(|v| v.same_in_every.clone()).unwrap_or_default(),
            shapes: row.judged().map(|judged| judged.shapes.as_slice()),
        })
        .collect();
    let same = same_everywhere(&stated);
    Sweep { declared, rows, same }
}

/// One variant of the part a window holds: its graph, and what it states is the same in every one.
#[derive(serde::Deserialize)]
pub struct InWindow {
    name: String,
    graph: Value,
    #[serde(default)]
    same_in_every: Vec<SameInEvery>,
}

/// What `sameInEvery` comes to over the variants a window has built: each is
/// read off the build kept of it, or built again to its faces.
pub fn same_in_window(variants: Vec<InWindow>) -> Result<SameEverywhere, String> {
    let budget = crate::tenant::current().limits.kernel_timeout_max;
    let shaped = variants
        .iter()
        .map(|variant| {
            let doc = service::parse_graph(variant.graph.clone())?;
            let evaluated = service::evaluate_shapes(&doc, budget)?;
            Ok(keyed(shapes(&evaluated), &body_keys(&doc)).into_iter().map(BodyShape::without_totals).collect::<Vec<_>>())
        })
        .collect::<Result<Vec<_>, String>>()?;
    let stated: Vec<Stated> = variants
        .iter()
        .zip(&shaped)
        .map(|(variant, shapes)| Stated { name: &variant.name, same: variant.same_in_every.clone(), shapes: Some(shapes) })
        .collect();
    Ok(same_everywhere(&stated))
}

impl Sweep {
    fn named_where(&self, is: impl Fn(&Row) -> bool) -> Vec<String> {
        self.rows.iter().filter(|row| is(row)).map(|row| row.name.clone()).collect()
    }

    pub fn pending(&self) -> Vec<String> {
        self.named_where(|row| matches!(row.standing, Standing::Pending(_)))
    }

    pub fn failed(&self) -> Vec<String> {
        self.named_where(|row| match &row.standing {
            Standing::Judged(judged) => judged.verdict() == "failed",
            Standing::Refused(_) => true,
            Standing::Pending(_) => false,
        })
    }

    /// Whether `action` may write the part: every variant it declares judged
    /// and none failing, or `allow_failing` the user's reason, returned to be
    /// kept. A pending variant refuses whatever the reason: nobody knows yet
    /// what it would be a reason for.
    pub fn pass(&self, allow_failing: Option<&str>, action: &str) -> Result<Option<String>, String> {
        let pending: Vec<String> = self
            .rows
            .iter()
            .filter_map(|row| match &row.standing {
                Standing::Pending(how_far) => Some(format!("{:?} ({how_far})", row.name)),
                _ => None,
            })
            .collect();
        if !pending.is_empty() {
            return Err(format!(
                "{action} refused: {} of the part's {} variants {} not judged yet: {}. Call {action} again with the same \
                 arguments: each call judges more of them and keeps what it has; a larger timeout_s judges more at a time.",
                pending.len(),
                self.rows.len(),
                if pending.len() == 1 { "is" } else { "are" },
                pending.join(", ")
            ));
        }
        // One failure in several variants is one thing to fix, said once.
        let mut failures: Vec<(String, Vec<&str>)> = Vec::new();
        for row in &self.rows {
            let said = match &row.standing {
                Standing::Judged(judged) => judged.door.named_failures().join("; and "),
                Standing::Refused(why) => format!("the part does not build — {why}"),
                Standing::Pending(_) => continue,
            };
            match failures.iter_mut().find(|(known, _)| *known == said) {
                _ if said.is_empty() => {}
                Some((_, variants)) => variants.push(&row.name),
                None => failures.push((said, vec![&row.name])),
            }
        }
        let mut named: Vec<String> = failures
            .into_iter()
            .map(|(said, variants)| format!("in variant{} {}, {said}", if variants.len() == 1 { "" } else { "s" }, quoted(&variants)))
            .collect();
        named.extend(self.same.unequal.iter().cloned());
        service::pass_or_refuse(named, allow_failing, action)
    }

    /// Every verdict in a line each, for a reply whose schema has no room for the rows.
    pub fn lines(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| match &row.standing {
                Standing::Judged(judged) => format!("{}: {}", row.name, judged.verdict()),
                Standing::Refused(_) => format!("{}: does not build", row.name),
                Standing::Pending(how_far) => format!("{}: not judged, {how_far}", row.name),
            })
            .collect()
    }

    /// What tells each judged variant from the part as it opens, and which
    /// differ only by where their bodies stand or not at all.
    fn told(&self) -> (Vec<Option<Told>>, Vec<String>) {
        let opens = self.rows.iter().find(|row| row.name == self.declared.default).and_then(Row::judged);
        let told: Vec<Option<Told>> = self
            .rows
            .iter()
            .map(|row| {
                let (opens, judged) = (opens?, row.judged()?);
                (row.name != self.declared.default).then(|| Told::between(&opens.shapes, &judged.shapes))
            })
            .collect();
        let mut notes = Vec::new();
        for (row, told) in self.rows.iter().zip(&told) {
            let Some(told) = told else { continue };
            if told.unchanged() {
                let params = row.params.keys().cloned().collect::<Vec<_>>().join(", ");
                notes.push(format!(
                    "{:?} builds the same bodies as {:?}: what sets them apart ({params}) reaches no shape",
                    row.name, self.declared.default
                ));
            } else if told.position_only() {
                let moved: Vec<&str> = told.moved.iter().map(|(name, _)| if name.is_empty() { "the part" } else { name.as_str() }).take(3).collect();
                notes.push(format!(
                    "{:?} differs from {:?} only by where {} stands: one part in two positions. If it moves there, state the motion \
                     with a `turns` or `slides` check on one variant, which also judges everything between; keep both if each is made as drawn",
                    row.name,
                    self.declared.default,
                    moved.join(" and ")
                ));
            }
        }
        (told, notes)
    }

    /// The sweep as a reply carries it: the verdict over all of it, what
    /// failed and what is not judged by name, then a row for each, whole:
    /// `reply_budget::hold` is what cuts one.
    pub fn report(&self) -> Value {
        let (told, notes) = self.told();
        let (failed, pending) = (self.failed(), self.pending());
        let judged = self.rows.iter().filter(|row| !matches!(row.standing, Standing::Pending(_))).count();
        let flagged = self.named_where(|row| row.judged().is_some_and(|judged| judged.verdict() == "flagged"));
        let verdict = if !failed.is_empty() || !self.same.unequal.is_empty() {
            "failed"
        } else if !pending.is_empty() {
            "unfinished"
        } else if !flagged.is_empty() {
            "flagged"
        } else {
            "passed"
        };
        let mut report = Map::new();
        report.insert("verdict".into(), json!(verdict));
        report.insert("judged".into(), json!(format!("{judged} of {}", self.rows.len())));
        if !failed.is_empty() {
            report.insert("failed".into(), json!(failed));
        }
        if !self.same.unequal.is_empty() {
            report.insert("not_the_same".into(), json!(self.same.unequal));
        } else if self.same.compared > 0 && self.same.waiting == 0 {
            report.insert("same_in_every".into(), json!("passed"));
        } else if self.same.waiting > 0 {
            report.insert("same_in_every".into(), json!("not judged: a variant it compares is pending"));
        }
        if !pending.is_empty() {
            report.insert("pending".into(), json!(pending));
            report.insert(
                "next".into(),
                json!("not judged, so neither passed nor failed: call evaluate_part again with the same arguments, which keeps these rows and judges more; a larger timeout_s judges more at a time"),
            );
        }
        let undeclared: Vec<String> = self.declared.names().into_iter().filter(|name| !self.rows.iter().any(|row| row.name == *name)).collect();
        if !undeclared.is_empty() {
            report.insert("not_asked_for".into(), json!(undeclared));
        }
        let rows: Vec<Value> = self.rows.iter().zip(told).map(|(row, told)| self.row(row, told.as_ref())).collect();
        report.insert("rows".into(), Value::Array(rows));
        if !notes.is_empty() {
            report.insert("notes".into(), json!(notes));
        }
        if let Some(name) = failed.first().or_else(|| flagged.first()) {
            report.insert("one_whole".into(), json!(format!("evaluate_part with variant: {name:?} is that variant's whole reply")));
        }
        Value::Object(report)
    }

    fn row(&self, row: &Row, told: Option<&Told>) -> Value {
        let mut out = Map::new();
        out.insert("variant".into(), json!(row.name));
        if row.name == self.declared.default {
            out.insert("opens".into(), json!(true));
        }
        if !row.params.is_empty() {
            out.insert("params".into(), Value::Object(row.params.clone()));
        }
        match &row.standing {
            Standing::Refused(why) => {
                out.insert("verdict".into(), json!("failed"));
                out.insert("does_not_build".into(), json!(why));
            }
            Standing::Pending(how_far) => {
                out.insert("verdict".into(), json!("not judged"));
                out.insert("so_far".into(), json!(how_far));
            }
            Standing::Judged(judged) => {
                out.insert("verdict".into(), json!(judged.verdict()));
                verdict_lines(&judged.door.verdicts, &mut out);
                out.insert("bodies".into(), json!(judged.bodies));
                out.insert("size".into(), json!(judged.size));
                if let Some(volume) = judged.volume_mm3 {
                    out.insert("volume_mm3".into(), json!(volume));
                }
                if let Some(told) = told {
                    out.insert(format!("against_{}", self.declared.default), differs(told));
                }
            }
        }
        Value::Object(out)
    }
}

fn verdict_lines(verdicts: &Verdicts, out: &mut Map<String, Value>) {
    if let Some(checks) = &verdicts.checks {
        let failed = checks.failed.len();
        out.insert("checks".into(), json!(if failed == 0 { format!("{} passed", checks.passed) } else { format!("{failed} failed, {} passed", checks.passed) }));
    }
    let checks = verdicts.checks.iter().flat_map(|checks| checks.failed.iter().map(|failed| failed.sentence()));
    let print = verdicts.print_check.iter().flat_map(|print| print.failed.iter().map(|failed| failed.what.clone()));
    let failing: Vec<String> = checks.chain(print).collect();
    if !failing.is_empty() {
        out.insert("failing".into(), json!(failing));
    }
    if let Some(brief) = verdicts.brief.as_ref().filter(|brief| brief.failing()) {
        out.insert("brief".into(), json!(brief.verdict));
    }
    if let Some(print) = &verdicts.print_check {
        let count = print.flagged.len() + print.unlisted;
        out.insert("print_check".into(), json!(if print.verdict == "flagged" { format!("flagged, {count} {}", if count == 1 { "place" } else { "places" }) } else { print.verdict.to_string() }));
    }
}

fn differs(told: &Told) -> Value {
    let mut out = Map::new();
    out.insert("same".into(), json!(told.same));
    for (key, names) in [
        ("only_here", told.only_here.clone()),
        ("gone", told.missing.clone()),
        ("moved", told.moved.iter().map(|(name, _)| name.clone()).collect()),
        ("reshaped", told.reshaped.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>()),
    ] {
        if !names.is_empty() {
            let names = if names == [String::new()] { vec!["the part".to_string()] } else { names };
            out.insert(key.into(), json!(names));
        }
    }
    Value::Object(out)
}

// ---------------------------------------------------- against the saved part

/// One variant before and after an edit.
struct Compared {
    name: String,
    /// The change, or why there is none to give.
    found: Found,
    /// Its checks, brief, mechanism or how its bodies are made were edited.
    rules_changed: bool,
}

enum Found {
    /// The same graph, or every body the same one: nothing was built.
    SameGraph,
    /// What tells the two apart, and how many bodies were one graph on both sides.
    Told(Told, usize),
    /// Only one side has it, or a side does not build.
    Unlike(String),
    Pending(String),
}

/// What an edit changed in each variant, measured on both builds.
pub struct Against {
    of: String,
    rows: Vec<Compared>,
}

/// Hold `source`, a saved part with edits or the screen, against the part as
/// saved, in every variant `which` names. A variant whose graph the edit left
/// alone is unchanged without a build, and so is a body whose own subtree it
/// did; anything else is built on both sides and compared face by face.
pub fn against_saved(source: &Resolved, which: &Which, within: Within) -> Result<Against, String> {
    let saved = source.saved()?;
    let of = saved.project.clone().unwrap_or_default();
    let before = declared(&saved, within.script).map_err(|e| format!("the saved part does not build, so there is nothing to compare with: {e}"))?;
    let after = declared(source, within.script)?;
    let names = match &after {
        Some(declared) => named(which, declared)?,
        None if matches!(which, Which::Opens | Which::Every) => vec!["default".to_string()],
        None => return Err(no_variants(which)),
    };
    let gone: Vec<String> = match (&before, which) {
        (Some(before), Which::Every) => before.names().into_iter().filter(|name| after.as_ref().is_none_or(|after| after.find(name).is_err())).collect(),
        _ => Vec::new(),
    };
    let opens = |declared: &Option<Declared>, name: &str| declared.as_ref().map_or(name == "default", |declared| declared.default == name);
    let mut rows = Vec::new();
    for name in names {
        let (asked_after, asked_before) = (after.is_some().then_some(name.as_str()), before.as_ref().and_then(|before| before.find(&name).ok()).map(|found| found.name.clone()));
        // A part that has just been given variants: the one it opens as is what was saved.
        let before_is_opening = asked_before.is_none() && opens(&after, &name) && before.is_none();
        if asked_before.is_none() && !before_is_opening {
            rows.push(Compared { name, found: Found::Unlike("new: the saved part has no such variant".to_string()), rules_changed: true });
            continue;
        }
        let sides = side(&saved, asked_before.as_deref(), within).map_err(|e| format!("as saved it does not build: {e}")).and_then(|b| side(source, asked_after, within).map(|a| (b, a)));
        let (b, a) = match sides {
            Ok(sides) => sides,
            Err(e) => {
                rows.push(Compared { name, found: Found::Unlike(e), rules_changed: true });
                continue;
            }
        };
        let rules_changed = !same_rules(&b.doc, &a.doc);
        rows.push(Compared { name, found: compare(&b, &a, within), rules_changed });
    }
    rows.extend(gone.into_iter().map(|name| Compared { name, found: Found::Unlike("gone: the edited part has no such variant".to_string()), rules_changed: true }));
    Ok(Against { of, rows })
}

fn side(source: &Resolved, variant: Option<&str>, within: Within) -> Result<Ready, String> {
    let script = source.build_variant(variant, within.script)?;
    let doc = service::parse_graph(script.graph.clone())?;
    let graph = serde_json::to_string(&doc).map_err(|e| format!("encoding the graph: {e}"))?;
    Ok(Ready { key: crate::tenant::key(&graph), bodies: body_keys(&doc), script, doc })
}

fn compare(before: &Ready, after: &Ready, within: Within) -> Found {
    if before.key == after.key {
        return Found::SameGraph;
    }
    let same_set = before.bodies.len() == after.bodies.len() && before.bodies.iter().all(|body| after.bodies.contains(body));
    if same_set {
        return Found::SameGraph;
    }
    let drawn = |ready: &Ready| -> Result<Vec<BodyShape>, Found> {
        if let Some(judged) = known(&ready.key) {
            return Ok(judged.shapes.iter().cloned().map(BodyShape::without_totals).collect());
        }
        if within.left() < WORTH_STARTING {
            return Err(Found::Pending("not built".to_string()));
        }
        // The exact figures are not read: every face's own area and place are.
        match service::evaluate_shapes(&ready.doc, within.left()) {
            Ok(evaluated) => Ok(keyed(shapes(&evaluated), &ready.bodies).into_iter().map(BodyShape::without_totals).collect()),
            Err(e) if of_the_part(&e) => Err(Found::Unlike(format!("does not build: {}", ready.script.locate(e)))),
            Err(e) => Err(Found::Pending(e)),
        }
    };
    match drawn(before).and_then(|b| drawn(after).map(|a| (b, a))) {
        Ok((b, a)) => Found::Told(Told::between(&b, &a), after.bodies.iter().filter(|body| before.bodies.contains(body)).count()),
        Err(found) => found,
    }
}

/// Whether two graphs are held to the same rules and made the same way: the
/// checks, the brief, the mechanism, and each body's orientation and marks.
fn same_rules(before: &Doc, after: &Doc) -> bool {
    let rules = |doc: &Doc| {
        let mut value = serde_json::to_value(doc).unwrap_or_default();
        let bodies: Vec<Value> = doc
            .bodies()
            .unwrap_or_default()
            .iter()
            .map(|body| {
                let mut body = serde_json::to_value(body).unwrap_or_default();
                body.as_object_mut().map(|fields| fields.remove("child"));
                body
            })
            .collect();
        json!([value["checks"].take(), value["brief"].take(), value["mechanism"].take(), bodies])
    };
    alike(&rules(before), &rules(after))
}

/// One JSON value and another, numbers within a rounding of each other.
fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| (a - b).abs() <= 1e-9),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(key, value)| b.get(key).is_some_and(|other| alike(value, other))),
        _ => a == b,
    }
}

fn no_variants(which: &Which) -> String {
    let asked = match which {
        Which::One(name) => format!("variant {name:?} was asked for, and "),
        Which::Several(names) => format!("variants {} were asked for, and ", quoted(names)),
        _ => String::new(),
    };
    format!("{asked}this part declares no variants; it declares them beside its parameters: partParams({{ width: 80 }}, {{ variants: {{ small: {{ width: 50 }} }} }})")
}

impl Against {
    /// The variants the edit left alone: one shape in one place, held to the same rules.
    pub fn untouched(&self) -> Vec<&str> {
        self.rows
            .iter()
            .filter(|row| !row.rules_changed && row.geometry_unchanged())
            .map(|row| row.name.as_str())
            .collect()
    }

    pub fn report(&self) -> Value {
        let pending: Vec<&str> = self.rows.iter().filter(|row| matches!(row.found, Found::Pending(_))).map(|row| row.name.as_str()).collect();
        let changed: Vec<&str> = self.rows.iter().filter(|row| !row.geometry_unchanged() && !matches!(row.found, Found::Pending(_))).map(|row| row.name.as_str()).collect();
        let verdict = if !changed.is_empty() {
            "changed"
        } else if !pending.is_empty() {
            "unfinished"
        } else {
            "unchanged"
        };
        let mut report = Map::new();
        report.insert("verdict".into(), json!(verdict));
        report.insert("of".into(), json!(self.of));
        report.insert("tolerance_mm".into(), json!(UNMOVED_MM));
        if !changed.is_empty() {
            report.insert("changed".into(), json!(changed));
        }
        if !pending.is_empty() {
            report.insert("pending".into(), json!(pending));
            report.insert("next".into(), json!("not compared, so not proven unchanged: call again with the same arguments, which keeps what is built"));
        }
        report.insert("rows".into(), Value::Array(self.rows.iter().map(Compared::row).collect()));
        Value::Object(report)
    }
}

impl Compared {
    fn geometry_unchanged(&self) -> bool {
        match &self.found {
            Found::SameGraph => true,
            Found::Told(told, _) => told.unchanged(),
            Found::Unlike(_) | Found::Pending(_) => false,
        }
    }

    fn row(&self) -> Value {
        let mut out = Map::new();
        out.insert("variant".into(), json!(self.name));
        match &self.found {
            Found::SameGraph => {
                out.insert("bodies".into(), json!("unchanged"));
                out.insert("how".into(), json!("the edit leaves this variant's graph as it was, and one graph builds one part: the same faces, size and volume"));
            }
            Found::Told(told, one_graph) if told.unchanged() => {
                out.insert("bodies".into(), json!("unchanged"));
                let built = told.same - one_graph;
                let how = format!("{built} of {} bodies built both ways, every face and edge where it was; the rest are one graph, which builds one part", told.same);
                out.insert("how".into(), json!(how));
            }
            Found::Told(told, _) => {
                out.insert("bodies".into(), json!("changed"));
                out.insert("same".into(), json!(told.same));
                for (key, names) in [("added", &told.only_here), ("gone", &told.missing)] {
                    if !names.is_empty() {
                        out.insert(key.into(), json!(names));
                    }
                }
                let called = |name: &String| if name.is_empty() { "the part".to_string() } else { format!("`{name}`") };
                let mut changes: Vec<String> = told.reshaped.iter().map(|(name, change)| format!("{}: {}", called(name), change.said())).collect();
                changes.extend(told.moved.iter().map(|(name, motion)| format!("{}: {}", called(name), motion.said())));
                out.insert("changes".into(), json!(changes));
            }
            Found::Unlike(why) => {
                out.insert("bodies".into(), json!(why));
            }
            Found::Pending(how_far) => {
                out.insert("bodies".into(), json!("not compared"));
                out.insert("so_far".into(), json!(how_far));
            }
        }
        if self.rules_changed && !matches!(self.found, Found::Unlike(_)) {
            out.insert("rules".into(), json!("its checks, brief, mechanism or a body's marks changed"));
        }
        Value::Object(out)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::{projects, session};

    fn board_box() -> String {
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/scripts/board-box.js")).unwrap()
    }

    fn sent(script: &str) -> Resolved {
        service::resolve_script(Some(script), None, &[], None).unwrap()
    }

    fn edit(old: &str, new: &str) -> service::Edit {
        service::Edit { old: old.into(), new: new.into() }
    }

    fn plenty() -> Within {
        Within::of(Some(60.0), 1)
    }

    #[test]
    fn which_variants_is_a_name_a_list_or_all() {
        let read = |value: Value| serde_json::from_value::<Which>(value);
        assert_eq!(read(json!("small")).unwrap(), Which::One("small".into()));
        assert_eq!(read(json!("all")).unwrap(), Which::Every);
        assert_eq!(read(json!(["small", "open"])).unwrap(), Which::Several(vec!["small".into(), "open".into()]));
        assert_eq!(read(json!("[\"small\", \"open\"]")).unwrap(), Which::Several(vec!["small".into(), "open".into()]), "sent as text");
        assert_eq!(read(json!(["small", "all"])).unwrap(), Which::Every);
        assert_eq!((read(json!(null)).unwrap(), read(json!([])).unwrap()), (Which::Opens, Which::Opens));
        assert!(read(json!(3)).unwrap_err().to_string().contains("a name, a list of names, or \"all\""));
    }

    #[test]
    fn a_script_runs_in_the_variant_asked_and_one_it_lacks_is_refused_in_a_sentence() {
        let source = sent(&board_box());
        let declared = declared(&source, script::BACKSTOP).unwrap().unwrap();
        assert_eq!((declared.default.as_str(), declared.names()), ("usual", vec!["usual".into(), "open".into(), "narrow".into()]));
        let narrow = source.build_variant(Some("narrow"), script::BACKSTOP).unwrap();
        assert_eq!(narrow.graph["nodes"][0]["size"]["x"], 65);
        assert_eq!(narrow.variants.unwrap().built, "narrow");
        assert_eq!(source.build_variant(None, script::BACKSTOP).unwrap().graph["nodes"][0]["size"]["x"], 80, "kept apart from the one before it");
        let refused = |source: Resolved, name: &str| source.in_variant(Some(name.into())).and_then(|source| source.build(script::BACKSTOP)).err().unwrap();
        assert_eq!(refused(source.clone(), "Narrow"), "this part has no variant \"Narrow\"; write \"narrow\"; its variants are \"usual\", \"open\" and \"narrow\"");
        assert!(refused(source, "all").contains("evaluate_part with variant: \"all\""));
        assert!(refused(sent("return box(1, 1, 1);"), "narrow").starts_with("variant \"narrow\" was asked for, and this part declares no variants"));
    }

    /// Out of time is not judged, and what is not judged never passes a door,
    /// whatever reason comes with it.
    #[test]
    fn a_variant_there_was_no_time_for_is_named_and_lets_nothing_be_written() {
        // A width of its own, so no other test has judged these graphs.
        let source = sent(&board_box().replace("width: 80", "width: 83.7").replace("width: 65", "width: 66.1"));
        let declared = declared(&source, script::BACKSTOP).unwrap().unwrap();
        let none = Within { started: Instant::now(), total: Duration::ZERO, script: script::BACKSTOP };
        let swept = sweep(&source, declared, &Which::Every, none).unwrap();
        assert_eq!(swept.pending(), ["usual", "open", "narrow"]);
        let report = swept.report();
        assert_eq!((&report["verdict"], &report["judged"]), (&json!("unfinished"), &json!("0 of 3")));
        assert_eq!(report["rows"][1]["verdict"], "not judged");
        assert!(report["next"].as_str().unwrap().contains("call evaluate_part again with the same arguments"), "{report}");
        let refused = swept.pass(Some("the user accepts it"), "save_project").unwrap_err();
        assert!(refused.starts_with("save_project refused: 3 of the part's 3 variants are not judged yet: \"usual\" (not built), "), "{refused}");
    }

    #[test]
    fn against_the_saved_part_needs_one_and_a_rewrite_to_the_same_graph_builds_nothing() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                let refused = against_saved(&sent(&board_box()), &Which::Every, plenty()).err().unwrap();
                assert!(refused.contains("give `project`, with the change as `edits`"), "{refused}");
                projects::write("box", &board_box()).unwrap();
                let edits = [edit("const WALL = 2;", "const WALL_SIDES = 1;\nconst WALL = 2 * WALL_SIDES;")];
                let source = service::resolve_script(None, Some("box"), &edits, None).unwrap();
                // No time to build in: the kernel is not asked.
                let none = Within { started: Instant::now(), total: Duration::ZERO, script: script::BACKSTOP };
                let against = against_saved(&source, &Which::Every, none).unwrap();
                assert_eq!(against.untouched(), ["usual", "open", "narrow"]);
                let report = against.report();
                assert_eq!((&report["verdict"], &report["of"]), (&json!("unchanged"), &json!("box")));
                assert!(report["rows"][2]["how"].as_str().unwrap().contains("one graph builds one part"));

                // A check edited alone leaves the bodies and not the rules.
                let edits = [edit("const BOARD_ROOM = 1;", "const BOARD_ROOM = 0.5;")];
                let source = service::resolve_script(None, Some("box"), &edits, None).unwrap();
                let against = against_saved(&source, &Which::Every, none).unwrap();
                assert!(against.untouched().is_empty());
                assert_eq!((&against.report()["verdict"], &against.report()["rows"][0]["bodies"]), (&json!("unchanged"), &json!("unchanged")));
                assert!(against.report()["rows"][0]["rules"].as_str().unwrap().contains("checks"));

                // With no time, a change that has to be built is not compared, and not called unchanged.
                let edits = [edit("const DEPTH = 40;", "const DEPTH = 41.3;")];
                let source = service::resolve_script(None, Some("box"), &edits, None).unwrap();
                let against = against_saved(&source, &Which::Every, none).unwrap();
                assert_eq!(against.report()["verdict"], "unfinished");
                assert!(against.untouched().is_empty());
            })
        })
    }

    #[test]
    #[ignore = "needs the kernel worker"]
    fn every_variant_is_judged_and_told_from_the_part_as_it_opens() {
        let source = sent(&board_box());
        let declared = declared(&source, script::BACKSTOP).unwrap().unwrap();
        let swept = sweep(&source, declared, &Which::Every, plenty()).unwrap();
        let report = swept.report();
        assert_eq!((&report["verdict"], &report["judged"], &report["failed"]), (&json!("failed"), &json!("3 of 3"), &json!(["narrow"])));
        assert_eq!(report["same_in_every"], "passed");
        let rows = report["rows"].as_array().unwrap();
        assert_eq!((&rows[0]["opens"], &rows[0]["checks"], &rows[0]["volume_mm3"]), (&json!(true), &json!("3 passed"), &json!(21135.915)));
        assert_eq!(rows[1]["against_usual"], json!({ "same": 3, "gone": ["lid"] }));
        assert_eq!(rows[2]["against_usual"], json!({ "same": 2, "reshaped": ["tray", "lid"] }));
        assert_eq!(rows[2]["failing"][0], "clear board↔tray atLeast 1 measured 0.5 mm (the board must drop in)");
        assert_eq!(rows[2]["params"], json!({ "width": 65, "lid": true, "screws": 2 }));
    }

    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_body_stated_the_same_that_is_not_and_a_variant_that_is_only_a_position() {
        let source = sent(
            "const p = partParams({ open: 0, r: 3 }, { variants: { shut: {}, open: { open: 25 }, thick: { r: 4 } } });\n\
             const base = box(40, 20, 4);\n\
             const lid = box(40, 20, 3).at(0, p.open, 10);\n\
             const pin = cylinder(p.r, 4).at(p.open, 0, 20);\n\
             return { base, lid, pin, checks: [{ sameInEvery: [\"pin\"], why: \"one pin is bought\" }, { sameInEvery: \"base\", inPlace: true }] };",
        );
        let declared = declared(&source, script::BACKSTOP).unwrap().unwrap();
        let swept = sweep(&source, declared, &Which::Every, plenty()).unwrap();
        // The pin that only moved is the same pin; the thicker one is not.
        assert_eq!(swept.same.unequal.len(), 1, "{:?}", swept.same.unequal);
        assert!(swept.same.unequal[0].starts_with("`pin` is not the same in every variant: in \"thick\", against \"shut\", 3 of its 3 faces changed"), "{:?}", swept.same.unequal);
        assert!(swept.same.unequal[0].ends_with("(one pin is bought)"));
        let report = swept.report();
        assert_eq!(report["verdict"], "failed", "a part whose variants break what it states fails, though each passes alone");
        assert!(swept.pass(None, "export_part").unwrap_err().contains("`pin` is not the same in every variant"));
        let note = report["notes"][0].as_str().unwrap();
        assert!(note.starts_with("\"open\" differs from \"shut\" only by where lid and pin stands: one part in two positions."), "{note}");
    }

    #[test]
    #[ignore = "needs the kernel worker"]
    fn an_edit_is_held_against_the_saved_part_in_every_variant() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                projects::write("box", &board_box()).unwrap();
                let against = |old: &str, new: &str| {
                    let source = service::resolve_script(None, Some("box"), &[edit(old, new)], None).unwrap();
                    against_saved(&source, &Which::Every, plenty()).unwrap()
                };
                // The same stud reached by another route: built both ways, and the same.
                let moved_back = against("cylinder(3, 2).at(0, 0, WALL + 1)", "cylinder(3, 2).at(0, 0, 5).at(0, 0, WALL - 4)");
                assert_eq!(moved_back.untouched(), ["usual", "open", "narrow"]);
                assert!(moved_back.report()["rows"][0]["how"].as_str().unwrap().starts_with("1 of 4 bodies built both ways, every face and edge where it was"));

                let nudged = against("cylinder(3, 2).at(0, 0, WALL + 1)", "cylinder(3, 2).at(0, 0.002, WALL + 1)").report();
                assert_eq!((&nudged["verdict"], &nudged["changed"]), (&json!("changed"), &json!(["usual", "open", "narrow"])));
                assert_eq!(nudged["rows"][1]["changes"], json!(["`stud`: moved 0.002 mm by [0, 0.002, 0]"]));

                // A change only one variant reaches leaves the others alone.
                let narrower = against("narrow: { width: 65 }", "narrow: { width: 68 }");
                assert_eq!(narrower.untouched(), ["usual", "open"]);
                let report = narrower.report();
                assert_eq!(report["changed"], json!(["narrow"]));
                assert!(report["rows"][2]["changes"][0].as_str().unwrap().contains("size [65, 40, 20] → [68, 40, 20]"), "{report}");

                let renamed = against("variants: { usual: {}, open: {", "variants: { usual: {}, lidless: {").report();
                assert_eq!(renamed["rows"][1]["bodies"], "new: the saved part has no such variant");
                assert_eq!((&renamed["rows"][3]["variant"], &renamed["rows"][3]["bodies"]), (&json!("open"), &json!("gone: the edited part has no such variant")));
            })
        })
    }
}
