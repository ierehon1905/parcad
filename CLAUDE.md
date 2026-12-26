# Working on ParCAD

For a coding agent. A person contributing wants [CONTRIBUTING.md](CONTRIBUTING.md).

This file holds what the code cannot tell you: commands, rules, traps. It maps no
files: search for the thing, then read the header comment of the file you land in.
Where this file and the code disagree about a fact, the code is right; fix the line here.
`app/`, `crates/parcad-occt/` and `crates/parcad-host/` have a CLAUDE.md of their own.

## What the work is for

Every piece of work answers one of two questions, and good ones answer both:
**how do I model this?** (the kernel and the DSL) and **how do I make it easier
for someone else to model it?**, where someone else is usually a model.

- A capability only a person can reach is half done. Put it on the MCP surface too,
  described for a model that has never seen this repository.
- Shipping an operation is not shipping the outcome. When work stops short of the
  part it was for, say so plainly.

## Commands

```bash
tools/check.sh --fast                  # the edit loop: tests that need no worker, app, script checks
tools/check.sh --no-corpus             # adds the kernel, host, relay, edge and browser-host tests
tools/check.sh                         # everything, with the release worker and the geometry corpus
tools/build-worker.sh                  # the B-rep worker, ~3 s after an edit; --release for the corpus and benchmarks
cargo build --locked --profile iterate -p parcad-cli
cargo run -p parcad-eval               # the geometry and refusal corpus, eval/cases/
(cd app && bun install --frozen-lockfile && bun x tsc --noEmit && bun test src)
(cd app && bun run tauri dev)          # the desktop app
bun tools/run.ts examples/bracket.js > /tmp/bracket.json    # a DSL script to its graph
parcad serve                           # the app with no window: UI, API and MCP on 4242
parcad call evaluate_part --set script=@examples/bracket.js # any MCP tool from a shell; `parcad tools` lists them
field/run-case.sh eval/field/does-the-port-meet.md 4        # can a small model use this? field/README.md
```

One kernel test, after `source tools/occt-cache.sh && occt_cache_resolve`:

```bash
cargo test --locked --profile iterate -p parcad-occt --features kernel --lib NAME
```

- **Run that `source` line before any cargo you type by hand with `--workspace` or
  `--features kernel`.** Without it cargo compiles OpenCASCADE itself: five minutes
  of every core and 2 GB. Our scripts do it for you.
- **Work and commit from a worktree of your own.** The check reads the whole working
  tree, so another session's unfinished edit fails your commit. Give each worktree
  its own `target/`; a shared `CARGO_TARGET_DIR` mixes up worker builds.
- **Checks queue, one at a time on this machine.** `tools/check.sh` prints who is
  ahead. Wait; starting cargo beside it slows both. Content that passed is not
  checked again for a week (`PARCAD_CHECK_AGAIN=1` runs it anyway). Running it, or
  `git push`, under `taskpolicy` is refused.
- The git hooks run `--fast`, on commit and on push. GitHub runs the rest once it is on
  `main`, so look at the `hosted` run after a push, and set `PARCAD_FULL_CHECK=1` to run it
  all here first. A clone needs `git config core.hooksPath .githooks`; commits need `TZ=UTC`.
- A plain `cargo build` of the app, `--release` included, opens a blank window: it is
  a dev build. Use `tauri build`, or add `--features tauri/custom-protocol`.
- Root `cargo build` leaves OpenCASCADE out through `default-members`. Keep it that way.

## Rules

**Geometry**

- Units are millimetres, always. Primitives are centred on the origin and placed by a move.
- **Never claim geometry is correct without measuring it.** OCCT returns valid-looking
  wrong answers routinely: check volume, bounding box or face count.
- **Refuse rather than approximate.** An operation that cannot be exact fails with a
  reason. Add no "close enough" path.
- **Report measured values, not requested ones.**
- **Error messages name the fix**, not only what failed.
- Every new operation gets a case in `eval/cases/`. Use `--update` only for an intended
  change, and `known_defect` for a number you know is wrong.

**What a model reads**

- Tool descriptions, replies, errors and DSL doc comments follow
  [docs/WRITING_FOR_MODELS.md](docs/WRITING_FOR_MODELS.md).
- **Correct output does not show that a model can use it.** Measure that with a case in
  `eval/field/`. SOUND is a right answer by the required route, LUCKY is one without
  it; never add them together. Read the transcript (`field/score.py --show`).
- Scripts from an agent run in `script.rs`'s QuickJS sandbox, never in the webview.

**Code**

- A comment is for logic that is complex or peculiar to this codebase, or for a config
  field. Keep it to one line; longer reasons go in `docs/` with a pointer. Keep the
  comments already here when refactoring: some are the only record of why.
- The product is **ParCAD** in titles and prose. Everything a machine reads is `parcad`:
  bundle id, folders, `PARCAD_*`, crates, binaries. Renaming one orphans users' parts
  or settings.
- `vendor/opencascade` is an LGPL fork and our crates are AGPL: move no code between
  them. Record every change in that folder's `PARCAD-CHANGES.md`.
- Start another program of ours with `parcad_child::unseen`, never a bare `Command::new`:
  Windows opens a terminal window for the latter.
- Check in no graph JSON. Generate it from the script, or it describes an older part.

## Things that must change together

- **A new op:** `graph.rs` (the variant and `children_of`), `measure.rs` (its bounds),
  `crates/parcad-occt/src/backend/`, `app/src/dsl.ts`, a case in `eval/cases/`. Rust
  reports every missing match except `children_of`: without it the node is never built.
- **A script runs in three places:** `crates/parcad-host/src/script.rs`,
  `app/src/engine.ts` and `tools/run.ts`. A feature that reads files, fonts, imported
  parts or variants needs its reader installed in each. Each wraps the source in
  `__parcadPartBody`, or line numbers in errors are one off.
- **Selectors are parsed twice**, in `selectors.rs` and `app/src/selectors.ts`, and
  `eval/selectors.json` is the specification both are tested against, message and span.
  Sections have the same arrangement in `eval/sections.json`.
- **The window, HTTP, MCP and the CLI are one application.** What it can do goes in
  `crates/parcad-host/src/service.rs`, never in a transport.

## Projects on disk

A project is a `.parcad` folder, or a loose `.js`. Its `.js` files are the only
authority; `README.md` and `preview.png` are rewritten from measurements and never read
back. `parcad.json` holds what a person set, never what the part is. `examples/` seeds
the user's folder once, so changing one does not change their copy.

## Read before you change

- Anything structural: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- Something that looks like a bug: search [docs/DEV_GOTCHAS.md](docs/DEV_GOTCHAS.md) (the
  build, the kernel, MCP, hosting, the window) and [docs/GOTCHAS.md](docs/GOTCHAS.md)
  (modelling a part) first. Most have been diagnosed once. A new one goes in the first,
  unless someone writing a part needs it: `read_docs` serves the second to every model.
- What an agent sees of a part: [docs/PERCEPTION.md](docs/PERCEPTION.md).
- The language: [docs/DSL_GAPS.md](docs/DSL_GAPS.md) for what it makes hard,
  [docs/OP_ROADMAP.md](docs/OP_ROADMAP.md) for which op next,
  [docs/SELECTORS.md](docs/SELECTORS.md) for edge selection.
- What to work on: [docs/NEXT.md](docs/NEXT.md).
- Validity checks: [docs/VALIDITY_CHECKS.md](docs/VALIDITY_CHECKS.md). Hosting:
  [docs/HOSTING.md](docs/HOSTING.md). ParCAD web: [web/README.md](web/README.md).
  Releases and packages: [packaging/README.md](packaging/README.md).

These are long. Search for the heading and read that section.

## Git

Nothing is force-pushed to `main`, ever. To undo a bad commit there, push a `git revert`.
