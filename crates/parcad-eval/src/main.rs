//! The eval corpus: a bucket of parts with expected measurements.
//!
//!     cargo run -p parcad-eval                 # run everything
//!     cargo run -p parcad-eval -- --case bracket
//!     cargo run -p parcad-eval -- --update
//!     cargo run -p parcad-eval -- --jobs 1     # one case at a time
//!     cargo run -p parcad-eval -- --shard 3/8  # the third of eight machines' shares
//!     cargo run -p parcad-eval -- --step       # read every part's STEP file back too
//!
//! Two things it exists to catch, which nothing else here does:
//!
//! - **silent geometry drift.** OCCT returns valid-looking wrong answers
//!   routinely, and the numbers in docs/ROADMAP.md were hand-maintained prose.
//!   Recording them per case makes a changed volume a red line rather than a
//!   thing someone might notice.
//! - **a refusal that stops refusing.** "Refuse rather than approximate" is a
//!   stated design rule with, until now, no mechanical enforcement. The refusal
//!   cases assert both the error variant and the words the message must contain,
//!   because a refusal that does not name the fix is half-built.
//!
//! `--update` rewrites the recorded values in place after printing the diff, so
//! an intended change is cheap to accept and an unintended one is still seen.

mod case;
mod render;
mod run;
mod step_text;

use anyhow::{Context, Result};
use case::{Case, Expect, Mismatch, RefusalKind, Tolerance};
use run::Outcome;
use std::path::{Path, PathBuf};

/// Repository root, fixed at compile time so the harness works from any cwd.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// The label each verdict line carries, and the key a case file uses. There
/// is one kernel; the name stays so a line reads the same as it always has.
const KERNEL: &str = "brep";

struct Args {
    filter: Option<String>,
    update: bool,
    /// How many cases run at once; half the machine's threads unless `--jobs` says.
    jobs: usize,
    /// This machine's share and how many there are, counted from one.
    shard: Option<(usize, usize)>,
    /// Hold every part's STEP file to it, not only where a case asks.
    step: bool,
}

fn parse_shard(text: &str) -> Option<(usize, usize)> {
    let (which, of) = text.split_once('/')?;
    let (which, of) = (which.parse().ok()?, of.parse().ok()?);
    (1..=of).contains(&which).then_some((which, of))
}

fn parse_args() -> Result<Args> {
    let mut filter = None;
    let mut update = false;
    let mut shard = None;
    let mut step = false;
    let mut jobs = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));

    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--case" => filter = Some(it.next().context("--case needs a name or substring")?),
            "--backend" => {
                let name = it.next().context("--backend needs a name")?;
                if name != "brep" {
                    anyhow::bail!(
                        "--backend {name:?}: the implicit backend is gone and the exact kernel is \
                         the only one, so every case runs on it; drop the flag"
                    );
                }
                eprintln!("--backend brep is the only kernel there is; the flag does nothing");
            }
            "--update" => update = true,
            "--step" => step = true,
            "--jobs" => {
                let n = it.next().context("--jobs needs a number")?;
                jobs = n.parse().ok().filter(|&j: &usize| j > 0).with_context(|| format!("--jobs {n:?}: give a whole number above zero"))?;
            }
            "--shard" => {
                let text = it.next().context("--shard needs a share, such as 3/8")?;
                shard = Some(parse_shard(&text).with_context(|| format!("--shard {text:?}: give which share and of how many, such as 3/8"))?);
            }
            "-h" | "--help" => {
                eprintln!(
                    "usage: parcad-eval [--case NAME] [--update] [--jobs N] [--shard K/N] [--step]\n\
                     \n\
                     Runs every case in eval/cases against the recorded measurements.\n\
                     --update rewrites those measurements from what was observed.\n\
                     --jobs N runs N cases at once (default: half the machine's threads).\n\
                     --shard K/N runs the Kth of N shares, which between them hold every case once.\n\
                     --step writes every part as STEP too, reads it back and compares faces and volume."
                );
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown flag {other:?}; try --help"),
        }
    }

    if step && update {
        anyhow::bail!("--step checks files and --update records measurements; run one, then the other");
    }
    Ok(Args { filter, update, jobs, shard, step })
}

/// Which of `costs` the `which`th of `of` machines takes, dearest first: each is
/// dealt to the machine with the least so far, so the slow parts spread out, and
/// a machine begins with its slowest while there is something to run beside it.
fn share(costs: &[f64], (which, of): (usize, usize)) -> Vec<usize> {
    let mut order: Vec<usize> = (0..costs.len()).collect();
    order.sort_by(|&a, &b| costs[b].total_cmp(&costs[a]).then(a.cmp(&b)));
    let mut held = vec![0.0; of];
    let mut mine = Vec::new();
    for case in order {
        let least = (0..of).min_by(|&a, &b| f64::total_cmp(&held[a], &held[b])).expect("at least one share");
        held[least] += costs[case];
        if least + 1 == which {
            mine.push(case);
        }
    }
    mine
}

/// What a case is likely to cost, for dealing. One that states a budget is slow
/// and takes about a third of it; one that does not takes a second.
fn likely_cost(case: &Case) -> f64 {
    let stated = case.brep.as_ref().and_then(|expect| expect.timeout_s);
    stated.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(4.0)
}

fn load_cases(root: &Path, filter: Option<&str>) -> Result<Vec<(PathBuf, Case)>> {
    let dir = root.join("eval/cases");
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("reading the corpus at {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    entries.sort();

    let mut cases = Vec::new();
    for path in entries {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let c: Case = serde_json::from_str(&text)
            .with_context(|| format!("parsing {} as a case", path.display()))?;
        if filter.is_some_and(|f| !c.name.contains(f)) {
            continue;
        }
        cases.push((path, c));
    }
    Ok(cases)
}

/// One line per case, plus indented detail for anything wrong.
enum Verdict {
    Pass(String),
    Fail(Vec<Mismatch>),
    Updated(String),
    Skipped(String),
    /// Failed as its `known_defect` note says it would.
    KnownDefect(String, Vec<Mismatch>),
    /// Passed while still marked as a known defect. Fails the run: the marker
    /// is now a lie, and a stale one hides the next regression in that area.
    Fixed(String),
}

/// Returns the verdict, whether anything was written back into `expect`, and
/// the longest single wait on the kernel, which is what the case's budget
/// bounds.
fn evaluate(expect: &mut Expect, doc: &parcad_core::graph::Doc, sized: &[parcad_evaluation::SizedHole], update: bool) -> (Verdict, bool, std::time::Duration) {
    let (verdict, recorded, waited) = judge(expect, doc, sized, update);
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let here = expect.known_defect_on.is_empty() || expect.known_defect_on.contains(&platform);
    let Some(reason) = expect.known_defect.clone().filter(|_| here) else {
        return (verdict, recorded, waited);
    };
    let verdict = match verdict {
        Verdict::Fail(bad) => Verdict::KnownDefect(reason, bad),
        Verdict::Pass(s) | Verdict::Updated(s) => Verdict::Fixed(s),
        // A skip proves nothing either way, so it stays a skip.
        other => other,
    };
    // Never record over a known defect: that would write the wrong answer down
    // as the expected one, which is the exact failure this marker prevents.
    (verdict, false, waited)
}

/// The kernel's budget for a case: its own when it states one, never less
/// than the host's default.
fn budget(expect: &Expect) -> std::time::Duration {
    let default = parcad_occt::default_timeout();
    expect
        .timeout_s
        .filter(|s| s.is_finite() && *s > 0.0)
        .map(std::time::Duration::from_secs_f64)
        .map_or(default, |stated| stated.max(default))
}

fn judge(expect: &mut Expect, doc: &parcad_core::graph::Doc, sized: &[parcad_evaluation::SizedHole], update: bool) -> (Verdict, bool, std::time::Duration) {
    let timeout = budget(expect);
    let started = std::time::Instant::now();
    let outcome = run::run_brep(doc, sized, timeout, expect.mesh_for.unwrap_or_default());
    let mut waited = started.elapsed();

    let (verdict, recorded) = match (&expect.refuses, outcome) {
        // Required to refuse, and did.
        (Some(refusal), Outcome::Refused { kind, message }) => {
            let mut bad = case::check_refusal(refusal, kind, &message);
            if let Some(suggestion) = &refusal.builds_with {
                let started = std::time::Instant::now();
                bad.extend(rebuild_suggestion(suggestion, doc, &message, timeout));
                waited = waited.max(started.elapsed());
            }
            let v = if bad.is_empty() {
                Verdict::Pass(format!("refused as required ({kind:?})"))
            } else {
                Verdict::Fail(bad)
            };
            // A refusal case records nothing: its expectation is the wording of
            // the message, which is an editorial choice, not a measurement.
            (v, false)
        }
        (Some(refusal), Outcome::Measured(o)) if refusal.or_builds.as_ref().is_some_and(|whole| whole.matches(&o)) => (
            Verdict::Pass(format!("built whole instead of refusing: {:.2} mm³", o.volume_mm3)),
            false,
        ),
        // Required to refuse, but produced a part. This is the failure mode the
        // whole refusal corpus exists for: a believable but wrong answer.
        (Some(refusal), Outcome::Measured(o)) => (
            Verdict::Fail(vec![Mismatch {
                field: "refusal".into(),
                detail: format!(
                    "expected {:?}, but the kernel produced a {:.2} x {:.2} x {:.2} mm part \
                     of {:.2} mm³ instead of refusing",
                    refusal.kind, o.size[0], o.size[1], o.size[2], o.volume_mm3
                ),
            }]),
            false,
        ),
        // Required to build, but refused.
        (None, Outcome::Refused { kind, message }) => {
            let v = if kind == RefusalKind::Host {
                Verdict::Skipped(message)
            } else {
                Verdict::Fail(vec![Mismatch {
                    field: "evaluation".into(),
                    detail: format!("{kind:?}: {message}"),
                }])
            };
            (v, false)
        }
        // Required to build, and did.
        (None, Outcome::Measured(o)) => {
            let mut bad = case::check(expect, &o, Tolerance::exact());
            if let Some(perception) = &expect.perception {
                let started = std::time::Instant::now();
                let answer = run::perceive(doc, perception, timeout);
                waited = waited.max(started.elapsed());
                match answer {
                    Ok(answer) => bad.extend(case::check_perception(
                        perception,
                        &answer,
                        &expect.tolerance_or(Tolerance::exact()),
                    )),
                    Err(message) => bad.push(Mismatch {
                        field: "perception".into(),
                        detail: message,
                    }),
                }
            }
            if !expect.renders.is_empty() {
                bad.extend(render::check(doc, &expect.renders));
            }
            let (moved, mut disagreed, spent) = judge_fits(expect, doc, timeout, update);
            waited = waited.max(spent);
            bad.extend(moved);
            if expect.step_reads_back {
                let started = std::time::Instant::now();
                disagreed.extend(run::step_read_back(doc, timeout, &o));
                waited = waited.max(started.elapsed());
            }
            if expect.pairs_carried_over {
                let started = std::time::Instant::now();
                disagreed.extend(run::carried_pairs(doc, timeout, &o.between_bodies, &expect.tolerance_or(Tolerance::exact())));
                waited = waited.max(started.elapsed());
            }
            if !o.between_bodies.is_empty() {
                let started = std::time::Instant::now();
                disagreed.extend(run::bounded_pairs(doc, timeout, &o.between_bodies, expect.pairs_carried_over));
                waited = waited.max(started.elapsed());
            }
            let summary = format!(
                "{:.2} x {:.2} x {:.2} mm, {:.2} mm³, {} tris{}",
                o.size[0],
                o.size[1],
                o.size[2],
                o.volume_mm3,
                o.triangles,
                match (o.faces, o.edges, o.curves) {
                    (Some(f), Some(e), Some(c)) => format!(", {f} faces / {e} edges / {c} curves"),
                    _ => String::new(),
                }
            );
            if !disagreed.is_empty() {
                bad.extend(disagreed);
                (Verdict::Fail(bad), false)
            } else if update {
                // Always record, so a case authored with no numbers at all gets
                // filled in. UPDATED is reserved for a value that actually moved
                // outside tolerance — that is the line worth reading.
                case::record(expect, &o);
                let v = if bad.is_empty() {
                    Verdict::Pass(summary)
                } else {
                    Verdict::Updated(summary)
                };
                (v, true)
            } else if bad.is_empty() {
                (Verdict::Pass(summary), false)
            } else {
                (Verdict::Fail(bad), false)
            }
        }
    };
    (verdict, recorded, waited)
}

/// Lay each of the case's references against the part, twice, on the worker
/// that has just evaluated it. Returns where the first answers moved, which
/// `--update` records, and every other failure, which nothing may record: a
/// reference that does not build, or a second answer that differs.
fn judge_fits(
    expect: &mut Expect,
    doc: &parcad_core::graph::Doc,
    timeout: std::time::Duration,
    update: bool,
) -> (Vec<Mismatch>, Vec<Mismatch>, std::time::Duration) {
    let tol = expect.tolerance_or(Tolerance::exact());
    let root = repo_root();
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    let mut waited = std::time::Duration::ZERO;
    for (i, want) in expect.fits.iter_mut().enumerate() {
        let label = format!("fits[{i}]");
        let reference = match run::build_doc(&root, &want.reference, None) {
            Ok((reference, _)) => reference,
            Err(e) => {
                failed.push(Mismatch { field: label, detail: format!("{e:#}") });
                continue;
            }
        };
        let mut answers = Vec::new();
        for _ in 0..2 {
            let started = std::time::Instant::now();
            let answer = run::fit(doc, &reference, timeout);
            waited = waited.max(started.elapsed());
            match answer {
                Ok(answer) => answers.push(answer),
                Err(message) => {
                    failed.push(Mismatch { field: label.clone(), detail: message });
                    break;
                }
            }
        }
        let [first, again] = answers.as_slice() else { continue };
        moved.extend(case::check_fit(want, first, &label, &tol));
        if update {
            case::record_fit(want, first);
        }
        failed.extend(case::check_fit(want, again, &format!("{label}.again"), &tol));
    }
    (moved, failed, waited)
}

/// Build the part again with the value the refusal named, which it says it
/// already built: anything but a closed part is a refusal that lied.
fn rebuild_suggestion(
    suggestion: &case::Suggestion,
    doc: &parcad_core::graph::Doc,
    message: &str,
    timeout: std::time::Duration,
) -> Vec<Mismatch> {
    let fail = |detail: String| vec![Mismatch { field: "builds_with".into(), detail }];
    let value = match suggestion.value(message) {
        Ok(value) => value,
        Err(why) => return fail(why),
    };
    let mut graph = match serde_json::to_value(doc) {
        Ok(graph) => graph,
        Err(e) => return fail(format!("the graph does not serialise: {e}")),
    };
    if suggestion.apply(&mut graph, value) == 0 {
        return fail(format!(
            "no `{}` in the graph is {}; the case names the wrong field or value",
            suggestion.field, suggestion.refused
        ));
    }
    let doc = match parcad_core::envelope::parse_doc(graph) {
        Ok(doc) => doc,
        Err(e) => return fail(format!("with {} = {value}: {e}", suggestion.field)),
    };
    match run::run_brep(&doc, &[], timeout, Default::default()) {
        Outcome::Measured(o) if o.watertight => Vec::new(),
        Outcome::Measured(_) => fail(format!("{} = {value} builds, but not closed", suggestion.field)),
        Outcome::Refused { kind, message } => {
            fail(format!("the refusal says {} = {value} builds; it does not: {kind:?}: {message}", suggestion.field))
        }
    }
}

/// What one case contributed to the run's totals.
enum Tally {
    Passed,
    Failed,
    Skipped,
    Known,
    /// The case says nothing about the kernel, so it counts nowhere.
    Silent,
}

/// One case's report, printed in corpus order whatever order it finished in.
struct CaseRun {
    out: String,
    tally: Tally,
    timing: Option<(String, std::time::Duration, std::time::Duration)>,
    slow: bool,
    rewrote: bool,
    timed_out: bool,
}

fn run_case(root: &Path, path: &Path, mut case: Case, brep_note: Option<&str>, update: bool) -> Result<CaseRun> {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "{}", case.name);
    let _ = writeln!(out, "  {}", case.why);
    let mut run = CaseRun { out: String::new(), tally: Tally::Silent, timing: None, slow: false, rewrote: false, timed_out: false };

    let (doc, sized) = match run::build_doc(root, &case.script, case.variant.as_deref()) {
        Ok(d) => d,
        Err(e) => {
            let message = format!("{e:#}");
            let required = case.brep.as_ref().and_then(|b| b.refuses.as_ref()).filter(|r| r.kind == RefusalKind::Error);
            match required.map(|r| case::check_refusal(r, RefusalKind::Error, &message)) {
                Some(bad) if bad.is_empty() => {
                    let _ = writeln!(out, "  {KERNEL:<9} ok    refused before the kernel, as required\n");
                    run.tally = Tally::Passed;
                }
                Some(bad) => {
                    let _ = writeln!(out, "  {KERNEL:<9} FAIL");
                    for m in bad {
                        let _ = writeln!(out, "            {:<14} {}", m.field, m.detail);
                    }
                    let _ = writeln!(out);
                    run.tally = Tally::Failed;
                }
                None => {
                    let _ = writeln!(out, "  FAIL  {message}\n");
                    run.tally = Tally::Failed;
                }
            }
            run.out = out;
            return Ok(run);
        }
    };

    let mut dirty = false;
    // A case that says nothing about the part is not asserting that it
    // builds. Silence is not a claim.
    if let Some(expect) = case.brep.as_mut() {
        if brep_note.is_some() {
            let _ = writeln!(out, "  {KERNEL:<9} SKIP");
            run.tally = Tally::Skipped;
        } else {
            let (verdict, recorded, spent) = evaluate(expect, &doc, &sized, update);
            let allowed = budget(expect);
            run.timing = Some((case.name.clone(), spent, allowed));
            run.timed_out = spent >= allowed;
            dirty |= recorded;
            match verdict {
                Verdict::Pass(s) => {
                    let _ = writeln!(out, "  {KERNEL:<9} ok    {s}");
                    run.tally = Tally::Passed;
                }
                Verdict::Updated(s) => {
                    let _ = writeln!(out, "  {KERNEL:<9} UPDATED  {s}");
                    run.tally = Tally::Passed;
                }
                Verdict::Fail(bad) => {
                    let _ = writeln!(out, "  {KERNEL:<9} FAIL");
                    for m in bad {
                        let _ = writeln!(out, "            {:<14} {}", m.field, m.detail);
                    }
                    run.tally = Tally::Failed;
                }
                Verdict::Skipped(why) => {
                    let _ = writeln!(out, "  {KERNEL:<9} SKIP  {why}");
                    run.tally = Tally::Skipped;
                }
                Verdict::KnownDefect(reason, bad) => {
                    let _ = writeln!(out, "  {KERNEL:<9} XFAIL {reason}");
                    for m in bad {
                        let _ = writeln!(out, "            {:<14} {}", m.field, m.detail);
                    }
                    run.tally = Tally::Known;
                }
                Verdict::Fixed(s) => {
                    let _ = writeln!(
                        out,
                        "  {KERNEL:<9} FAIL  passed while still marked a known defect — \
                         delete known_defect from the case"
                    );
                    let _ = writeln!(out, "            {s}");
                    run.tally = Tally::Failed;
                }
            }
            // A case that uses most of its budget passes until the day the
            // machine is busy; say so while it still passes.
            if spent > allowed / 2 {
                let _ = writeln!(
                    out,
                    "  {KERNEL:<9} SLOW  {:.1} s of a {:.0} s budget: state a larger `timeout_s` in the case, or make the part cheaper",
                    spent.as_secs_f64(),
                    allowed.as_secs_f64()
                );
                run.slow = true;
            }
        }
    }

    if dirty {
        let text = serde_json::to_string_pretty(&case)? + "\n";
        std::fs::write(path, text).with_context(|| format!("rewriting {}", path.display()))?;
        run.rewrote = true;
    }
    let _ = writeln!(out);
    run.out = out;
    Ok(run)
}

fn main() -> Result<()> {
    let args = parse_args()?;
    let root = repo_root();
    let mut cases = load_cases(&root, args.filter.as_deref())?;
    if let Some(shard) = args.shard {
        let costs: Vec<f64> = cases.iter().map(|(_, case)| likely_cost(case)).collect();
        let mine = share(&costs, shard);
        println!("share {} of {}: {} of {} cases\n", shard.0, shard.1, mine.len(), cases.len());
        cases = mine.into_iter().map(|at| cases[at].clone()).collect();
    }

    if args.step {
        for expect in cases.iter_mut().filter_map(|(_, case)| case.brep.as_mut()) {
            expect.step_reads_back = true;
        }
    }

    if cases.is_empty() {
        anyhow::bail!(
            "no cases matched{}",
            args.filter.map(|f| format!(" {f:?}")).unwrap_or_default()
        );
    }

    // Probe the worker once. Without this, a missing kernel reports as every
    // case failing for the same reason, which buries the one line that says
    // how to fix it.
    let brep_note = run::brep_available().err();
    if let Some(note) = &brep_note {
        println!("skipping every case: {note}\n");
    }

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut known = 0usize;
    let mut updated_files = 0usize;
    let mut slow = 0usize;
    let mut rerun_alone = 0usize;
    let mut timings: Vec<(String, std::time::Duration, std::time::Duration)> = Vec::new();
    let mut first_error = None;

    // Cases share nothing but the worker pool, so `jobs` run at once. A case
    // that hits its budget meanwhile is run again with every other case held
    // back, and that run is its verdict: a timeout under the runner's own load
    // says nothing about the part.
    let jobs = args.jobs.min(cases.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let alone = std::sync::RwLock::new(());
    let (tx, rx) = std::sync::mpsc::channel::<(usize, Result<CaseRun>, bool)>();
    std::thread::scope(|s| {
        for _ in 0..jobs {
            let tx = tx.clone();
            let (cases, next, alone, root, brep_note) = (&cases, &next, &alone, &root, brep_note.as_deref());
            s.spawn(move || loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((path, case)) = cases.get(i) else { break };
                let shared = alone.read().unwrap_or_else(|e| e.into_inner());
                let first = run_case(root, path, case.clone(), brep_note, args.update);
                drop(shared);
                let (result, again) = match first {
                    Ok(run) if run.timed_out && jobs > 1 => {
                        let _only = alone.write().unwrap_or_else(|e| e.into_inner());
                        (run_case(root, path, case.clone(), brep_note, args.update), true)
                    }
                    other => (other, false),
                };
                if tx.send((i, result, again)).is_err() {
                    break;
                }
            });
        }
        drop(tx);

        let mut pending = std::collections::BTreeMap::new();
        let mut want = 0usize;
        for (i, result, again) in rx {
            pending.insert(i, (result, again));
            while let Some((result, again)) = pending.remove(&want) {
                want += 1;
                let run = match result {
                    Ok(run) => run,
                    Err(e) => {
                        first_error.get_or_insert(e);
                        continue;
                    }
                };
                print!("{}", run.out);
                if again {
                    println!("  (timed out beside other cases; the verdict above is from a run on its own)\n");
                    rerun_alone += 1;
                }
                match run.tally {
                    Tally::Passed => passed += 1,
                    Tally::Failed => failed += 1,
                    Tally::Skipped => skipped += 1,
                    Tally::Known => known += 1,
                    Tally::Silent => {}
                }
                slow += usize::from(run.slow);
                updated_files += usize::from(run.rewrote);
                timings.extend(run.timing);
            }
        }
    });
    if let Some(e) = first_error {
        return Err(e);
    }

    println!("{passed} passed, {failed} failed, {skipped} skipped, {known} known defect(s)");
    if rerun_alone > 0 {
        println!("{rerun_alone} case(s) timed out beside others and were judged on a run of their own");
    }
    if slow > 0 {
        println!("{slow} case(s) used over half their kernel budget — see SLOW above");
    }
    timings.sort_by(|a, b| (b.1.as_secs_f64() / b.2.as_secs_f64()).total_cmp(&(a.1.as_secs_f64() / a.2.as_secs_f64())));
    println!("nearest their kernel budget, {jobs} case(s) at a time:");
    for (name, spent, allowed) in timings.iter().take(10) {
        println!("  {:>6.1} s of {:>4.0} s  {name}", spent.as_secs_f64(), allowed.as_secs_f64());
    }
    if updated_files > 0 {
        println!("{updated_files} case file(s) rewritten — review the diff before committing");
    }
    // A share's worker came from another machine and is remembered as measured, so a case it skipped is a failure.
    if args.shard.is_some() && skipped > 0 {
        anyhow::bail!("{skipped} case(s) of this share were not measured; the lines marked skipped say why");
    }
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_shard, share};

    #[test]
    fn the_shares_hold_every_case_once() {
        let costs: Vec<f64> = (0..379).map(|i| if i % 40 == 0 { 120.0 + i as f64 } else { 20.0 }).collect();
        for of in [1, 2, 8, 400] {
            let mut dealt: Vec<usize> = (1..=of).flat_map(|which| share(&costs, (which, of))).collect();
            dealt.sort_unstable();
            assert_eq!(dealt, (0..379).collect::<Vec<_>>(), "{of} shares");
        }
    }

    #[test]
    fn the_dearest_cases_are_on_machines_of_their_own() {
        let costs = [5.0, 360.0, 5.0, 180.0, 5.0, 120.0];
        let shares: Vec<_> = (1..=3).map(|which| share(&costs, (which, 3))).collect();
        assert_eq!(shares, [vec![1], vec![3], vec![5, 0, 2, 4]]);
    }

    #[test]
    fn a_share_is_one_of_those_there_are() {
        assert_eq!(parse_shard("3/8"), Some((3, 8)));
        for wrong in ["0/8", "9/8", "3", "3/0", "a/b", ""] {
            assert_eq!(parse_shard(wrong), None, "{wrong:?}");
        }
    }
}
