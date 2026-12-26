# Working on ParCAD

**This file is written for a coding agent.** A human contributor wants
[CONTRIBUTING.md](CONTRIBUTING.md), which is the same rules, shorter. The facts
are identical; only the audience differs.

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), then
[docs/GOTCHAS.md](docs/GOTCHAS.md). Most of what looks like a bug here has
already been diagnosed once.

## The two questions, which are one project

Every piece of work here answers one of two questions, and the good ones answer
both:

> **"How do I model this?"** — what the kernel and the DSL can express.
>
> **"How do I make it easier for someone else to model it?"** — where *someone
> else* is usually a model. The harness and the MCP tools exist so that models
> can make models.

They feed each other, and neither half is finished on its own. A capability only
a person can reach does not compound: it has to be on the agent surface too,
with a description a model that has never seen this repository can act on. And a
part that is hard to author is evidence — `docs/DSL_GAPS.md` was derived that
way, from what fighting the language actually cost.

The corollary is the trap this rule exists to catch. Shipping an *operation* is
not the same as shipping the *outcome*: `loft` landed, was measured exact, and
moved not one part in the reference corpus any closer to building, because the
sections those models need live in a file nothing could read. When work stops
short of the outcome, say so plainly — an honest null result is worth more than
a component reported as progress.

## Build & run

```bash
tools/check.sh                         # everything below that gates a change, in three parallel lanes
tools/check.sh --no-corpus             # workspace tests, host tests on the iterate worker, relay/edge, app, browser host (no release build, no corpus)
tools/check.sh --fast                  # every test that needs no worker + frontend + checks in parallel (iterate profile)
cargo build --locked --profile iterate -p parcad-cli   # the CLI, for the local loop
tools/build-worker.sh                  # B-rep worker, iterate profile: ~3 s after an edit
tools/build-worker.sh --release        # the worker the corpus, benchmarks and bundles run
tools/occt-cache.sh                    # inspect the content-addressed local OCCT install cache (~200 MB)
tools/prune-target.sh --worktrees      # drop builds of past versions, and target/ in idle worktrees
tools/build-photo.sh                   # the photo renderers and their libraries from source: ~5 min cold
tools/build-photo.sh --bundle          # the same where `tauri build --config src-tauri/tauri.photo.conf.json` takes them
cd app && bun install --frozen-lockfile && bun run tauri dev  # from app/
cd app && bun run tauri build           # .app + .dmg; run build-worker.sh --release first
bun tools/run.ts examples/bracket.js > /tmp/bracket.json   # DSL -> intent graph
tools/bench-kernel.sh /tmp/bracket.json                    # medians, and the -O level
cargo run -p parcad-eval               # the geometry + refusal corpus
EMSDK=/path/to/emsdk web/build-kernel.sh   # ParCAD web's two wasm modules; web/README.md
(cd relay && bun test test)            # the relay under wrangler dev
field/run-suite.sh 3                                       # can a model drive this at all?
field/run-case.sh eval/field/does-the-port-meet.md 4       # one case of it
cd app && bun test src                 # editor-side units: the selector grammar
parcad serve                           # the app with no window: UI, API and MCP on 4242
parcad tools; parcad call evaluate_part --set script=@examples/bracket.js   # every MCP tool, from a shell
```

**`cargo build` produces a *dev* app, whatever the profile.** Tauri's
dev/production switch is the `custom-protocol` feature its CLI adds, not
`--release`: a plain `cargo build` embeds no frontend and points the window at
`devUrl`, so launched on its own it serves a working HTTP host behind a blank
window. The app now says so on stderr. Add `--features tauri/custom-protocol`
for a bare binary that carries its UI, or use `tauri build`; docs/GOTCHAS.md has
the measurements.

`tools/check.sh` is wired to git — `pre-commit` runs `--fast`, `pre-push` runs
`--fast` for docs/CI-only pushes, `--no-corpus` for non-geometry code, and the
full pass (including release worker and corpus) whenever kernel/DSL/eval/Cargo
files change (`PARCAD_FULL_CHECK=1` forces full) — and can be wired to Claude
Code as a `Stop` hook that runs in the background and only interrupts on failure.
Neither side travels with a clone: `.claude/` is untracked, and the git hooks
path is a local config.

```bash
git config core.hooksPath .githooks
```

**`--fast` builds no worker and runs no geometry.** It runs every test that needs
no worker, in the `iterate` profile — incremental, optimised, no LTO, using
`cargo-nextest` when installed — in parallel with the frontend and script checks.
It selects the packages the push check does, so a push finds them compiled;
without a ready OpenCASCADE it keeps to the kernel crates. It skips
`tools/build-worker.sh` (relinking 26 MB of OpenCASCADE). Release uses ThinLTO with parallel codegen
units; the edit loop stays on `iterate`: a one-line kernel edit relinks the
worker in ~3 s. A worker refuses a host of the other profile or of other sources,
naming the rebuild. See the profile comments in `Cargo.toml`.

**One check of a kind runs at a time on this machine, and passed content is not
checked again.** `tools/check.sh` takes its turn through `tools/check-turn.py`:
one line for `--fast`, one for the two heavier passes, shared by every checkout,
and never two in one checkout. It prints who is ahead; wait, and do not start
cargo beside it to get there sooner. A pass is remembered for a week by the
content it ran on, so a commit and a push of what just passed run nothing.
`PARCAD_CHECK_AGAIN=1` runs it anyway, `PARCAD_CHECK_NOW=1` skips the line. Never
start a check, or a `git push`, under `taskpolicy`: it takes several times as
long, and is refused. A branch from before 2026-12-24 has no line until it merges
`main`. The tests themselves take seconds: a slow check is waiting for a build.

**Before cargo by hand on `--workspace` or `--features kernel`, run
`source tools/occt-cache.sh && occt_cache_resolve`.** Our scripts do it for you.
Without it cargo cannot see the ready OpenCASCADE and compiles its own: five
minutes of every core and 2 GB.

**Commit from a worktree of your own.** The check reads the whole working tree,
so another session's unfinished edit in a shared checkout fails your commit.

**Disk & worktree hygiene is built into the scripts.** `tools/occt-cache.sh`
caches the ~200 MB OCCT install at `~/.cache/parcad/occt/<triple>-<hash>` and
drops the ~2 GB intermediate CMake build tree once cached (`PARCAD_OCCT_KEEP_BUILD=1`
keeps it when patching OCCT), so every git worktree gets an automatic cache hit
without manual `PARCAD_OCCT_PREBUILT`. `tools/check.sh` ends with
`tools/prune-target.sh --auto 12`, which removes builds of every ParCAD version
but this one and the one before, here and in the worktrees, and all of `target/`
in a worktree unbuilt for two days. Size alone never removes anything: what the
next build would make again stays, over the cap or not. Do **not** share
`CARGO_TARGET_DIR` across concurrent worktrees (lock contention and
`parcad-occt-worker` `BuildId` collisions); use `sccache` in `~/.cargo/config.toml`
instead to share third-party crate builds across worktrees.

**The running app also serves MCP at <http://127.0.0.1:4242/mcp>** — the same
`service.rs` the UI uses. **So does `parcad serve`**, which is the same host
with no window. Most clients reach it through `parcad mcp`, a stdio relay that
hosts one itself when none is running; `brew services start parcad` is only for
clients that connect by URL. The CLI is
also a client of whichever is running — `parcad tools` lists what `/mcp`
offers and `parcad call <tool>` calls it, same names, same arguments, same
reply — so a shell can do everything a model can. Scripts from an agent run in `script.rs`'s QuickJS
sandbox, never in the webview; that is a hard rule, and docs/ROADMAP.md records
why. Parts live in one shared folder (`~/Library/Application Support/parcad` — not
Documents, which macOS guards per app — or
`PARCAD_PROJECTS_DIR`) that the app, the user and MCP all read and write —
`examples/` only seeds it on first run.

**The running app hosts the UI on <http://127.0.0.1:4242>.** A browser there is
the same application as the desktop window, not a cut-down one — same bundle,
same Rust service, same kernel. Under `tauri dev` use <http://localhost:1420>
instead, which proxies `/api` to that port. Move it with `PARCAD_HTTP_PORT` when
running two instances. Nothing in the frontend may branch on which transport it
got; see docs/ARCHITECTURE.md, "One application, two windows".

Root `cargo build` does **not** build OpenCASCADE — that's what `default-members`
is for. Keep it that way; a cold OCCT build is ~5 minutes. Keep the commands
locked: `rust-toolchain.toml`, `Cargo.lock`, `app/bun.lock` are the reproducible
inputs. `tools/build-worker.sh` and `tools/check.sh` automatically reuse the
content-addressed install under `~/.cache/parcad/occt/` across git worktrees
(`PARCAD_OCCT_PREBUILT` still overrides it for CI or custom builds — see
`vendor/occt-sys/PARCAD-CHANGES.md` for what that asserts).

**A project is a `.parcad` folder, and its `.js` files are the only
authoritative files in it.** `part.js` is the entry every build runs; the
modules beside it (`lib.js`, `bodies/key.js`) are what it imports with plain
`import { f } from "./lib.js"`, rewritten for every runner by
`app/src/modules.ts` — two files importing each other are refused, as KCL
does. Snapshots, restores and the thumbnail's key cover every one of them, so
a library edit is never invisible. `README.md` and `preview.png` beside them
are derived and disposable — the app rewrites them on save, from *measured*
values (the thumbnail whenever the files it is keyed to change), and nothing
reads them back as fact. `parcad.json` holds what a person set: title, tags, and the bodies
the window hides — a view, never what the part is. A loose `.js` is still a project and must
stay one. Seeding records what it has placed in `.seeded` rather than checking
whether a path is occupied: a part the user moved into a folder of their own is
not a part that is missing. See docs/ARCHITECTURE.md, "Projects are files, not
fixtures".

**No graph JSON is checked in, deliberately.** `examples/` and `eval/cases/` hold
DSL scripts; generate a graph when you need one. A checked-in graph doesn't fail
when `dsl.ts` changes under it — it just quietly describes an older part. The old
`examples/bracket.json` went three edge treatments stale unnoticed.

## Conventions

**A part runs inside a block of its own.** Every runner compiles
`new Function(...names, __parcadPartBody(source))`, so a part's `const hole`
shadows the DSL's `hole` instead of failing to parse, and a new export breaks no
saved part. Reading the export above the part's own declaration is a
ReferenceError each runner explains with `__parcadShadowedBuiltinMessage`. A new
runner uses the same wrapper, or its line numbers are one off.

**A DSL doc comment is written for a model writing a part.** `read_docs` serves
it: one sentence, the rules as bullets, one self-contained `@example` that
builds. Reasons and history go under `@remarks`, which only `detail: true`
returns; a rule a caller can get wrong never does. Three tests in `docs.rs` hold
reply size, entry length and that every example runs.
docs/WRITING_FOR_MODELS.md is the research behind it, the rules for any tool
reply, description or error, and how to measure a change.

**The product is called ParCAD; everything a machine reads is `parcad`.** The
capitalised name belongs in the titlebar, the window title, `productName`, the
HTML `<title>` and prose. It must never reach an identifier: the bundle id
`dev.parcad.app`, the `parcad` project folder, the `PARCAD_*`
variables, the crate and binary names are all lowercase and stay that way.
Renaming the bundle id makes macOS treat the app as a new one — it re-prompts
for Documents access and orphans its settings — and renaming the project folder
orphans every part the user has saved. `mainBinaryName` pins the executable to
`parcad-app` for the same reason: docs and scripts name that path.

**Units are millimetres. Always.** `Doc::units` records it so a file can't be
silently misread. Anything else is rejected at the door.

**Primitives are centred on the origin**, placed with a separate `Translate`.

**Styling is Tailwind, and `style.css` holds only tokens.** Every colour, font
and step of the type scale is a `@theme` entry, which Tailwind emits as both a
utility and a plain custom property — that is what lets the CodeMirror theme and
the viewport read the same value instead of keeping a second palette in
TypeScript. Appearance lives on the element as utilities.

**A look worn by more than one element is a component, in
`app/src/ui/components/`.** `Button`, `Toggle`, `Field` — each owns its layout,
its variants and whatever small logic the variant implies, and a caller passes
`variant="danger"`, never a class string. A shared class-string constant is what
this replaced: it hands every caller the chance to append a conflicting utility,
and it puts the look somewhere the element that wears it does not mention. Ad-hoc
utilities on a one-off element are still right; a second element wearing the same
ones is the signal to make the component. The only CSS rules left are for
elements CodeMirror renders and names itself, because there is nothing there to
put a class on.

**Except where CodeMirror is already styling it.** Its floating cards — the
hover, the completion list and its details panel, the parameter hints — are
styled by One Dark too, and a rule in `style.css` ties with the theme's on
specificity and then loses on whichever CodeMirror mounted later. Those go
through `EditorView.theme` instead (`app/src/intellisense/theme.ts`), reading
the same `@theme` tokens as `var(--color-…)`, with each class named twice so the
result does not depend on mount order at all. Everything else CodeMirror
renders — a decoration's span, the editor surface — has no competition and
stays in `style.css`.

Two traps, both of which have already cost a session:

- **A variant cannot be "the base plus a different colour".** Conflicting
  utilities resolve by their order in the generated stylesheet, not in the class
  attribute, so a base plus `bg-accent-deep` silently keeps whichever background
  Tailwind emitted last. This is why a component keeps shape and colour in
  separate strings and exposes `layout` for position only — a caller can say
  where a button sits, never what colour it is.
- **Preflight zeroes every margin**, which removes the `margin: auto` a browser
  uses to centre a modal `<dialog>`. Add `m-auto` back.

**Load-bearing knowledge goes in the code, then in a comment, then in
`docs/`.** Names and structure first: a thing you were going to explain is
usually a thing you can make obvious. When it will not go into the code, a
comment is allowed in exactly two cases:

1. the logic introduced is complex, sets up a scenario unique to this codebase,
   or covers a rare corner case;
2. it describes a config field.

Nothing else earns one. Restating the next line is noise, and so is narrating a
change the diff already shows. Strong suggestion: **keep it to one line** — if
the reason needs a paragraph, it is too much context for the margin and belongs
in `docs/` (GOTCHAS, ARCHITECTURE), with a one-line pointer at the code.

The comments already here are the second and third cases in practice — why a
subprocess, why a post-condition, why not Release — and are the only record of
some of it. Don't strip them when refactoring.

**Error messages name the fix.** See `OcctError::Crashed`, or `worker_path()`'s
"build it with … and point PARCAD_OCCT_WORKER at it". An agent-facing tool whose
errors only say what failed is half-built.

**Report measured values, not requested ones.** `deflection_mm` over
`Request::deflection`; tight bounds from geometry over `framing_bounds`.
`PartReport` exists so nothing has to ask a follow-up question.

**Refuse rather than approximate.** Blended intersection and general offsets
both `bail!` with a reason. That's correct — don't add a "close
enough" path.

**Never claim geometry is correct without measuring it.** OCCT returns
valid-looking wrong answers routinely; check volume, bounding box, or face count.
The `-O0` bug survived because the Rust layer was verified and the C++ under it
assumed. `eval/cases/` makes a measurement permanent: add a case with each new
operation, `--update` when a change is intended. A case that's green on a wrong
recorded number is worse than no case — that's what `known_defect` is for.

**And never claim an agent-facing tool works because its output is correct.**
Whether a model *reads* that output is a separate fact, measured separately, and
it has been wrong every time it was checked: a probe flag read inverted, a field
name read as the wrong noun, a tool never called at all, a field the server's
own instructions named that no reply contains. `field/run-suite.sh` puts every
case in `eval/field/` to a small model over the running app's MCP, in both
thinking arms, and keeps the transcripts. The harness under `field/` names no
project — `field/field.toml` does — so it is also the thing to reach for when
measuring somebody else's MCP server; `field/README.md` is written for that
reader.

It grades a trial rather than passing it: **SOUND** is a right answer reached by
the route the case requires, **LUCKY** is a right answer without it, and adding
the two together is how a suite comes to measure the wrong thing — the most
instructive trial on record got the right answer by quoting the part's own
source comment. Run it before calling anything in docs/PERCEPTION.md done, read
`reach` before `sound`, and read the transcript rather than either
(`field/score.py --show`).

## Where things live

| you want to change | file |
|---|---|
| the graph schema / a new op | `crates/parcad-core/src/graph.rs` |
| sections: corners, arcs, rounds, splines, and how they resolve to exact curves | `crates/parcad-core/src/section.rs`, built by `section_wire` in `backend.rs`; `SectionEntry` in `app/src/dsl.ts` is what a model reads |
| how an op becomes a B-rep | `crates/parcad-occt/src/backend.rs` |
| the curvature-continuous section behind `.smooth()`, and the measurement that holds it G2 | `vendor/occt-sys/patches/0006-curvature-continuous-fillet-section.patch` (the section, in `BlendFunc_ConstRad`); `ParcadEdgeTreatment::join_continuity` in `vendor/opencascade/include/history.hxx` (the rails measured); the gate and the three-edge-corner refusal in `backend.rs`'s `Op::Fillet` |
| crash handling, timeouts, breadcrumbs, the worker pool | `crates/parcad-occt/src/host.rs`; `host/trail.rs` reads each thread's breadcrumbs, `host/ask.rs` asks a crashed build again on one thread to name the operation |
| a part's bodies built side by side, and which pieces must share a thread | `crates/parcad-occt/src/backend/ahead.rs` (groups by shared subtree, `HEAVY`, the first refusal; copies of one shape drawn apart, `draw_apart`), `threads.rs` (any work shared between threads, and how many at once), `serve/ahead.rs` (each body measured where it was built), `resident::share_pools`; `vendor/occt-sys/patches/0020-*.patch`; `crates/parcad-occt/examples/side_by_side.rs` compares every reply with the one built alone; docs/ARCHITECTURE.md, "Built side by side" |
| starting a program that works for parcad unseen (the worker, a renderer, `cmd`), so Windows gives it no terminal window | `parcad_child::unseen` in `crates/parcad-child`, never a bare `Command::new` |
| what a worker keeps between requests, and for how many documents | `backend::BuildCache` (built subtrees; `turn_to` and `keep_within` say for how long) and `serve::MeasureCache` (each body's measurement, each pair's fit, each motion pair's sweep), and the serve loop in `crates/parcad-occt/src/bin/worker.rs` |
| a `turns`, `slides`, `moves` or `pushes` check: the units it is folded from, kept, swept side by side, and carried into the next request when the time runs out | `Pair`, `spans`, `sweep` and `fold` in `crates/parcad-occt/src/motion.rs` (a long clearance pair cut into spans of `SPAN_MM`, each unit on `Shape::private_copy`s of bodies meshed afresh, its own budget, stopped once a unit before it decides the check or past `MotionsWithin`), `MeasureCache::motions` in `serve.rs`, `MotionTime` and `ChecksNow` in `service.rs`, `still_to_measure` in `mcp.rs`; what a sweep leaves the kernel out of: `motion/round.rs` (a face the turn carries onto itself, measured once), `motion/nearby.rs` (the pieces the meshes rule out, `STRAY_MM`); docs/ARCHITECTURE.md, "One worker serves many requests" |
| bodies that move as one action, several such actions to a part (`mechanism: { "left key": {...}, ring: {...} }`), and what a check over them reads | `Mechanism` and `Movement`, `mechanismOf` in `app/src/dsl/checks.ts`; on the graph as `Doc::mechanism` for one drive or `Doc::movements` for named ones, both through `Doc::linkages`; `crates/parcad-core/src/mechanism.rs` (the rules, the poses), `judge_movements` in `crates/parcad-evaluation/src/checks/mechanism.rs` (a report a movement, one failure a check); `eval/cases/two-shutters-one-gap.json`; docs/ARCHITECTURE.md, "Movements" |
| playing a part's movements under it, in the window and in a chat: which get a row, the slider, play, what a rebuild keeps | `app/src/movements.ts` (the rules, tested in bun), `app/src/ui/movement-rows.tsx` (the rows, never over the part), `slidersOf` in `app/src/motion.ts` (a reply into sliders); in the window `app/src/standing.ts` poses the bodies, beside the Print view's bed; a switch that becomes a list where its names do not fit is `app/src/ui/components/Choice.tsx`, the variant switch's too |
| how fine a part is meshed, and for whom | `MeshFor` and `SHOWN_DEFLECTION_MM` in `protocol.rs` (the rule), `Fineness` and `MeasureCache::measure` in `serve.rs` (each body at its own, a coarser kept mesh refined), `build_exact` in `service.rs` (an overview build never served to what zooms or prints), the callers' choice in `mcp.rs`'s `measure` and `service::evaluate_to_view`; `MeshSettings` in the vendored wrapper; `crates/parcad-occt/examples/mesh_settings.rs` measures a setting, `parcad --deflection` renders at one; docs/GOTCHAS.md, "A part seen whole is meshed to its size"; kept faces that do not meet are meshed again in `parcad_mesh`, "A kept face met a neighbour meshed finer" |
| what refuses a finished mesh, and in what words | `crates/parcad-occt/src/backstop.rs` (each refusal, and the word a hosted server's totals keep of it: `crates/parcad-host/src/stopped.rs`), `draw` and `finish` in `serve.rs` (a solid's open mesh made again finer first), `Tessellation::welded` in `crates/parcad-core/src/mesh.rs`; `crates/parcad-occt/examples/warm_edits.rs` edits graphs on one warm worker and says which refusals a fresh one does not give; docs/GOTCHAS.md, "A mesh refused on a sound solid" |
| what the window shows while a part it opened is being built, and how long it lets the build run | `app/src/arriving.ts` (when its last picture stands in, and when the wait is long), `ui/part-arriving.tsx` (the picture out of focus, where the part will stand), `ui/kernel-loading.tsx` (a part with no picture); each body drawn as it is finished: `bodiesUntil` in `arriving.ts`, `Viewport.arrive`, kept by `crates/parcad-host/src/service/arriving.rs` and stood on the picture by its `parcad:framed`; `S.drawnPath` is whose geometry is on screen; `patience_of_a_window` in `crates/parcad-host/src/service/builds.rs`, given to a part's first draw and never to an edit's build; `openings` in `engine.ts` drops a build of a part since left |
| the window drawing a part before it is measured | `service::evaluate_first` and `measure_next`, `measureRest` in `app/src/engine.ts`; the worker's half is `Request::drawing`, `Pairs::Held` and `fit_pairs` in `protocol.rs`, `draw` and `finish` in `serve.rs` |
| steps over a hole in a ceiling (`.bridgeHoles()`, `{ on }` for the holes a tag names), and the print check offering them | `crates/parcad-occt/src/stepped.rs` (found on the built solid, `on` kept by a hole's wall or ceiling tags; cut by `Op::BridgeHoles` in `backend.rs`), `planar_supports::band_run` (how far a slot runs); `Bridge::stepped_mm2` in `overhang.rs` is what the fix sentence quotes; docs/GOTCHAS.md, "A stepped bridge is cut where the ceiling says" |
| the angle overhang is measured at, and the user's word that changes it | `OverhangAngle` in `crates/parcad-core/src/brief.rs` (the 45° default, the refusal), `brief: { overhangFromBedDeg }` in `app/src/dsl.ts`; the worker reads it from the doc in `serve::run` and keys `MeasureCache`'s overhang on it; `print_check.overhang_deg_from` says which; `leans` and `under` in `overhang.rs` read a face's lean from its surface and cut it where it crosses that angle |
| a sharp corner an outline drew, flagged by the print check rather than failed | `drawn_corner`, `drawn_tips` and `one_outline` in `crates/parcad-occt/src/perceive/corners.rs` (measured on the solid, `ThicknessSample::corner`); `corner_in_plan` in `crates/parcad-evaluation/src/print/drawn.rs` (in plan, at most `CORNER_MAX_TIP_MM` of point lost); docs/GOTCHAS.md, "A sharp corner drawn in an outline failed the print check" |
| a thin place of one colour that the colour printed beside it carries, so a wing's point does not refuse the 3MF | `mark_beside` in `crates/parcad-occt/src/perceive/beside.rs` (room for a line in another body of the same `printedTogether`, out of a side and never through air; `ThicknessSample::beside`); `in_object` and `PrintFinding::unlaid` in `crates/parcad-evaluation/src/print/drawn.rs`; `judge_wall` in `crates/parcad-evaluation/src/checks/wall.rs`; docs/GOTCHAS.md, "A colour running out failed the print check" |
| how a thread ends (`chamfer` on `threadedRod` and `threadedHole`), and the print check on a thread | `ThreadEnd` and `ThreadForm::ends_volume` in `crates/parcad-core/src/graph.rs` (the closed form the kernel is held to), `build_thread` and `flared_core` in `backend.rs`; `thread_reading` in `perceive.rs` marks a tooth and a squared-off end, `ToothCrest` and `THREAD_END_FIX` in `crates/parcad-evaluation/src/print.rs` judge them; docs/GOTCHAS.md, "Threads: how an end is finished" |
| a hole on its side pointed (`.teardropHoles()`, `{ on }` for the holes a tag names), and the print check offering it | `crates/parcad-occt/src/teardrop.rs` (found on the built solid, each `Hole` with its tags and `Fate`; `why_not` is the refusal for a hole `on` names; cut by `Op::TeardropHoles` in `backend.rs`, the tool carrying the hole's tags under `on` only; measured for the offer per tag, most roof first, by `teardropped` in `overhang.rs`); docs/GOTCHAS.md, "A teardrop is cut where the solid says" |
| a body split into several for the printer (`.splitAt()`, `.pieces()`), and the print check offering it | `Op::SplitAt` and `Op::Piece` in `backend.rs` (one side of a plane square to the way up; one solid of a shape in several), `cut_at` and the `SPLIT_*` rules in `overhang.rs` (each piece measured on its own bed), `thinned` there (the knife edge and the skin a cut leaves); `crates/parcad-occt/examples/split_survey.rs` lists what is offered, part by part; docs/GOTCHAS.md, "A split is measured piece by piece" |
| the line a part is cut along so its halves lock (`.splitAt(at, { up, seam, gap })`), and the measure of whether they do | `READY_SEAMS` in `app/src/dsl/seams.ts` (what each named line looks like: a new one is an entry there and in `eval/seams.json`), `crates/parcad-core/src/seam.rs` (a line fitted to the cut face; the region it bounds), `under_the_seam` in `backend/ops/treatments.rs` (the cut), `crates/parcad-occt/src/seam.rs` (the halves sliced and pulled apart every way, kept between requests by `Kept`); the words are `crates/parcad-evaluation/src/joints.rs`, trimmed for a tool reply in `crates/parcad-host/src/verdict_reply.rs`; `cut_for` in `print_layout.rs` offers it for a piece the bed does not take; `eval/cases/seam-*.json`; docs/ARCHITECTURE.md, "A seam is the user's line" |
| loose pins across a flat cut, the number both sides carry, and pieces that drop into a body (`.splitAt(at, { pins, mark })`, `dropIn({ body, coat })`) | `pinsOf` and `markOf` in `app/src/dsl/seams.ts`, `dropIn` in `joints.ts`; `crates/parcad-core/src/pins.rs` (the pin, which bodies belong together), `backend/ops/joints.rs` (`Pin`, `Mark`, `StepIn`, `PocketFor`), `room.rs` (where there is room), `dropped_in.rs` (does it go in and out); the words are `parcad-evaluation`'s `joints.rs`; docs/ARCHITECTURE.md, "Pins, numbers and pieces that drop in" |
| the ways out an overhang flag offers, each measured, and their order | `BodyPrint::finding` in `crates/parcad-evaluation/src/print.rs`; the kernel measures the turn (`Overhang::least`), the step (`Bridge::stepped_mm2`), the teardrop (`Overhang::teardrop`) and the pieces of a cut at the ceiling (`Overhang::split`, `cut_at` in `overhang.rs`); docs/PERCEPTION.md §27 is why none is left as words |
| a print trick already in the script, named under any verdict | `print::tricks` in `crates/parcad-evaluation/src/print.rs`, set by `service::judged_print_check`: the faces whose first maker (`FaceSummary::made_by`) is a `.teardropHoles()` or `.bridgeHoles()`, the call written back by `Op::print_trick_call`; `reply_budget.rs` drops their face numbers from a tool reply; docs/PERCEPTION.md §29 is the measurement |
| whether two shapes are apart, without optimising a box | `Reach` in `backend.rs`, over `Shape::bounds_enclosing`; docs/GOTCHAS.md, "`BRepBndLib::Add` does not enclose the shape" |
| which body pairs are measured exactly, and the bound on the rest | `Exactly` in `protocol.rs` (the rule; worker and host both read it), `pairs_exactly` in `parcad-evaluation` (what a snapshot's readers rank), `Outline` and `clear_by_at_least` in `backend.rs` (the bound); docs/GOTCHAS.md, "Only the nearest body pairs are measured exactly" |
| which line made a face, in the window: ⌘ over the part, ⌘-click, the pointer over a line | `app/src/made-by.ts` (what is lit when), `provenance.ts` (lines from `made_by` and the creation stacks, tested in bun), `made-by-marks.ts` (the editor's line, steps and scrollbar ticks), `Viewport.setLitFaces` |
| how a part stands on the printer's bed: which bodies print as one piece, their way up, whether each fits, where to cut one that does not, and the bed it is stood on | `crates/parcad-evaluation/src/print_layout.rs`, the one answer the Print view, the 3MF's item transforms and `prints_on` read; the bed itself in `crates/parcad-core/src/printers.rs` (the size a brief states, else a common printer's from its table, else asked for); the `bed` finding and `brief: { supports: true }` in `print/bed.rs`; positions on the bed are for looking at, a slicer arranges; docs/ARCHITECTURE.md, "On the bed" |
| Model or Print in the window and in a chat | `app/src/print-view.ts` (poses, the bed, what turns red), `ui/print-switch.tsx`, `viewer/controls.tsx`; `Viewport.setStage` and `setBodyColor` |
| which faces a problem lights, and holding them while the view turns | `app/src/flagged.ts` (the pointer on a Problems row, a click, Esc), `Viewport.setFlaggedFaces` and `lookOnto`; the numbers are `PrintFinding::faces`, from the worker's `Overhang::down_faces`, and `Verdicts::unlit` keeps them out of a tool reply |
| a chamfer whose two legs differ: which face the distance lies on, and the legs read off the result | `ChamferLegs` in `crates/parcad-core/src/graph.rs` (on the node, not in its recipe, so an older host refuses it); `ChamferSides` and `UnequalLegs` in `backend.rs` (the face resolved per edge, both legs measured and gated); `Shape::chamfer_edges_unequal_with_history` in the vendored wrapper; docs/GOTCHAS.md, "A chamfer with unequal legs is measured" |
| how loosely one body sits in another it rests on: the gap beside a contact, and the check that holds it | `perceive::gap_beside_contact` (faces of the two that look at each other across open space, within `SEATED_REACH_MM`, that no contact holds apart; given up past `SEATED_SEARCH_COST`), called by `fit_measured` in `backend.rs` for a `touching` pair; `gap_mm` and `gap_at_mm` on the wire and in `between_bodies`; `gapAtLeast` and `gapAtMost` on a `touching` check in `crates/parcad-core/src/checks.rs`; `crates/parcad-occt/examples/seated_gaps.rs` lists a part's touching pairs with it; docs/PERCEPTION.md §36 |
| a round body pressed into a smaller round hole: the two cylinders, whether the ring round the bore is whole, whether the axis runs the way the holed body prints | `crates/parcad-occt/src/press_fit.rs`, read off the solid `fit_measured` in `backend.rs` already intersected (`fit_seated`, body pairs only); `BodyFit::press_fit` on the wire, its way up filled in `serve::body_pairs`; geometry only; the sentence, silent under 1.65 % and settled by `brief: { material, holesPrintSmallerByMm, fitsTestPrinted }`, is `PressFitReport` in `crates/parcad-evaluation/src/press_fit.rs`; `crates/parcad-occt/examples/press_fits.rs` lists a part's interfering pairs with it and what reading it cost; docs/NEXT.md, "A press fit that cracks its hole" |
| a part with no edge finished at all, and the second task its reply carries | `EdgeFinish` in `protocol.rs`, counted by `finish::census`; `FormReport` in `crates/parcad-evaluation/src/form.rs`, written last among the verdicts and only when none fails; docs/PERCEPTION.md §35 |
| a hole asked for by what it is ("an M2 self-tap pilot") and drawn at the size that works on the user's printer; the reply that measures each | the sizing in `app/src/dsl.ts`: `standardHole` (each kind's standard and source), `sizeHole` (the briefs' `holeFits`, outermost first, then `holesPrintSmallerByMm` under `drawHolesLarger`), `holeDiameter`, `holeFor`, `counterbore`, `countersink`, `holeCoupon`; `__parcadRunPart`, which runs a script again for a late brief and to trace which primitive each number became; never in the graph, handed over beside it as `SizedHole` (`Script::holes`, `tools/run.ts --holes`); measured off `FaceSummary::made_by` in `crates/parcad-evaluation/src/holes.rs`, set on the reply in `mcp.rs`'s `measure`; `eval/cases/hole-coupon.json`, `holes-of-one-size.json`; docs/GOTCHAS.md, "A number does not say which call returned it" |
| a pair of alike holes that stands unmirrored, and the user's word that it is meant | `crates/parcad-occt/src/mirror.rs` (the rule, over a body's measured faces; `bored` says whether the two are holes), called per body in `serve::run`; on the wire as `Success::unmirrored`; `SymmetryReport` in `crates/parcad-evaluation/src/symmetry.rs` is the `symmetry` verdict, `flagged` until `brief: { asymmetric }` states it (`Brief::asymmetric` in `crates/parcad-core/src/brief.rs`); `unmirrored` in `app/src/ui/problems.tsx` is the window's line; docs/PERCEPTION.md §38 says what it does not decide |
| a corner left sharp beside treated ones, and a blend that stops partway along an edge | `crates/parcad-occt/src/finish.rs`, called per body in `serve::run`; on the wire as `Success::uneven_finish`, in the reply as `FinishFinding` in `parcad-evaluation`; `crates/parcad-occt/examples/finish_audit.rs` runs it over graphs; docs/PERCEPTION.md §28 says what it cannot decide |
| which graph nodes made each face | `FaceMakers` in `backend.rs`, sealed per node by `build_node_afresh` and carried inside `EdgeLineage`; on the wire as `FaceSummary::made_by`; the rule every corpus case is held to is `protocol::made_by_faults`; `crates/parcad-occt/examples/provenance_audit.rs` counts makers by op |
| probes, wall thickness, tag extents on the exact solid | `crates/parcad-occt/src/perceive.rs` |
| the authoring DSL | `app/src/dsl.ts` (shared with `tools/run.ts`) |
| a drawing given as SVG: what is read, and each colour's regions | `app/src/svg-file.ts` (the file into filled shapes, in paint order), `app/src/svg-regions.ts` (those settled into one map, neighbours sharing a border; its constants are every tolerance), `svg` in `app/src/dsl.ts`; `eval/cases/svg-outlines-that-touch.json`; docs/GOTCHAS.md, "A drawing is settled first" |
| a part's own font (`text(…, { font })`): reading it into the glyph table, the stroke measure, where the file is | `crates/parcad-font` (held to `app/src/glyphs.ts` byte for byte by `tests/built_in.rs`), `crates/parcad-host/src/fonts.rs` (the cache by bytes) and `projects::font_path`; each runner's reader: `readFont` in `script.rs`, `/api/font` in `routes.rs` for the window and ParCAD web (`buildWithParts` in `engine.ts`), `readFont` in `tools/run.ts`; `Typeface` in `dsl.ts` takes either table |
| drill and clearance sizes | `METRIC_FASTENERS` in `app/src/dsl.ts` — never a literal in a part |
| a body that is not printed (`.made(sheet(t))`, `.bought()`) and what the print check holds it to | `NamedBody::made` / `bought` in `graph.rs`, `Holding` in `crates/parcad-evaluation/src/print.rs`; the deferred rest is docs/SHEET_GOODS.md |
| one part inside another | `importPart` and `partParams` in `app/src/dsl.ts`; each runner installs its reader with `__parcadReadPartsWith` — `script.rs` (`readPart`, and the cache that checks imported sources), `engine.ts` (`buildWithParts`), `tools/run.ts` (`--parts`) |
| what a part returns: its bodies alone, or in `bodies` beside `brief`, `checks`, `mechanism`, or (saved parts) spread beside them; a key added later is read only beside `bodies` | `holderOfBodies` in `app/src/dsl/build.ts` (when `bodies` is still the group a saved part called so), `PART_KEYS` in `app/src/dsl/modules.ts`, `withBodiesSpread` in `app/src/dsl/imports.ts` (an import gives `jar.lid` either way, and `jar.bodies`); `app/src/returned-keys.test.ts` |
| bodies in groups (`return { base, display: { ring, glass } }`) | `returnedBodies` and `refuseRepeatedNames` in `app/src/dsl/build.ts`; on the graph as `NamedBody::group`, held by `validate_groups` in `doc_validate.rs`; a group's name in a check: `Names` and `Check::pairs` in `crates/parcad-core/src/checks.rs`, `judge_pairs` in `crates/parcad-evaluation/src/checks.rs`; the rows are `app/src/body-tree.ts`, drawn by `ui/part-tree.tsx` and `viewer/controls.tsx`; a tool's `bodies` naming one is `Focus` in `crates/parcad-host/src/reply_budget/focus.rs` |
| a part made in several variants: declaring them (`partParams(defaults, { variants, refuse })`, a default worked out from the others, `importPart(name, { variant })`, a `sameInEvery` check), building any of them, judging every one, and proving an edit moved nothing in any | `readVariants`, `workedOut`, `judgedInOneBuild` in `app/src/dsl.ts` and `__parcadRunPart`'s third argument, never in the graph: what a script declares goes to the host beside it (`Script::variants`); each runner passes the name — `script::build_with`, `engine.ts`, `tools/run.ts --variant`; `crates/parcad-host/src/variants.rs` is the sweep (its order, its clock, `JUDGED`), the rows and the door the writing tools go through; `crates/parcad-evaluation/src/variants.rs` compares two builds of a body face by face, or finds the rigid move between them; `variant` on a `eval/cases/` case; docs/ARCHITECTURE.md, "A part in several variants" |
| the window's variant switch, its marks, and measuring the variants behind the one on screen | `app/src/ui/variant-switch.tsx`; `standingOf` in `ui/problems.tsx` is what a mark says; `app/src/variant-sweep.ts` measures the rest, on `host::on_a_worker_aside` |
| a project in several files: `import` and `export` between part.js and the modules beside it | `app/src/modules.ts` (acorn reads each file and rewrites it line for line as a function body), `__parcadImport` and `__parcadFailure` in `app/src/dsl.ts` (each file run once a build, a missing export or a cycle refused at its line); each runner installs `__parcadReadFilesWith` — `script.rs` (`readFile`, `compile` under the file's own name, `BODIES` and the modules bundle loaded only on a miss), `engine.ts` (`buildWithParts`, from the tabs), `tools/run.ts`; the files on disk are `projects::files`, `read_file`, `write_file`, `digest`; `read_project`'s outline is `service::outline` over `script::file_syntax`; docs/ARCHITECTURE.md, "A project in several files" |
| the window's tab per file | `app/src/project-files.ts` (an editor state per file, rename, remove), `app/src/ui/file-tabs.tsx`; the language service across files is `setFile`/`setActive` in `app/src/intellisense/analyzer.ts` |
| lines, offsets, intersections and convex outlines in the plane | `line2d`, `Line2d`, `hull` in `app/src/dsl.ts` — arithmetic on numbers the script has; nothing reads the built part |
| frames a part names for its neighbours (`.anchor(name, frame)`, `anchors()`, `.mate()`, a frame as a motion's axis): what carries them, across `importPart` too, and what the reply measures | `Site.anchors`, `Shape.anchor`, `Shape.mate`, `withBodyAnchors` and `motionsThroughFrames` in `app/src/dsl.ts`, held in the shape's own coordinates and carried by an allow-list (`CARRYING_OPS`: moves, `cut`, treatments, `shell`, the print tricks keep the base's, never a cutter's; a union merges them by name; `repeat` numbers them `top-0`; anything else drops them, `offset` and `thicken` too since they move the surfaces, and a read names the op); at most `ANCHORS_MEASURED_PER_BODY` of a body are measured; `app/src/anchors.test.ts`; on the graph as `Doc::anchors`, measured by `perceive::off_surface` and `z_leaves` in `serve::run` and reported as `AnchorReport` in `parcad-evaluation`; `read_project`'s list is `readAnchors` in `app/src/modules.ts`; `examples/templates/dev-board.js`, `eval/cases/anchor-*` |
| placing a shape against another's face: frames, tilt, `.in()`, and the way back (`toLocal`, `toWorld`, `reach`) | `Frame`, `frame()`, `Shape.face`, `Shape.frame`, `Shape.in` in `app/src/dsl.ts` — read off the primitives the script made (`Site`, the faces each primitive records), never the built part; text's `PLACEMENTS` build the same `Frame`; `Frame.toLocal` of a frame is a `LocalFrame` of numbers that `in` refuses by name; `app/src/frames.test.ts`, `eval/cases/frame-*`; docs/notes/relative-placement.md is the research and the tier still to build |
| what the app can do at all | `crates/parcad-host/src/service.rs` — never a transport file |
| a part opened again without building it: what is kept on disk, what finds it, and who never has one | `crates/parcad-host/src/disk_cache.rs` (`disk_cache/key.rs` is every input that decides an entry), `service/builds.rs` (the builds in memory in front of it), `service/warm.rs` (a worker given the part afterwards); docs/ARCHITECTURE.md, "One worker serves many requests" |
| the mesh sent to a window as binary rather than JSON | `crates/parcad-host/src/meshed.rs`, `app/src/meshed.ts`; the worker's own reply in `crates/parcad-occt/src/packet.rs` |
| a photo of a part for a person (`photograph_part`, `POST /api/photo`): scenes, materials, the camera, the two renderer processes | `crates/parcad-photo` (`scene.rs` is every number, tested; `trace.rs` builds the OSPRay world, `gpu.rs` and `trace.wgsl` trace the same one on a graphics card; the host half is `lib.rs`, `develop`), `crates/parcad-host/src/photo.rs` (bodies, what each wears, the window's palette, the GPU or CPU chosen), `tools/build-photo.sh` (the libraries from source); docs/ARCHITECTURE.md, "A photo for a person", which says who carries which renderer and why OSPRay is built from source |
| the photo view that follows the camera, and its panel | `app/src/photo-view.ts`, `app/src/ui/photo-pane.tsx`; `crates/parcad-host/src/live_photo.rs` seats a renderer per window, `crates/parcad-photo/src/live.rs` talks to it |
| the lines a printer leaves, in a photo (`layer_lines`) | `crates/parcad-photo/src/layers.rs` (the one table both tracers read), `flats.rs` (faces that lie flat), `edges.rs` (rounded edges) |
| the part in 3D inside a chat client (MCP Apps) | `app/src/viewer/main.ts`, built by `app/vite.viewer.config.ts`; `view_part` and the viewer resource (`VIEWER_URI`) in `mcp.rs`; which client draws it beside the chat rather than in it (Claude's side panel, Antigravity's `aux_pane`) in `crates/parcad-host/src/chat_viewer.rs`; its controls — bodies, Model and Print, the section shared with the window (`app/src/ui/view-tools-panel.tsx`), the movements shared with it too — in `app/src/viewer/controls.tsx`, the poses in `app/src/motion.ts`; pins and drawn areas for the model in `app/src/viewer/marks.ts` (gestures, the pencil), `mark-geometry.ts` (a loop or a line), `mark-view.ts` (what of the part it covers, cut out of the part's own triangles) and `mark-band.ts` (its line at one width), all tested in bun, `mark-drawing.ts`, `mark-words.ts` (what the model reads), over `Viewport.seenFrom`, `entityAt` and `overlay`; the picture of them the model gets in `crates/parcad-host/src/marked_view.rs` over `parcad_core::overlay`; the open view kept live by `crates/parcad-host/src/part_watch.rs`; the mesh packed for it in `crates/parcad-host/src/viewer_pack.rs` and written by `mesh_walk.rs`, read by `app/src/viewer/mesh.ts`, the two held together by `eval/viewer-mesh.json`; what the page may not contain, or Claude's directory refuses it, in `readableByTheDirectory` in `app/vite.viewer.config.ts`; what people do in it counted by `app/src/viewer/tally.ts` into `stats::viewer_used` |
| My parts: a person's saved parts as a page of ChatGPT or Claude, opened from its sidebar | `my_parts` and the page's own `parts_page` in `mcp.rs`, over `crates/parcad-host/src/parts_page.rs` (the listing, pictures sent at a tile's size, `keep_picture`); `app/src/viewer/parts-list.ts` (what is shown and in what order, tested in bun), `parts-page.tsx` (how it looks), `first-requests.ts` (held to the sign-in's by a test); `main.ts` goes between the list and a part, `wayBack` in `controls.tsx` is the way back; the picture drawn without a window is `crates/parcad-core/src/render/card.rs`, those of the shipped parts `parcad draw-examples` in `release.yml`; docs/ARCHITECTURE.md, "My parts" |
| the HTTP and MCP hosts | `crates/parcad-host/src/http.rs`, `mcp.rs` — no Tauri in the crate; the app and `parcad serve` both embed it |
| what the window's project and session routes do, for every host | `crates/parcad-host/src/routes.rs` |
| the host inside a browser tab (ParCAD web) | `crates/parcad-host/src/page.rs`, compiled by `crates/parcad-wasm-host`; `app/src/page/host.ts` and `host-worker.ts` load it — a kernel request pauses the call, which runs again once the page has the answer (docs/ARCHITECTURE.md, "A third host") |
| the kernel inside a browser tab | `crates/parcad-wasm`, request and reply as `parcad_occt::packet`; `app/src/page/kernel.ts` supervises it |
| what people do on parcad.dev, counted by the day | `edge/src/counted.ts` is every name; `edge/client/counter.ts` counts on the page (`app/src/usage.ts` in ParCAD web, `site/app/counts.ts` on the landing page; no other build carries it), `edge/src/page-counts.ts` keeps the totals, `bun edge/tools/page-counts.ts` reads them; `/privacy` in `edge/src/pages.ts` and `PRIVACY.md` bound what a name may be; the chat viewer's own are `app/src/viewer/tally.ts` |
| the landing page | `site/` — every picture and figure on it comes from the MCP tools; its README says which call made each |
| ParCAD web signed in to a hosted account | `app/src/account.ts` (the page as an OAuth client: sign-in, tokens, the bearer on each request), chosen in `app/src/backend.ts`; `app/src/ui/account.tsx` is the control; the edge's half is `windowRoute` in `edge/src/forward.ts` and `BROWSER_CLIENTS`; web/README.md, "Signing in" |
| a hosted server's own assistant, in the window | `app/src/ui/assistant.tsx` (the tab, drawn where `backend.assistant` says the host has one, and for a signed-out page where the account's server does: `assistantOffer` in `edge/src/forward.ts`), `app/src/assistant.ts` (a job started, followed and stopped, and a request typed before the sign-in built after it), `assistant-log.ts` (how its events read), `ui/assistant-invite.tsx` (the strip for a window not showing the tab), `state.chooseEditorTab` (which tab a window opens on); the edge's half is `assistantRoute` and `toAssistant` in `edge/src/forward.ts`, which send it to the service at `ASSISTANT` with the account, the person's bearer and Cloudflare's country; the service is not in this repository; web/README.md, "Signing in" |
| how an agent reaches a ParCAD web tab | `relay/` — a Cloudflare Worker that forwards and keeps nothing; `app/src/ui/agent-link.tsx` is the panel that hands out the link |
| the IPC adapter, the window | `app/src-tauri/src/lib.rs` — the only file that knows there is a webview |
| the host without a window, and its tools from a shell | `parcad serve`, `parcad tools`, `parcad call` in `crates/parcad-cli/src/main.rs` and `call.rs` — the CLI is an MCP client of the running host (or one it hosts for the command), so parity with `mcp.rs` is by construction |
| MCP over stdio, for clients that launch servers | `parcad mcp` in `crates/parcad-cli/src/stdio.rs`, a relay to the running host that becomes the host when there is none; `packaging/plugin/scripts/parcad-mcp` is the one launcher that finds an installed `parcad` |
| the Claude Code and Codex plugin | `packaging/plugin/`, listed by `.claude-plugin/marketplace.json` and `.agents/plugins/marketplace.json`; its README says how to release and submit it |
| the plugin in Claude's directory | `packaging/claude-plugin/` — the same skills pointed at mcp.parcad.dev, with no local server or scripts, which the directory takes only from a Verified organisation; `tools/publish-claude-plugin.sh` copies it to `ierehon1905/parcad-claude-plugin`, the repository the directory reads |
| the MCP bundle and its registry entry | `packaging/mcpb/` — packed by the release workflow; its README is the per-release checklist |
| what a release does once its tag is pushed, and what it takes from an earlier build | `.github/workflows/release.yml` over `packaging/release/*.py` (`plan`, `server`, `deployed`, `retry`, each tested on GitHub's own records); the notes it publishes are `packaging/notes/<version>.md`; packaging/README.md, "On each release" |
| how the hosted server's image is built and tested, and what a build goes on from | `.github/workflows/hosted.yml`; `packaging/release/kept.py` (a `target/` carried between runs), `geometry.py` (everything the corpus can depend on: a new crate or folder counts until it is named there), `parcad-eval --shard K/N` |
| how the hosted box takes a new version, and goes back | `packaging/hetzner/parcad-upgrade`, rehearsed by `test-upgrade.sh` there |
| which package managers carry parcad, and how a release reaches them | `packaging/README.md`; manifests are templates filled by `packaging/render.py` in `.github/workflows/publish.yml` |
| the sandbox agent scripts run in | `crates/parcad-host/src/script.rs` |
| opening the part in the user's own editor, and which one | `service::open_in_editor` — never the system's `.js` handler, which is a browser; the pencil is in `app/src/ui/titlebar.tsx` |
| where parts are stored | `crates/parcad-host/src/projects.rs` — a `.parcad` folder per part |
| what changed in a saved part, when, and who changed it | `crates/parcad-host/src/journal.rs`, read off the versions `versions.rs` puts aside (a window's saves are one change until a ten-minute pause or an hour; the newest 25 stay, then one a day and one a week); served by `list_snapshots`, `read_project`'s `last_change` and `version`; docs/PERCEPTION.md §43 is the measurement |
| what an export is called, and which file a hosted link fetches | `service::export_name` (the project's name, then the body's) and `keep_export` (a linked export sits under a folder named for its bytes, so its link never serves a later part); `storage::sweep_exports` removes both when the link expires |
| a hosted server's daily totals of calls, builds and failures, and what they may never hold | `crates/parcad-host/src/stats.rs`, kept with `parcad serve --hosted --stats-dir DIR`, read with `parcad stats DIR`; which mistake a failed call was is `mistakes.rs` (a name only from its list or the DSL's own calls; its tests make each common mistake and read the name back); the privacy notice in `edge/src/pages.ts` bounds what a total may be |
| whether the people who sign up get on: who joined, built, got a file, came back, and what stopped the rest | `crates/parcad-host/src/people.rs`: a person is an account the edge made (`TenantId::signed_up`), their mark is `.progress.json` in their folder, the counts are `people.json` beside the totals, read with `parcad people DIR`; a save is counted by its part's age in `projects::counted_save`; docs/HOSTING.md, "How people get on" |
| the parts picker: folders, new part, rename, trash | `app/src/ui/project-browser.tsx`, rules in `app/src/projects.ts` |
| which thumbnails are stale, and drawing them in the background | `app/src/thumbnails.ts`; the key is `Drawn` in `projects.rs`, the mesh `routes::build_project` |
| how the frontend calls the backend | `app/src/backend.ts` — the only module that knows there are two |
| the selector grammar | `selectors.rs` **and** `app/src/selectors.ts` — see below |
| what the editor marks as you type | `app/src/selector-lint.ts` |
| completion, hover, signature help and type errors in the editor | `app/src/intellisense/` — a TypeScript language service over `dsl.ts` itself, in a worker; `analyzer.ts` is the whole of it and runs in bun, `part-file.ts` is why a part compiles at all |
| how those cards look | `app/src/intellisense/theme.ts` — a CodeMirror theme, not `style.css`; see the styling rules above for why |
| what another editor needs to read a part | `crates/parcad-host/src/editor_types.rs` — `jsconfig.json` and `.types/` beside the parts, from `script::surface()`; docs/GOTCHAS.md has the three things it gets wrong if you change it |
| what a treatment hover says, and offers to edit | `app/src/treatment-info.ts` (content), `treatment-hover.tsx` (the extension) |
| the window's layout, and the keys | `app/src/app.tsx` |
| the window as narrow as a phone | `max-md:` on the panes in `app/src/app.tsx` (the part above the editor pane, the sidebar over both) and on the titlebar, which keeps the part, its file and the account; `state.narrow` for what a class cannot say; under a phone's keyboard the window is laid out in what stays visible (`state.watchVisibleHeight`, steadied by `visible-height.ts`), one finger cannot drag the page (`holdPage` in `hold-touches.ts`), the titlebar waits (`keyboardUp`) and the assistant's pane is its field and button (`askingOnPhone`) |
| the evaluation cycle, saving, the live session | `app/src/engine.ts` — machinery, not components |
| what the whole window shares | `app/src/state.ts` — signals; nothing there derives a measurement |
| the icon for an operation | `app/src/ui/icons.tsx` — one drawing per name, one frame for all of them |
| which ops the palette offers, and their signatures | `app/src/ops.ts` |
| what pressing one writes, and where the caret lands | `app/src/snippet.ts` |
| how the palette is drawn | `app/src/ui/op-palette.tsx` |
| the section controls | `app/src/ui/view-tools.tsx` — on the viewport, not the titlebar; the row they share with Model, Print and Photo, in the window and in a chat, is `app/src/ui/components/ViewBar.tsx`: too narrow for both, one goes under the other |
| any control's tooltip | `tip()` from `app/src/ui/tooltip.tsx`, spread onto the element |
| how it looks | `app/src/viewport.ts`, `app/src/outline.ts` |
| which kernel edges are edges at all, and which are drawn lighter | `backend::logical_edges` over `parcad_join` in `vendor/opencascade/include/surfacing.hxx` (crease, tangent or split; a split of one surface is no edge, and its tolerances are `smooth()`'s own); `EdgeCurve::tangent` on the wire; `SceneLook.edges.tangent` in `app/src/viewport.ts` is its weight; `crates/parcad-occt/examples/edge_continuity.rs` tallies a part's edges by how their faces meet; docs/GOTCHAS.md, "A smooth blend drew half of its boundaries" |
| which points an edge line is drawn through | `edge_curves` in `crates/parcad-occt/src/serve.rs` — the mesh's own nodes on the edge (`Edge::polygon_on`), never fresh samples of the curve; docs/GOTCHAS.md, "An edge drawn from its own samples dashes on a curved face" |
| colours, type, the design tokens | `@theme` in `app/src/style.css` — never a literal in a component |
| what "still correct" means | `eval/cases/*.json`, `eval/scripts/*.js` |
| the seed parts | `examples/*.js` — indexed in `examples/README.md`; copied into the project folder on first run, not read by the picker. Changing one does **not** change the user's copy: see `examples/fusion360/README.md`, "A seeded copy is frozen" |
| what the DSL makes hard | `docs/DSL_GAPS.md` |
| why edge selection needs a scope, and what replaces it | `docs/SELECTORS.md` |
| which op to add next, and why not the others | `docs/OP_ROADMAP.md` |
| which of all the open fronts to do first | `docs/NEXT.md` |
| measuring a part without looking at it | `crates/parcad-occt/src/perceive.rs`, reached as `probe_part` and `measure_wall_thickness` |
| whether the part fits the thing it holds | `check_fit` (MCP), `parcad --fit REFERENCE.json` (CLI), both over `service::check_fit` and `backend::check_fit`; the reference is a script, usually one `box` placed where the object sits |
| reading a foreign STEP export into authorable numbers | `StepProbe` in `crates/parcad-occt/src/protocol.rs`; CLI `parcad --probe-step`, MCP `probe_step_export`, both over `service::probe_step` — the C++ half is `Shape_geometry_json` in the vendored wrapper |
| cutting a part open to see inside it | `view.rs`'s `Section`, then `render.rs` for the agent and `app/src/viewport.ts` for the window |
| a close-up in `views`: which place a tag or a point means, the side it is looked at from, what is written on the picture | `crates/parcad-core/src/close_up.rs` (`aim` picks side and frame, `features` joins the letters of a label into one place, `caption` and `inset` say where it is), over the distances in `nearest.rs`; what a caller may write in `views` and its schema in `crates/parcad-host/src/close_up.rs` (`Shot`); drawn by `service::render`, meshed for looking close (`Look::mesh_for`); a `section` belongs to one picture; docs/PERCEPTION.md §46 |
| the colours and names of the bodies in a cut picture, and the line where two meet | `crates/parcad-core/src/cut_bodies.rs` (who is cut, the colour each gets from the tags' palette, where its name fits, how dim what stands behind the cut is), painted and named by `service::render`; the line is `is_between_cut_bodies` in `render.rs`; which bodies a close-up leaves out because they hide the place is `aim_uncovered` in `close_up.rs`; docs/PERCEPTION.md §47 |
| what an agent can see, and what to tell it instead | `docs/PERCEPTION.md` |
| what an agent can *read* about the language | `crates/parcad-host/src/docs.rs` — generated from `dsl.ts`, never written beside it |
| how long a tool reply may be, which items each list keeps, and what it says about the rest | `crates/parcad-host/src/reply_budget.rs` (`hold` halves every list, and gives room back in `EASED`'s order where that cut what a verdict rests on) — evaluate_part and edit_part there, probe_part, list_entities and measure_wall_thickness through its `fits`; the MCP reply only, the window gets every pair |
| what `tools/list` may cost a model | `TOOL_*_CHARS` in `crates/parcad-host/src/mcp.rs`, held by `the_tool_list_fits_what_a_model_reads`; output schemas keep types and no prose (`without_prose`) |
| how to write tools, replies, errors and docs a model reads, the evidence, and how to prove a change helped | `docs/WRITING_FOR_MODELS.md` |
| whether a model can *read* a tool | `eval/field/*.md`, run by `field/run-suite.sh` |
| which server that harness is pointed at | `field/field.toml` — the only file under `field/` that names parcad |
| what a model does when its client shows it no server instructions | `field/no-instructions.py`, a proxy in front of the host under test; a rule every route must read opens the description of the tool it calls — docs/PERCEPTION.md §32 |
| whether the DSL, the core and the kernel agree about a section | `eval/sections.json`, read by `agrees_with_the_shared_section_corpus` (Rust, both crates) and `section-corpus.test.ts`; `tools/section-fuzz.sh` finds new cases; docs/SECTION_CHECKS.md |
| where a section's arcs and curves cross | `crates/parcad-core/src/section_crossing.rs` — fitted curves too, once the kernel has built them (`fitted_crossing`) |
| what `BRepCheck` passes and what catches it instead | `docs/VALIDITY_CHECKS.md`; `self_crossing`, `facing_outward` and `check_finished` in `backend.rs`, the orientation backstop in `serve::measure` |
| whether a ruled loft's walls pass through each other | `crates/parcad-core/src/loft_walls.rs`, called by `Op::validate_loft` |
| whether a skinned loft's skins cross themselves or each other | `crates/parcad-core/src/skin_crossing.rs`, called by `skinned.rs` — decided on the poles; the kernel's check only where it leaves something unsettled |
| whether a sweep's path comes back near itself | `crates/parcad-core/src/spine_contact.rs` — a filter; the kernel's self-intersection check decides |
| what every check says about a graph, and what each costs | `crates/parcad-occt/examples/validity_audit.rs` |
| how far a mesh strays from its surface, when a triangle count moves | `crates/parcad-occt/examples/mesh_deviation.rs` |
| what a sharp shell builds and loses against a round one, part by part | `crates/parcad-occt/examples/shell_corners.rs`; the tally is in docs/GOTCHAS.md, "A sharp shell builds three corpus parts a round one cannot, and loses nine" |
| which parts the B-rep's own volume and area can be trusted on | `crates/parcad-occt/examples/volume_survey.rs`; the rule is `Shape::has_derived_surfaces` in `serve::measure` |
| what "SOUND" is still allowed to mean | `field/fixtures/expected.toml`, gated by `field/selftest.py` |

A new op touches `graph.rs` (variant + `children_of`), `measure.rs` (its
bounds), `backend.rs`, `dsl.ts`, plus a case in `eval/cases/`. Missing
`children_of` is silent — the node just never gets evaluated. Rust will find the
other two for you: every one of those matches is exhaustive.

**The frontend is Preact, and two things in it are deliberately not.** Every
panel, button and tooltip is a component under `app/src/ui/`, reading signals
from `state.ts`. CodeMirror and three.js are *islands*: each owns its own DOM,
its own undo history or render loop, and a virtual DOM must not touch either, so
`ui/editor.tsx` and `ui/viewport-pane.tsx` hand each one an empty `<div>` and
then leave it alone. The machinery in `engine.ts` — the debounce, the in-flight
guard, the echo-breaking viewer id — is not a render either, and stayed exactly
what it was; signals are what let the components merely *observe* it.

`window.__editor`, `window.__undo`, `window.__viewport` and the ids `#project`,
`#status`, `#error`, `#editor`, `#viewport`, `#edge-inspector`, `#target-preview`
and `#edge-origin` are a contract with `app/e2e/`. Renaming one is a test change,
not a refactor.

**A control that cannot do anything is deleted, not dimmed.** The titlebar
carried a mesh-detail slider for a long time, disabled under B-rep. Reading the
host settled it: the slider moved a number nothing read, in either of the two
kernels the window then offered. Dimming it under one kernel had disguised a
defect as a mode. The kernel toggle itself went the same way when the second
kernel did.

**The selector grammar is parsed twice on purpose.** The kernel must own a
parser, because a graph can arrive from anywhere and the editor is never the
gate; the editor needs one too, because underlining a bad term on the keystroke
that types it cannot wait for an IPC round trip. Neither copy is the
specification — `eval/selectors.json` is, and both
`agrees_with_the_shared_selector_corpus` (Rust) and `selectors.test.ts` (bun)
run against it. Change a rule in one language only and a test goes red rather
than the editor quietly accepting what the kernel later refuses. Record the
message *and* the span; the span is what the editor underlines.

**An offered source edit must not change the part.** The treatment tooltip
suggests `{ generatedBy: tag }` only when the kernel reports that tag's live
edge set is *exactly* the current target — `EdgeLineage::equivalent_sources`,
equality and not containment. A tag covering these edges and more would treat
edges the author never selected, which is the "refuse rather than approximate"
rule applied to a refactor. Anything the editor offers to write needs that
standard of evidence, measured, not inferred from the source text.

## Vendored code

`vendor/opencascade` is a fork of the crates.io crate, kept minimal so it can go
upstream. **Every change goes in `vendor/opencascade/PARCAD-CHANGES.md`.** It's
LGPL-2.1 while our crates are AGPL-3.0 — don't move code between them.

## Git

Nothing is force-pushed to `main`, ever. To undo a bad commit there, push a
`git revert`.
