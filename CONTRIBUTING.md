# Contributing to ParCAD

ParCAD is early — 0.0.1, one author, and the DSL still moves. Issues, questions
and patches are all welcome, including "I tried to model X and gave up here",
which is the most useful report this project gets:
[docs/DSL_GAPS.md](docs/DSL_GAPS.md) was written from exactly that.
A vulnerability is reported privately instead: [SECURITY.md](SECURITY.md).

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), then
[docs/DEV_GOTCHAS.md](docs/DEV_GOTCHAS.md). Most of what looks like a bug here has
already been diagnosed once; the traps of modelling a part are in
[docs/GOTCHAS.md](docs/GOTCHAS.md). [CLAUDE.md](CLAUDE.md) holds the same rules for a
coding agent.

## Setting up

Beyond [README.md](README.md#build-it)'s prerequisites: Python 3.11+ (the
grader's self-test uses `tomllib`) and `patch(1)` on `PATH`.

```bash
cd app && bun install --frozen-lockfile && cd ..   # first: the Rust build shells out to bun
git config core.hooksPath .githooks                # a clone does not get the gate automatically
export TZ=UTC                                      # commits are recorded in UTC; the hook refuses others
```

Development is on macOS. CI's `check` job runs `--fast` on Linux; the release
workflow, on every push to `main` or by hand on a branch
(`gh workflow run release.yml --ref <branch>`, which publishes nothing), builds the
worker, measures the corpus and bundles the app on macOS, Linux x86_64 and
Windows x86_64. Mesh-derived numbers — bed contact on a curve, triangle counts —
can move between compilers; a case gives those a `tolerance` of its own and says
why, and never loosens `volume_pct` to do it.

## The gate

```bash
tools/check.sh              # release binaries, tests, the B-rep worker, the eval corpus
tools/check.sh --no-corpus  # workspace tests, host tests on the iterate worker, relay/edge, app, browser host (no release build, no corpus)
tools/check.sh --fast       # every test that needs no worker, editor tests, file sizes, selftest, plugins (parallel)
```

`pre-commit` and `pre-push` run `--fast`; a push of what was just committed has
nothing left to run. GitHub runs the rest for each push to `main` (`hosted.yml`
and `release.yml`), and a pull request gets only `--fast` there, so run
`tools/check.sh` yourself before one that touches the kernel, the DSL or the host
(or push with `PARCAD_FULL_CHECK=1`). `--fast` builds no worker
and runs no geometry, so it is the edit loop, not the claim. Never reach for
`--release` to speed up an edit loop; that profile is LTO'd on purpose.
`tools/build-worker.sh` builds the `iterate` profile, ~3 s after an edit;
`--release` is for the corpus, benchmarks and bundles.

### Keeping disk usage low and builds fast

- **OpenCASCADE cache (`tools/occt-cache.sh`)**: `tools/build-worker.sh` and
  `tools/check.sh` automatically cache the ~200 MB OCCT install under
  `~/.cache/parcad/occt/<triple>-<hash>` and drop the ~2 GB intermediate CMake
  build tree once cached (set `PARCAD_OCCT_KEEP_BUILD=1` when patching OCCT).
  Every git worktree reuses this cache automatically without setting
  `PARCAD_OCCT_PREBUILT` by hand.
- **Target pruning (`tools/prune-target.sh`)**: Cargo never removes superseded
  hashes after version bumps. `tools/check.sh` ends with
  `tools/prune-target.sh --auto 12`: builds of every version but this one and the
  one before go, and so does `target/` in a worktree unbuilt for two days. What
  the next build needs stays, even over 12 GB. Run
  `tools/prune-target.sh --worktrees` to clear worktrees idle for an hour.
- **One check at a time (`tools/check-turn.py`)**: checkouts on one machine
  take turns running `tools/check.sh`, and content that passed in the last week
  is not checked again. `PARCAD_CHECK_AGAIN=1` runs it anyway;
  `PARCAD_CHECK_NOW=1` does not wait.
- **Optional local speedups (macOS/Linux)**: install `cargo-nextest` (auto-used
  by `tools/check.sh` when on `PATH`) and [kache](https://github.com/kunobi-ninja/kache)
  (set `rustc-wrapper` to its path in `~/.cargo/config.toml`). Worktrees get
  what another one compiled as clones of one store, so a worktree with every
  test built holds 0.2 GB of its own on APFS, against 3.9 GB with `sccache`
  (kache 2.6.0, 2026-12-26). Two settings in `~/.config/kache/config.toml` matter:
  `incremental_crates = ["parcad_host"]`, without which a rebuild after an edit
  costs a third more CPU, and `auto_clean_unused_units_days = 0`, since it can
  delete units in use when one target is inside another, as `target/wasm-check`
  is. Give each worktree its own `target/` all the same: a shared
  `CARGO_TARGET_DIR` contends on Cargo's lock and mixes up worker `BuildId`s.

## What a change has to satisfy

**Never claim geometry is correct without measuring it.** OCCT returns
valid-looking wrong answers routinely — check volume, bounding box or face count.
`eval/cases/` makes a measurement permanent: add a case with each new operation,
and `cargo run -p parcad-eval -- --update` when a changed number is intended.
Read that diff. A case green on a wrong number is worse than no case, which is
what `known_defect` is for.

**Never claim an agent-facing tool works because its output is correct.** Whether
a model *reads* that output is measured separately, by `field/run-suite.sh`, and
it has been wrong every time it was checked.

**Refuse rather than approximate.** Blended intersection and general offsets
both `bail!` with a reason. Don't add a "close enough" path.

**Report measured values, not requested ones**, and **make error messages name
the fix.**

## Traps

- **A new op touches five places**: `graph.rs` (variant *and* `children_of`),
  `measure.rs`, `backend.rs`, `app/src/dsl.ts`, and a case in `eval/cases/`. A missing `children_of` arm is silent — the node just never gets
  evaluated. Exhaustive matches find the rest.
- **The selector grammar is parsed twice on purpose**, in `selectors.rs` and
  `app/src/selectors.ts`. Neither is the specification; `eval/selectors.json` is,
  and both languages test against it.
- **A part runs inside a block of its own** (`__parcadPartBody` in `dsl.ts`),
  so its `const hole` shadows the DSL's and a new export breaks no saved part.
  Every runner uses it.
- **A DSL doc comment is what a model reads.** A sentence, the rules, one
  example that runs; reasons and history under `@remarks`. See
  docs/WRITING_FOR_MODELS.md.
- **Units are millimetres**, and primitives are centred on the origin.
- **`cargo build` produces a *dev* app whatever the profile** — Tauri's switch is
  the `custom-protocol` feature, not `--release`.
- **The product is ParCAD; every identifier is `parcad`.** The bundle id and the
  project folder are load-bearing: renaming them orphans saved parts.

## Vendored code

`vendor/` is LGPL-2.1 while our crates are AGPL-3.0. Don't move code
between them in either direction, and record every change to a vendored crate in
that directory's `PARCAD-CHANGES.md`. See [NOTICE.md](NOTICE.md).

## Licence

ParCAD is AGPL-3.0-or-later, with the part exception in
[NOTICE.md](NOTICE.md). A contribution you submit is licensed the same way, and
a contribution to `examples/`, `showcase/` or `packaging/cursor-plugin/` under
MIT. You keep the copyright.
