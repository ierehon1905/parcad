# Gotchas

Written for maintainers and coding agents already working in this repository.

Things that cost real time. Each one was silent — everything "worked".

## Build & tooling

### OpenCASCADE compiles at `-O0` unless you stop it

The single largest performance bug in the project so far. The `cmake` crate
resolves `CMAKE_BUILD_TYPE` to `Debug` for `occt-sys` *even under
`cargo build --release`*: the Rust half is optimised, the geometry kernel
underneath it is not, and nothing says so. Enclosure build time was 203 ms; it
should be 43.

Fixed by `cmake/occt-toolchain.cmake`, wired in via `CMAKE_TOOLCHAIN_FILE` in
`.cargo/config.toml`. Two traps inside the fix:

- **`CXXFLAGS=-O2` does nothing.** cmake-rs's `skip_arg` strips every `-O`/`/O`/
  `-g` argument from forwarded compiler flags *on purpose*. A toolchain file is
  the one hook it passes through untouched.
- **We force `-O2` inside the Debug configuration rather than switching to
  Release.** OCCT's Release config defines `-DNo_Exception`, which turns
  `Standard_Failure` raises into no-ops — it converts our catchable geometry
  errors into undefined behaviour. Never enable it.

`tools/build-worker.sh` greps the generated `flags.make` and warns loudly if the
optimisation didn't take. Trust that check, not the config file.

Measured (median of 7):

| | `-O0` | `-O2` | `-O3` |
|---|---|---|---|
| enclosure build / mesh | 203 / 22 ms | 43 / 4 ms | 44 / 4 ms |
| bracket build / mesh | 197 / 181 ms | 39 / 28 ms | 39 / 28 ms |
| process floor | 62 ms | 11 ms | 11 ms |
| worker binary | 34.3 MB | 25.5 MB | 26.7 MB |

`-O2` is chosen: identical speed to `-O3`, 1.2 MB smaller. All 11 regression
cases produced byte-identical geometry after the change.

### `cargo test --workspace` compiled OpenCASCADE a second time

A cold `tools/check.sh` built OCCT twice, in two `occt-sys-*` directories with
different hashes — 7 GB and five minutes each. Same features; different *unit*.
`occt-sys` reaches the worker build only as a `[build-dependencies]` entry of
`opencascade` and `opencascade-sys`, compiled for the host under the
build-override profile; `--workspace` also selects it as a member in its own
right, a target-side unit whose build script is the whole OpenCASCADE compile.
The crate has no tests, so the gate now passes `--exclude occt-sys`. A crate that
is *both* a member and somebody's build-dependency gets two build-script runs
whenever both are selected, and `cargo tree -e features` will not show the
difference because there is none.

### A missing `capabilities/` rebuilt the app on every single build

`cargo build` with nothing changed took 16 s, every time. Not compilation:
`tauri_build::build()` emits a `rerun-if-changed` for `app/src-tauri/capabilities`,
and cargo treats a `rerun-if-changed` on a *missing* path as permanently stale.
That re-ran the `bun build` of the DSL bundle, which invalidated `parcad-app` and
everything downstream. The directory now exists and holds exactly one capability,
`session.json`, which lets the main window listen for the live-session broadcast;
anything further would grant permissions the app does not need. A no-op build is
0.2 s. Cargo will not tell you this; ask it:

```bash
CARGO_LOG=cargo::core::compiler::fingerprint=info cargo build --release 2>&1 | grep dirty
```

### Run the app from `app/`, not the repo root

`bunx tauri dev` at the repo root fetches `tauri` from npm and dies building
`sharp`/`vips`. And **don't** use `bunx --bun tauri dev` — that fails with
"could not determine executable to run for package tauri".

```bash
cd app && bun install --frozen-lockfile && bun run tauri dev
```

### `cargo build --release` builds a *dev* app: the window is blank, the browser is fine

A binary from a plain `cargo build --locked --release -p parcad-app`, launched
directly, brings up the HTTP host and a desktop window whose webview never runs
the frontend — no evaluation, no `preview.png`, no session pushed. A browser tab
against the *same process* works perfectly. That asymmetry reads as a broken
webview and is nothing of the kind.

**Tauri's dev/production switch is a Cargo feature, not the cargo profile.**
From `tauri-macros`:

```rust
dev: cfg!(not(feature = "custom-protocol")),
```

The tauri CLI adds `custom-protocol` to the `cargo build` it runs; nothing else
does. Without it the binary is a *dev* binary regardless of `--release`, and two
things follow, both from `tauri-codegen`'s `context.rs`:

- `dev && dev_url.is_some()` embeds `EmbeddedAssets::default()` — i.e. **nothing**.
  The window loads `devUrl` (`http://localhost:1420`), where nothing is listening.
- `with_config_parent(...)` bakes in the source dir, so the asset resolver falls
  back to reading `app/dist` **off disk**. That is the only reason the HTTP host
  serves a UI at all — and it means such a binary is not relocatable.

Measured on `747ed26b`, scratch `PARCAD_PROJECTS_DIR`, bare launch, 15 s:

| binary | window runs frontend | `/api/session` | `preview.png` | size |
|---|---|---|---|---|
| `cargo build --release` | no | `revision: 0` | 0 | 13.84 MB |
| …same, with vite up on 1420 | **yes** | `bracket` | 1 | — |
| `cargo build --release --features tauri/custom-protocol` | **yes** | `bracket` | 1 | 15.07 MB |
| `tauri build` bundle (`ParCAD.app`) | **yes** | `bracket` | 1 | 14.86 MB |

The +1.2 MB is the frontend the dev binary does not carry. Hiding `app/dist`
makes the dev binary's own HTTP host answer `404 … no frontend bundle is
embedded in this binary` — the same fact from the other side.

Two dead ends, eliminated by measurement: it is not the `.app` bundle or window
activation (the tauri-built binary works inside a hand-made minimal `.app`, the
cargo-built one fails inside the real `ParCAD.app`, and
`NSRunningApplication.activate()` returns `true` and changes nothing), and not
release-vs-debug (`tauri build --debug --no-bundle` works because the *CLI*
builds it; a plain debug `cargo build` fails the same way).

`warn_if_the_window_awaits_a_dev_server` in `lib.rs` now says so at startup. The
WebKit log misleads: the page load *completes*, then `view visibility state
changed 1 -> 0` throttles the web process to background — the consequence of
loading a dead URL, not the cause.

### A second app instance silently has no browser UI

The UI port is held by whichever instance bound it first. The second one prints
why and keeps its desktop window working — but a browser tab is then talking to
the *first* instance's kernel. Read the app's stderr; it names the fix:

```bash
PARCAD_HTTP_PORT=4243 cargo run -p parcad-app
```

A browser that loses the host mid-session shows "the parcad desktop process is
not answering" and keeps the last good geometry on screen. That is the app having
exited, not a failed evaluation — `tauri dev` restarting on a rebuild is the
usual cause.

### The MCP server is one host, however the client reaches it

There is one host per machine on port 4242. The desktop app, `parcad serve`
or `parcad mcp` provides it. `parcad mcp` is the stdio server a client launches,
and it is a relay, not a second host: it forwards to the host that is already
running, and only when none is running does it host one itself, for as long as
the client stays connected. That is the default route (the plugin, the MCP
bundle, `claude mcp add parcad -- parcad mcp`) and needs nothing running
beforehand.

A client that connects by URL cannot start anything, so it only connects while
some host is up — `brew services start parcad` keeps one up from login:

```bash
claude mcp add --transport http parcad http://127.0.0.1:4242/mcp
```

Whichever process got 4242 first owns the session. Open the desktop app while a
relay or the service holds the port, and the window works but its HTTP host
fails to bind — the agent is then editing the other process, not the window.
Quit one of them.

A `.mcp.json` in a workspace needs that workspace **explicitly** trusted, and a
workspace under an already-trusted parent inherits trust without the dialog ever
firing — so it can never *become* explicitly trusted, and the server stays
`⏸ Pending approval` forever. Not parcad's bug, and it reads exactly like one;
the fix is `hasTrustDialogAccepted: true` for that path in `~/.claude.json`.

### An imported part is the saved file

`importPart(name)` reads the part's `part.js` from the parts folder each time
the importer builds, so an unsaved edit to the template in another tab is not
what imports see; save it. Four things follow from the imported nodes being
ordinary nodes of the importer's graph:

- **Thumbnails go stale.** A thumbnail is keyed to the importer's own source,
  so editing a template redraws its importers only when they are next saved or
  the look changes. The sandbox's script cache does check every imported
  source, so a build is never stale; only the picture is.
- **Copies share tags.** Two imports of one template carry its tags twice, and
  `on: "standoff"` in the importer reaches both. Inside each copy a selector
  only sees that copy.
- **`.tag()` on an import replaces the template's own outer tag**, as it does
  on any shape. Tag a copy to tell it from another; its inner tags stay.
- **The window builds twice when a script imports a part it has not read.**
  A script runs synchronously and the host answers asynchronously, so the
  first run stops at the new name, the window fetches it and runs again. The
  next build reads every known part before it starts.

### `cargo build` needs bun, because the sandbox embeds the DSL

`build.rs` shells out to `bun build` to compile `app/src/dsl.ts` into the script
sandbox. Not a new requirement — the frontend already needed bun — but the
failure now happens during `cargo build` rather than at `bun run tauri dev`. The
panic names the fix.

### A script's budget is counted, not timed

The sandbox used to stop a script after 5 s of wall clock. That is a
determinism bug: a script that took 4.0 s idle passed 9 of 10 runs with the
machine at load 7 and 0 of 10 under twenty `yes` processes, and the lamp that
motivated it (2.5 s idle) failed 2 of 3 under the same load. A debug build
tripped it on scripts that finish in microseconds.

`script.rs` now counts QuickJS's own interrupt polls. The interpreter decrements
a per-context counter on every call and every loop back-jump (and every 10 000
regex backtracking steps) and polls the handler when it reaches zero, so one
poll is 10 000 steps and the same bytecode on the same input polls the same
number of times. The same near-limit script then passed 10 of 10 idle and 10
of 10 under the hog; one just over the budget failed 10 of 10 both ways.

What the count does *not* see is arithmetic between calls, so steps per
second varies by workload: about 110 M/s for a bare `Math.sqrt` loop, 26 M/s
for the lamp's reaction-diffusion body, on an M-series machine. The default
600 M steps is therefore 5 s of the one and 23 s of the other. The clock
backstop (120 s per budget multiple, at most 600 s) exists for a script
heavier per step than both; it is the one limit left that load can move.
A native call that never polls cannot be stopped by either — the 64 MB cap is
what bounds those.

The budget belongs to the source, `scriptBudget(n)`, rather than to a call's
`timeout_s`: a saved part is also built by the CLI, the picker's thumbnail and
`check_fit`, none of which a caller passes a number to.

**Native helpers must match their JavaScript to the bit.** The reaction-diffusion
lamp spent 75% of its 2.5 s in its field loop and 18% in segment-crossing tests,
behind a spatial grid it had to write itself. `simulateReactionDiffusion`,
`outlineCrossings` and `outlineGaps` now run in Rust in the sandbox
(`generative.rs`) and as JavaScript everywhere else (`dsl.ts`), and the editor
and MCP must build the same part from one script. So both sides do the same
float operations in the same order, use `sqrt` where a script would reach for
`hypot`, and `native_helpers_give_the_same_bits_as_their_javascript` compares
them. The lamp rewritten on them builds the same graph under `bun tools/run.ts`
as in the sandbox. Native work is charged to the budget before it runs, one step
per cell update or pair test, because a native call cannot be interrupted, and a
charge past the budget is refused even if the script catches the throw.

**A script's result is kept by its source, unless it read the clock.** Every
MCP tool that takes a script runs it first, so an export after an evaluation,
or a second evaluation asking for views, paid the lamp's 2.5 s again (a
repeated `evaluate_part` took 2.95 s with the kernel build already reused; now
0.34 s, and the export after it 4.6 s to 1.5 s). `script.rs` now keeps each
result by its exact source. That is sound only because nothing but the source
decides the answer: the realm is empty, the budget is counted, and the three
things in it that differ between runs — `Math.random`, which QuickJS seeds
from the clock, `Date` and `performance` — are wrapped to mark the run, and a
marked run is never kept. A budget refusal is kept (the count is a fact of the
source); a clock-backstop refusal is not. A part that wants randomness should
seed its own generator, which is what every generative part here already does.

**A graph's numbers can land one ulp off on the way into Rust.** `serde_json`
without its `float_roundtrip` feature parses some shortest-form doubles to a
neighbour. Both routes (webview IPC and sandbox) parse the same strings, so they
agree with each other, but not always with the script: comparing a sandbox
graph with the JSON `bun tools/run.ts` printed shows last-digit differences
until both are parsed by serde. QuickJS and V8 agree on `Math.sin`, `cos`,
`atan2`, `hypot`, `sqrt`, `pow`, `exp` and `log` to the bit on macOS.

### `cargo build -p parcad-occt` does not build the worker

Without `--features kernel` you get only the host half and the binary is skipped
entirely. Use `tools/build-worker.sh`.

### A Tauri sidecar is declared, staged and installed under three names

`externalBin` in `tauri.conf.json` names `binaries/parcad-occt-worker`. The file
on disk has to be `binaries/parcad-occt-worker-aarch64-apple-darwin` or a
production build fails outright — that part is loud. What is quiet is the third name: the macOS
bundler strips the triple again and writes
`parcad.app/Contents/MacOS/parcad-occt-worker`. Nothing documents that as a
promise, and it is not the same on every target.

So `host::worker_path()` accepts both names, and `tools/build-worker.sh` writes
the staging copy — 28 MB, gitignored — every time it builds. Skip the script and
`tauri build` either fails or, worse on a stale tree, bundles last week's kernel.
Test a bundle from outside the build tree and with the dev environment removed,
or the thing being measured is your shell:

```bash
cp -R target/release/bundle/macos/parcad.app /tmp/ && cd /tmp
env -u PARCAD_OCCT_WORKER PARCAD_HTTP_PORT=4299 /tmp/parcad.app/Contents/MacOS/parcad-app
```

### tauri-build copies the sidecar beside every app it builds

Its build step (`copy_binaries`, tauri-build 2.6.3) deletes
`target/<profile>/parcad-occt-worker` and copies the staged worker there each
time the app's build script runs, and refuses to build when the staged file is
missing. Both halves bit, measured on 2026-09-17:

- **A fresh clone could not build the app at all.** In a new worktree,
  `tools/check.sh` and a plain `cargo build` stopped at parcad-app's build
  script: "resource path `binaries/parcad-occt-worker-aarch64-apple-darwin`
  doesn't exist". Only `tools/build-worker.sh --release` writes that file,
  which means compiling OpenCASCADE before a build documented not to need it.
  CI runs `--fast`, which never builds the app, and a working checkout keeps a
  staged copy from some earlier build, so nothing noticed.
- **Where it did exist, a debug app got the release worker.** After
  `tools/build-worker.sh`, then `--release`, then `cargo build -p parcad-app`,
  `target/debug/parcad-occt-worker` was the release one, and the debug host
  beside it refused it: "this worker was built with the `release` cargo profile
  and the host with `debug`". Every restage also reran the build script and
  recompiled the app.

`app/src-tauri/build.rs` now removes `externalBin` from the configuration
tauri-build reads — a `TAURI_CONFIG` merge patch, kept on top of any the caller
set — when `DEP_TAURI_DEV` is `true`: tauri's `cargo:dev`, a build without
`custom-protocol`, which is every `cargo build`, `cargo test` and `tauri dev`.
Those builds need no staged worker and leave the one beside them alone, and a
restage rebuilds nothing (0.34 s). A production build keeps it: `tauri build`,
and `tauri build --debug` in `tools/test-desktop.sh`, still refuse a missing
sidecar by name and still copy the release worker into their target
directory, which is why test-desktop.sh runs `tools/build-worker.sh` after its
build. A fresh worktree then passed the whole gate:
`tools/check.sh` green in 486 s, with `PARCAD_OCCT_PREBUILT` set and the two
`bun install`s it names, which it now asks for before it builds anything
rather than after the release build. `bun run tauri build` still bundles a
working kernel — the bundled `parcad` measured a 10 mm cube at 1000 mm³
through the sidecar beside it, 18 KB larger than `target/release`'s because
the bundler signs it.

### The AppImage's launcher could be run only by root

Tauri's bundler (2.11.4) downloads `AppRun-x86_64` into `~/.cache/tauri` with
mode 0770 (`write_and_make_executable`), copies it into the AppDir keeping that
mode, and the GTK plugin renames it `AppRun.wrapped`. Inside the squashfs every
file is root's, so the file is executable by root alone. A double-click never
noticed: the AppImage's own FUSE mount does not enforce modes. Anything that
mounts the image itself does — `firejail --appimage`, a loop mount, an install
that root extracts — and there an ordinary user gets `AppRun.wrapped:
Permission denied`. AppImageHub's test runs under firejail, which is how it
surfaced; 0.0.11 shipped that way.

The bundler only downloads when the file is missing, so release.yml puts a
hash-checked 0755 copy there first, and "Collect the bundles" reads every mode
in the built image with `unsquashfs -ll` and fails the build on one that only
its owner can read or run. The guard is the part that matters: if a new
bundler renames or moves the file, the seed silently stops applying and the
guard says so. Reproduced in Docker (amd64 under emulation, the image's magic
bytes 8–10 zeroed or qemu refuses it): on a root loop mount, 0.0.12 as built
gave exit 126, and the same image repacked with 0755 reached `parcad-app`.

### zsh aborts a command on an unmatched glob

`rm -rf target/release/build/occt-sys-* target/debug/build/occt-sys-*` dies on
the second (already-deleted) glob *before running anything*. Use:

```bash
find target -maxdepth 3 -name "occt-sys-*" -type d -exec rm -rf {} +
```

### The WebAssembly kernel: four ways a build links something else

All met building `web/build-kernel.sh`; each produced a binary, not an
error.

- **A rebuilt OpenCASCADE is not relinked.** `opencascade-sys` asks for
  `static=TK…`, and rustc copies every one of those `.a` files into the crate's
  own rlib when it compiles it. Replace the libraries and cargo sees nothing
  changed: an instrumented `libTKMesh.a` that `strings` showed printing never
  printed, because the worker still linked the copy inside the rlib. The script
  `cargo clean -p opencascade-sys` after every OCCT build. The same holds for a
  native `PARCAD_OCCT_PREBUILT` whose contents change under an unchanged path.
- **ninja keeps objects when a source goes back in time.** Staging with
  `rsync -a` restores upstream mtimes, so a file rewritten to *older* contents
  looks older than its object and is not recompiled. Staging is by checksum with
  fresh mtimes for that reason.
- **setjmp inside a Wasm-EH `try` is invalid wasm.** OCCT defines
  `OCC_CONVERT_SIGNALS` on every non-MSVC build, which puts a `setjmp` in each
  `OCC_CATCH_SIGNALS` block; clang then emitted a function V8 rejects at
  instantiation ("br_table: label arity inconsistent",
  `ShapeUpgrade_ShapeDivide::Perform`) and binaryen could not parse. The define
  only matters once `OSD::SetSignal` installs a handler, which nothing in parcad
  calls, and wasm has no signals; `web/occt-emscripten.cmake` undefines it.
- **`--bin` filters every `-p`.** `cargo build -p a --bin x -p b` builds no
  binary of `b`; name each.

### QuickJS names every `new Function` frame `<input>`

quickjs-ng 0.15 compiles `new Function` under the filename `<input>` and reads
no `//# sourceURL`, so a stack cannot say which file of a project a line is in.
`script.rs`'s `compile` evaluates `(function (names) { body })` under the
file's own name instead, for every file, the entry included.

### bun's TypeScript transpiler drops a call to a function named `declare`

A statement starting `declare(…)` in a `.ts` file is read as an ambient
declaration and erased, with no warning. Do not start a statement with a
TypeScript modifier's name.

## Geometry

### A planar wall meshed two ways

`re-entrant-loft`'s five side walls are planar B-spline patches. BRepMesh's
deflection control measures the midpoint of each wall's diagonal against the
segment (0.8–2.6 mm in-plane, over the 0.01 mm deflection) and asks to insert
it — a point exactly on the link it would split. Native arm64 clang's Delaunay
insertion takes it and produces no new triangle, so the next pass inserts
nothing and every wall stays two triangles (634 in all). The WebAssembly build
splits the link and refines each wall to 266–450 (2240). Measured with the same
prints in both builds: pass 1 leaves 2 elements natively and 4 in wasm, the
first diverging number. Volume (5250.000), area, size, faces and edges agree
exactly, which is why the case holds the triangle count to 260% rather than
either build's number. Across the whole corpus the WebAssembly build moves only
tessellation-derived numbers — at most 1.7e-4 relative in volume or area, 0.002
mm in size, 0.54% in bed contact and 9.8% in triangles elsewhere — and no face
or edge count; web/README.md has the table.

The request itself was the defect: a planar wall's parametric diagonal
midpoint is off the diagonal in its own plane, which the deflection check read
as deflection. Vendor patch 0003 (see "A curve that starts slowly meshed in
ten times the triangles") samples the foot of the diagonal's own midpoint,
which on a plane is the midpoint, so nothing is asked for: natively the walls
are two triangles each and the part 20. The WebAssembly build should now
agree, since there is no insertion left to round, but it has not been rebuilt
to check: if it still refines, `re-entrant-loft` goes red there, which is the
measurement still owed.

### The `left` and `right` views were mirrored

A boss standing off a part's +Y face drew at column 94 of 128 in the `left` view,
where it belongs at 34. `View::rotation` hands back the three screen axes as
model directions, and for both side views that triple had determinant −1: a
reflection, not a camera. Every other view was right, which is why nothing
noticed — a mirrored picture of a symmetric part is the same picture, and every
part in `examples/` is symmetric about at least one of these planes. One sign on
each of the two, and `every_view_says_which_way_it_looks` now asserts the
determinant. Nothing else about handedness was wrong — the mesh, the measurements
and the exports were never involved, and `Op::Mirror` is a different thing — but
an agent reading a side view of a handed part got it backwards, which is a defect
no amount of looking harder at the render would have caught.

### A section cap with a line through it

An M10 bolt and nut cut on Y and drawn iso showed a one-pixel dark line down
the bolt's axis while the bolt measured one intact piece. Not the tessellation
and not the second body: 138 uncapped samples, every one on column 768 of the
1536-sample buffer, which is the model's x = −y line — and in iso that line is
where the nut's vertical corner edge at (8.5, −8.5) projects *exactly*, as
does any rod whose tessellation puts a vertex at 315°. A sample on an edge two triangles share passed neither triangle's
f32 barycentric test (−5e-8 on both sides), so its ray lost one crossing, and
the parity that decides cut face flipped all the way down. Sixteen more sat on
thread flanks within half a voxel of the plane, where the clip compared the
*rounded* depth and counted a crossing on the wrong side.

The rasteriser now snaps corners to 1/256 px and evaluates edge functions in
integers with the top-left rule, the rule Direct3D and OpenGL rasterisers use
so that a sample on a shared edge belongs to exactly one triangle; the clip
reads the unrounded depth. Parity is only as good as the crossing count, and a
symmetric view puts real edges on the sample grid far more often than "an
exact float coincidence" suggested. `eval/cases/section-m10-bolt-and-nut.json`
holds the rod's core and the nut's section fully capped, and
`a_section_cap_has_no_line_where_an_edge_lies_on_the_sample_grid` holds the rod
alone at four sizes that drew the line before.

### A part can be five bodies and pass every check

`examples/extrusion-2020.js` was in the corpus for months as one watertight part
with the right volume and 37 edges, and it was five bars: its four T-slot
chambers overlap at the corners, which severs the core from each corner block.
Nothing measured caught it because nothing measured *counted* — watertightness is
per edge, volume adds, and the face count of five closed pieces is a plausible
number. `bodies` in `MeshStats` (connected components of the mesh, joined by
vertex position) is the number that does, and `stands_on` found it first by way
of the end face being five patches. Both are recorded for every case now.

A number in the reply was still not a verdict: on 2026-10-13 a model exported a
plate stand whose through-slots had cut the base into nine strips, with
`bodies: 9` and `print_check: passed` in the same reply, and called it a
watertight solid. `print_check` now fails one returned shape in several pieces,
listing each piece's size and place, and fails any piece that starts above its
body's bed; a named body in several pieces is flagged, since naming is how a
script says it means several.

### A ceiling with a slot through it was reported as a bridge that prints *(fixed 2026-12-04)*

A printed stem for a knob's display stood on a base with a 15 × 18 mm pocket
3 mm deep in its underside. The pocket's ceiling is cut through by the post's
bore, a wire channel that runs out through a wall, and two screw-access holes
that take the walls away for 4 mm on each side. The reply said
`flagged`, defined in its own note as "prints and is reported"; listed the
ceiling last of five flags, after three walls a nozzle lays; called it "bridges:
14.79 mm"; named it `stem`, the tag the whole body wears; and offered four fixes
as equals, one of them "plan support". The model wrote a line about supports and
called the part done, which is what "each flag has a reason" asked of it. The
part did not print.

Nothing was unmeasured. Five things were said wrongly, and each is held now:

- **`flagged` does not say the part prints.** It says these places may not
  print as drawn, and `passed` says pieces, walls and overhang found nothing
  and nothing else was measured. No verdict claims what the check did not ask.
- **A bridge says how much of it is one.** `overhang.rs` calls a ceiling a
  bridge when a line through its middle runs from wall to wall, and the middle
  may sit in a hole. That is the span, and it stays. `Bridge::hanging_mm2` is
  what of the ceiling no straight strand carries from one wall to another, laid
  the way that leaves the least (`planar_supports::least_hanging`, the best of
  90 directions): 0 on a ceiling that bridges whole. The stem's is 108 of
  226 mm². A counterbore's ceiling, Ø8 round a Ø4 hole, is 18 of 38: the strip
  the hole's width, which a slicer lays round the hole in the air.
- **A ceiling on air is read first.** A body whose largest overhanging face is
  a ceiling with no bridge, or one that hangs, goes before every thin wall.
- **A finding names the feature.** A tag on a whole body is on every face of
  it; `print::telling` picks the tag the fewest faces carry.
- **The fix is measured.** The same mesh is read up the other five axes
  (`Overhang::least`): `.printedUp("-z")` when one leaves less facing down, and
  "No axis it can stand on leaves less facing down" after the other ways out
  when none does. An axis counts only if the body rests on a tenth of its footprint
  that way up: the first version told a Ø32 disc to print on its rim, 44 mm²
  less facing down on a 0 mm² bed.

The done rule changed with it: a part is done when `print_check` passes or the
user is told each flag, the first with its fix, once. Whether a model reads it
that way is not measured yet: `eval/field/` has no case for it.

### A stepped bridge is cut where the ceiling says

`.bridgeHoles()` is given no hole and no pocket. `stepped.rs` reads the built
solid: a ceiling is a plane facing squarely against the print direction, above
the bed, with a loop inside it; a hole is stepped when probes 0.01 mm either
side of each of its edges find air inside and material outside, half a layer,
a layer and a half and two layers up. A boss, a dimple, a flared hole and a
roof under two layers thick are left as drawn. The strands run along one of the
ceiling's own straight edges, the way that leaves least hanging with the holes
filled in and then the way that bridges shortest. What it cost to get right:

- **The slot stopped 0.005 mm short of a round wall.** An edge sampler puts no
  corner at the far point of a circle and one either side of it, a rounding
  apart along the slot. `band_run` read the zero-width gap between them as the
  end of the ceiling: a 0.0013 mm² crescent of ceiling stayed, nine faces faced
  down instead of eight, and the volume was 3e-4 mm³ off its closed form. Stops
  within 1e-9 are one stop now, and the kernel tests hold the volume to
  1e-6 mm³ so the next such crescent is not read as integration noise.
- **The check could not see a step holding the layer above.** `held_edges`
  probed 0.3 mm below a ceiling's edge, deeper than a layer, so the slot's roof
  read as held by nothing. It probes 0.05 mm below. The whole corpus measured
  the same before and after.
- **A square tangent to its hole builds.** The Fusion add-in this follows
  widens its strips by 1 µm to stay off the tangency; here the tangent cut is
  valid and exact, so the square is the hole's own box.
- **The corners of the square still hang a little, and the reply says so.**
  Each is held on two sides, and the strand measure leaves a fifth of it
  hanging, the tips against the hole: 0.1 mm² a corner round a Ø3.4 hole, on
  strands 0.4 mm long.

`Bridge::stepped_mm2` is the same hanging measure with the steppable holes
filled in, which is what the fix sentence quotes: "`.bridgeHoles()` leaves
15.2 mm² of that ceiling hanging" on `eval/scripts/board-foot.js`, and the
stepped part measures 15.1. It costs 15 ms a hole to build (27 → 321 ms on a
plate with twenty counterbores), and the print measure has eight faces to read
where it had one (107 → 381 ms).

**The fix is a choice put to the user, and the order is by what it costs
them.** A turn that leaves nothing facing down changes no geometry and is read
first; then the step, a turn that leaves less, two bodies split at the
ceiling, a redraw, support. The sentence opens "before changing the part,
offer the user the choice of these with your pick, each one built and
measured, not guessed". What it took a model to find (docs/PERCEPTION.md,
§27):

- **A trick in the reply is the one variant a model builds.** Before the step
  existed 7 trials of 8 built two or more redraws of their own; with it, 8 of
  8 built the step and 3 built anything else. "Build at least two of these"
  did not move that in three wordings.
- **A way out with no number gets one made up, or is not built.** "Two bodies,
  each printed flat side down" came back as "leaves 0 mm² hanging" from 3
  trials of 8 that never built it; it measures 3.7. So the split is measured
  like the turn and the step (`Overhang::split`): the largest overhanging
  face, when it is a flat ceiling no bridge carries whole, is where the body
  is cut, and what would still face down is everything that does now less
  what lies in that plane, which becomes the upper body's bed. It is offered
  only when the cut leaves one solid each side and the upper one stands on a
  tenth of its footprint; a plate on three posts is four pieces and gets
  "split it where it overhangs". With "which leaves 3.7 mm² facing down" in
  the sentence 7 trials of 8 offered the split with that figure, 5 built it
  and none guessed. It costs two booleans: 43 ms on a plate with twenty
  counterbores (107 → 150 ms), nothing where the largest ceiling bridges
  whole.
- **"Leaves none hanging" was a promise the part did not keep.** With every
  hole stepped `stepped_mm2` is 0 and the stepped part measures 0.4 mm², the
  corners of the square. The sentence says "leaves only the steps' corners".
- **Facing down was read as hanging.** A stepped roof faces down on every
  step, so the part stays `flagged` with the area it had, and 4 trials of 18
  that built the step told the user it "still leaves 24.07 mm² hanging". The
  flag now ends "all of it ceilings bridged from wall to wall but for 0.4 mm²
  that hangs" when every face that faces down is a bridge: of 5 trials that
  built the step after that none said 24.07 and 3 quote 0.4.

### A teardrop is cut where the solid says

`.teardropHoles()` is given no hole either. `teardrop.rs` reads the built
solid: a hole is a cylinder seen from inside, its axis one radius along the
face's outward normal from every point of it, lying square to the way up.
Faces on one axis with one radius and touching stretches are one hole. It is
pointed when probes 0.01 mm either side of its circle find air inside at every
one of seven stations along it and material outside the whole roof, 45° each
side of its top, at one or more; where another hole crosses it the roof is
gone and the teardrop runs on through, which is what manifold-block's two
galleries need. The tool is the whole outline, the 270° arc under the hole as
well as the point, so its cylinder coincides with the hole's and the only
tangency, side to circle, is inside one extruded wire. What it cost:

- **`Face::normal_at` is not a unit vector.** It is the surface's derivative
  cross product, as long as the radius on a cylinder; the axis it placed was
  2.25 mm off and no hole was found.
- **The volume integral of the merged bore reads 1.6e-5 mm³ off.** Printed up
  -y the cut is exact before `UnifySameDomain` and 1.6e-5 mm³ off after it,
  with the merged 270° face's area exact to 1e-14 and its edges on the circle
  to 2e-15: BRepGProp's error on that face, not the geometry. The kernel test
  holds the volume to 1e-4 mm³.
- **A flat's middle touches the circle,** so probing along it for material
  over the hole found air at the tangent point and called every roof too thin.
  The probes run up the sides only, each from its tangent point.
- **A compound of tools that cross cuts two solids.** The print check measures
  the teardrop it offers on the solid it would build, and one cut with every
  tool in a compound took 145153 mm³ from manifold-block where one cut a hole
  took 144875, in two pieces: its galleries cross, and so do their teardrops.
  The tools are fused first, then cut once.
- **What it costs.** A cold `evaluate_part` on shaft-coupler, eight holes on
  their side, went from 308 to 396 ms (median of six, under a load of 6.5),
  and on manifold-block from 273 to 383. The first build cut one tool at a
  time and probed seven stations each, and cost twice that; what is left is
  `BRepClass3d` classifying points near the bores, 2 to 20 ms a hole, and the
  one boolean. Only a body with a hole's roof among its overhangs pays it, once
  per shape: the worker keeps the reading.
- **`on` filters what the solid says; it does not say where the holes are.**
  `.teardropHoles({ on: "axle_bore" })` finds every hole the same way and
  keeps those a face of which carries the tag, the cutter's tag followed
  through the cuts. So the seats beside the bore stay round wherever they
  are cut, whatever the order of cut and call. A hole on its side the tag names is never skipped quietly:
  one too near the surface for the point is refused, offering `flat`, and
  so is one with no whole roof. Under `on` the tool is cut carrying the
  hole's tags, so the pointed sides are the hole's too, for `print_check`,
  `tag_extents` and an edge query's `on`. A plain call tags nothing new: a
  check or a selector saved on the cutter's tag reads what it always did.
  `Op` takes unknown fields without a word, so an older host would have
  read `on` as nothing and pointed every hole: the graph requires
  `teardrop-holes-on`, which an older host refuses by name.
  `bridgeHoles({ on })` is the same, naming a hole by its wall or the
  ceiling round it; a named hole sharing a slot with one `on` leaves out is
  refused, the slot running through both.
- **The offer is measured per tag, at most four.** Each tag nearest a hole
  is its own cut and mesh, on the solid `{ on }` would build, so the figure
  a model quotes for "the seats stay round" is the seats' own roofs. The
  four are the tags whose holes have the most roof facing down. A tag whose
  hole is too thin for the point, or has no whole roof, is not offered,
  since that call is refused; one tag on every hole is that tag's call
  alone, one measurement.
  A cold `evaluate_part` on manifold-block, two tags, went from 244 to 304
  ms (median of five, under a load of 15), the keel from 28 to 38, and
  shaft-coupler, one tag on all eight holes, did not move. Subtracting each
  hole's roof from the figure for every hole would cost nothing and be
  wrong wherever teardrops cross, as manifold-block's do.

**A plane at 45° is not an overhang.**
The check counted a face "at or under" 45°, so a pointed hole measured 2r of
side per mm where its roof had been r·π/2, more than before, and a flag on it
offered "split it or plan support" for faces drawn at 45° to print. A plane
within 1e-6° of the threshold is on it now and counts for nothing. A curved
face's triangle is a chord, and a chord whose ends sit either side of 45°
reads 45° exactly while half the surface under it is past the threshold; on
the hinged box's knuckle bores that was 34.2 mm². So the tie was given to
planes only, told by the mesher's three normals at a triangle's corners being
one, and a curved face stayed on its chords until the next paragraph.
chamfer-through-a-tray-wall faced down on its
eight 45° chamfers and nothing else: 970.5 mm² and a 1999.176 mm³ support
prism became 0. That support figure had stood as the sign that a body in
pieces describes every face; `every_meshed_face_is_described_in_its_own_body`
in `serve.rs` holds that fix itself.

**A cone on the angle read half overhanging** *(fixed 2026-12-06)*. Left to
its chords, a cone has no lean of its own: a 45° chamfer round a boss is
triangles that read 44.3° and 45.7° by turns, so the check reported the half
that read under, 64.499 mm² of 128.8, and flagged the part, where the same
chamfer along a straight edge passed. Of the 36 seed parts 12 carried such a
cone and five were flagged for nothing else. The lean is now the surface's
own at each corner of a triangle, from the mesher's normals (`leans` in
`overhang.rs`), and a triangle is cut where that lean crosses the angle
(`under`), for the body, the turn, the split and the teardrop alike. A plane
keeps its chord, which is exact. One tie covers both and is 1e-4°, because
the mesher keeps its normals in single precision: a plane drawn at 40° read
40.0000013° from them. What moved, against closed forms:

- all-but-the-uprights, four bed fillets: 80.344 to 90.182 of 90.308 mm²;
- hinge-bracket, the pin bore's roof: 60.029 to 62.173 of 3.3 × π/2 × 12 =
  62.204;
- hinged-box's base, three bores and the groove's 16: 220.943 to 203.865 of
  204.03.

Each is now a chord under its surface, 0.05 to 0.15 %, where it had been 2
to 12 % off either way. chamfer-round-bed-rim holds the cone at nothing
facing down. A bed relief shallower than the angle, 0.4 up over 1.2 across,
is still overhang by this measure, on a round rim as on a straight one
(docs/NEXT.md, "A bed-edge relief is flagged like any overhang").

### A split is measured piece by piece

The overhang flag offers to cut a body at the plane of its largest ceiling,
and since 2026-12-06 the cut may leave several pieces a side. `cut_at` in
`overhang.rs` takes the body's intersection with a slab under the plane and
one over it, lists each side's solids (`Shape::solids`), meshes every one and
measures it as a body printing on its own bed: what faces down, what it
stands on, its extents. The offer is made when no volume is lost, there are
six pieces or fewer, each stands on a tenth of its own footprint, and together
they leave half or less of what faced down. It carries what it costs: the
area the upper pieces rest on the lower ones by, which is what has to be
glued or screwed, and the smallest piece. `print.rs` withholds it when that
piece is under the 0.8 mm a wall is held to.

`.splitAt(height)` and `.pieces(n)` are the same cut as operations, because a
body returned in several solids is `failed` and an offer nobody can build is
words. `Op::SplitAt` keeps one side of the plane, `Op::Piece` one solid of a
shape in `of` pieces, in order of their centres along x, then y, then z;
asked for another count it refuses and names the count.

A cut across the bed's own plane can follow a line that locks, `.splitAt(at, {
up: "x", seam: "puzzle" })`. That line is cut through the whole of a part, not
through its cut face alone: a region only as wide as the face gave a dog's head
and tail, which stand wider than its waist, to the wrong half in three pieces
(docs/ARCHITECTURE.md, "A seam is the user's line").

What the rules came from, over 288 bodies of the corpus and the examples
(2026-12-05, read with a hook in the measure that is not kept;
`examples/split_survey.rs` lists the offers that remain):

- **37 bodies have a flat ceiling no bridge carries as their largest
  overhang.** With one solid each side the per-piece figure equals what the
  old rule read off the uncut body, on every one of them.
- **Five more are offered now.** Four leave nothing facing down: coin-cups
  (1 + 2), key-box-shades' glasses (2 + 1), stands-on-stubs (3 + 1) and
  voxel-bonsai's pot (4 + 1). Cubism-tree's canopy (2 + 1) leaves 571 of
  1555 mm².
- **A piece that does not stand ends the offer:** a car's wheels, a blade
  under a shade, a shell's five ribs. Past six pieces the cut is taking an
  assembly apart: a plate stand's 14 and 18 pegs, a coin holder's 13 tubes.
- **Half or less, or nothing.** Three splits offered before left more than
  half facing down, timing-pulley 129.7 of 251.1 mm², and are not offered
  now. A share of the ceiling was tried as the threshold first and dropped:
  the joint's area says the same thing in a number the user can weigh.
- **What it costs.** 3 to 13 ms on a body with such a ceiling (median of
  five cold `evaluate_part`, under a load of 9): 205 to 217 on a 1859 mm³
  stem cut in three, 95 to 103 on coin-cups, 56 to 59 on board-foot; nothing
  on a part without one.

**The offer names what its cut leaves thin.** A cut can leave a knife edge
where it meets a chamfer, or a skin where a counterbore stops 0.1 mm over the
plane, and a split built from an offer that said neither turned `flagged`
into `failed`. `thinned` in `overhang.rs` reads each piece the way
`measure_wall_thickness` reads a built one: `edge_wedges` along the cut
face's boundary for an edge with under 60° of material, `close_pairs` for a
face within a millimetre of the cut face with material between the two. The
sentence gives each with its place, "the cut leaves a knife edge at [-4.371,
-13.3, 3] and a 0.1 mm skin at [0.813, -8.423, 3], to blunt and to open or
thicken", and leaves out a skin of the 0.8 mm a wall is held to or more.

- **It says what the check then says.** On the part this was written for, a
  stem outside the corpus whose pocket roof hung 108 mm², the offered split
  builds in three bodies that leave 55.4 mm² facing down, as offered, and
  `print_check` fails them on a 0 mm edge at that same point and a 0.1 mm
  wall. cover-plate's offer names a knife edge at [22.316, 0, 0], where its
  spigot meets the plane at 0°; built, the under piece fails on a feather
  there.
- **Of 25 splits offered over the corpus and the examples, one carries a
  knife edge and three a skin:** cover-plate; board-foot-bridged 0.2 mm, the
  steps' own layer; voxel-bonsai's pad 0.5; key-box-shades' glasses 0.904,
  which is not named.
- **What it costs.** 14 ms more on the stem (215 to 229, median of five,
  load 4) and 1 to 4 on board-foot, coin-cups and the doll's chair, on a cut
  that is otherwise offered and nowhere else.

Not print-tested.

### A piece standing on another read as a void in it

`Tessellation::stats` nests the mesh's closed shells by ray parity from one
point of each, and took the first vertex. A leg cut off under a seat has
that vertex in the seat's underside: the ray starts on the seat's surface,
crosses nothing on the way in, leaves through the top once, and the leg read
as a cavity of the seat. The doll's chair in five pieces reported `bodies: 1,
voids: 4`. Touching bodies had always been open to it; a split makes every
pair of pieces touch on a plane. `lies_inside` now takes the first point of
the shell that is more than 1e-4 mm from every triangle of the other.
Whether two touching pieces count as one body or two still follows the
mesh: shells are joined through vertices at one position, so box legs whose
corners meet the seat's corners are one body with it and round legs are
five.

### A solid can cross itself, or face inward, and pass every check

`BRepCheck_Analyzer` judges each face against its own boundary; it does not ask
whether two faces of a solid run through each other, or which way the solid
faces. The mesh backstops do not either: a self-crossing surface still closes,
and an inside-out mesh encloses the same negative volume as its inside-out
solid, so the two volumes agree. Measured on shapes that built and passed all
of it: a sweep whose last leg crossed its first (the overlap counted twice in
its volume); a star lofted to itself three corners on (volume −3382 mm³); a
tray's bottom edges chamfered deeper than its walls, the chamfer faces running
through the pocket; rounds on either side of a 1 mm gap crossing each other;
a 0.4 mm blend whose corner patch folds over; and, at integration, a walled
smooth loft that probed a point 300 mm outside it as material.

`BOPAlgo_CheckerSI` finds the crossings and a point classified against each
shell finds the orientation; docs/VALIDITY_CHECKS.md has where each runs, what
each costs, and the fuzz sets. The first thing to suspect about a new
construction that turns surfaces into a solid is both of these, not closure.

### A fillet that fails can still change the shape it was given

`BRepFilletAPI_MakeFillet` widens tolerances on the vertices and edges it is
handed, in place, and a `TopoDS_Shape` is a handle: the input, every clone of
it, every earlier probe and any cached subtree sharing those vertices see the
change. Measured on two crossing cylinders: after a 1.5 mm blend that built and
was refused, a vertex of the untouched union sat at 42 mm tolerance, and the
self-intersection check then read 130 vertex contacts on a sound 1.13 mm blend.
Treatments now build on a topology copy (vendor/opencascade PARCAD-CHANGES.md).
Booleans alter their arguments too, but by at most 4.7e-7 mm over the corpus.

### A shell of anything treated or combined was refused, blaming the author

`BRepOffsetAPI_MakeThickSolid` hands back the inward offset of a filleted,
chamfered or combined solid as a bare closed shell, not a solid; subtracting a
shell removes nothing, and the part was refused as "the operations cancelled
all the material away". 37 of 80 fuzzed shells hit it — every one a plain,
buildable part. The cavity is now closed into a solid and turned outward, and
the result is held to part volume minus cavity volume;
`shell-filleted-box` and `shell-of-a-union` hold it to closed forms.

### A correct solid can mesh as a closed fragment of itself

A model building a unicorn over MCP (2026-09-14) reported that "unions lost the
body" while the report said built and watertight. Reproduced, the union is not
the defect:

```js
union(sphere(10), sphere(10).rotate("x", 90))
```

The fuse returns **4188.79 mm³ exactly** (`BRepGProp`), already one face, and
`BRepCheck` calls it valid. `BRepMesh` then triangulated that face as 198
triangles enclosing **727.70 mm³**, a 10 × 20 × 20 closed fragment: watertight,
one body. Every number the report shows is read off the mesh, as are the
preview and the STL, so all of them described the sliver; only a STEP export
was right.

The common factor is an operand unioned with a rotated or mirrored copy of
itself, so both share one curved surface with different parameterisations —
which a figurine does every time a copy lands on the original. It is three
defects, each in a representation rather than the geometry:

| union with its copy | before | cause | after |
|---|---|---|---|
| `sphere(10)` turned 90° about X, or also moved | closed fragment, 727.70 mm³ | copy's seam left on the face as an INTERNAL wire; BRepMesh meshes only the region it cuts off | 4188.79 mm³ B-rep, mesh 4182.71 mm³ — plain `sphere(10)`'s |
| `sphere(10)` turned 37° or 89° about X | open mesh (4 / 2 edges) | same | same |
| `cylinder(5,20)` turned 45° about Z | open mesh, B-rep 523.60 mm³ | `Shape_drop_unused_seam_pcurves` dropped a seam pcurve the other half of the split side still used — pcurves are per surface, not per face | 1570.80 mm³, 3 faces, mesh = plain cylinder's |
| `torus(10,2)` turned 30° about Z | "a mesh with no vertices" | `UnifySameDomain` welds the halves into one face with no wires; BRepMesh skips it | 789.57 mm³ B-rep, mesh 786.57 |

The fixes are in the vendored crates (see their PARCAD-CHANGES.md): after every
unify, `parcad_tidy_faces` drops INTERNAL edges and rebuilds a wireless face
with its natural bounds, and the seam pass keeps a seam another face on the
same surface borders. `AllowInternalEdges(false)` does not strip existing
internal edges; it only stops the unifier making new ones. Measured over
sphere, cylinder, torus and cone, each unioned with itself turned 30/45/89/90/120/180°
about X, Y and Z and mirrored in each plane: all 84 build and pass both
backstops. In the corpus only `tangent-blend` moved — two internal imprint
lines on its side walls gone, 50 edges to 48, volume unchanged.
`ShapeFix_Shape` also rebounds the torus but leaves the sphere's internal wire;
`ShapeUpgrade_ShapeDivideClosed` makes the sphere BRepCheck-invalid; a finer
angular deflection meshes the same fragment.

The worker keeps three backstops behind this: a mesh that does not close; a
face the mesher left untriangulated; and a closed mesh whose enclosed volume
differs from the solid's by more than `2 · area · deflection`, the most a
tessellation within that deflection can account for. Each names the fix for a
cause not yet repaired: overlap the operands by 0.01 mm instead of letting a
copy coincide. `eval/cases/coincident-*-union*.json` hold the four rows down.

Two guards were tried first and taken out because the defect never reached
them: a union volume floor (result ≥ larger operand) and a volume check across
`UnifySameDomain`. Both read the exact B-rep, which was never wrong.

### A closed chain of 2D curves concatenates starting at its last piece

A part of 2026-09-18 put sixteen `sphere(1)` beads on a `sphere(8)` at a bolt
circle of 7.4 mm and would not build: 116 of its mesh edges bordered one face.
It reads like the section above, and it is not — those are an operand fused
with a *copy of itself*. Here the boolean was exact every time:

| stage | faces | volume | BRepCheck |
|---|---|---|---|
| `sphere(8)` | 1 | 2144.6606 | valid |
| `sphere(1)` | 1 | 4.1888 | valid |
| after `BRepAlgoAPI_Fuse` | 3 | **2145.1397** | valid |
| after `clean()` | 2 | **2140.7807** | `BRepCheck_NotConnected`; the bead's face unorientable |

When a bead's kept cap straddles the bead's own seam (u = 0), the fuse returns
the cap as two faces sharing that seam, and the intersection circle as two arcs
meeting where the seam crosses it. The unify's face pass welds the cap into one
face and drops the seam, correctly. That leaves the arcs meeting at vertices of
degree two, so the edge pass merges them into one closed circle — and the new
edge's pcurves sit **1.233 mm off its 3D curve at every parameter**, on both
faces: the chord of 1.673 rad, the first arc's span. `ShapeFix_Face` then
rebuilds the bead's face around a degenerate edge at its pole, and the bead is
gone.

The shift is `Geom2dConvert::ConcatC1`. It joins each piece to the group so far
with `Geom2dConvert_CompCurveToBSplineCurve::Add(curve, tolerance)`, whose
`After` argument defaults to `false`. `Add` reads it only when the new piece
meets both ends of the group — a chain that closes — and there the default
prepends the last piece, so the concatenation starts one arc late.
`UnionPCurves` reparametrises that curve against a 3D circle that starts at the
first arc. The 3D twin, `GeomConvert::ConcatC1`, already passes `true` at the
same step; `vendor/occt-sys/patches/0004-concat-closed-chain-appends.patch`
makes the 2D copy do the same. Called directly, `ConcatC1` returns identical
poles before and after for every open chain tried, so nothing else moves.

What each suspect was cleared by, since each looked right at some point:

- the mesher and the backstop — the B-rep was invalid and short of volume
  before anything meshed it;
- ParCAD's seam-pcurve pre-pass and `parcad_tidy_faces` — skipping either
  changes nothing;
- the loosened merge tolerances — 1e-4 through 1e-9 break identically;
- the order of the unify's two passes. Edges before faces builds this part,
  because the edge pass then runs while the seam still splits the circle — but
  it leaves unmerged every edge a face merge would have exposed, and five corpus
  cases gained edges. A third edge pass restores them and breaks the bead
  again. Ordering only moves the defect;
- `UnionPCurves`' projection fallback and `ShapeFix_Face` — each is correct
  when handed a correctly parametrised edge.

The window is narrow and closed form, which is why this arrived as "unions are
broken" rather than as a seam question. The bead's kept cap has half-angle
arccos(0.557) = 56.2°, so its seam cuts the circle only below that; below 5.96°
the big sphere's seam cuts it too, the arcs meet a third edge, and they never
merge. Swept a degree at a time, one bead failed from 6° to 52°. `polar(4, …)`
puts every bead on ±X or ±Y and builds; `polar(16, …)` does not.
`eval/cases/beads-on-a-sphere.json` holds it.

**The failures were the loud end of it.** From 53° to 56° the first arc is short
enough that `ShapeFix_Face` lets the shift through: the part builds, BRepCheck
passes and the volume is right, while the merged edge's pcurves sit 0.759,
0.641, 0.481 and 0.186 mm off its 3D circle. No backstop reads that and no corpus
number moves with it; it is measured with the edge's own curves, the surface at
its pcurve against its 3D curve.

### A seam cut the rim of a bead in two

OpenCASCADE gives every closed surface a seam — a sphere's runs pole to pole
along +X — and a seam has to end on whatever boundary it crosses. Fuse a ball
onto a sphere on +X and the sphere's seam ends on the ball's rim, putting two
vertices on it: the rim is two kernel edges. Nothing is wrong with the solid.
But ParCAD already hid the seam itself, so what a person saw was one bead in a
ring of fifteen with its rim halved, and a selector over the rims matched 16,
so `.expect({ count: 15 })` failed on a part with fifteen beads.

Moving the seam only moves the split: the big sphere turned 12° about Z put it
between the beads and onto the fillets' circles instead, 21 faces and 27
edges against 19 and 20. The representation needs its seam somewhere, so the
fix is in what ParCAD counts, not in the solid. `Shape::logical_edges` groups
the kernel's edges into the part's: seams, splits between faces of one surface
and degenerate poles are no edge, and at a vertex that only such an edge also
reaches, two pieces of one curve are one edge. The viewer and every selector
read the same grouping, so they cannot disagree; a treatment still receives
every kernel piece. "One curve" is exact — the same `Geom_Curve`, or equal
lines or circles — and two different curves meeting there stay apart.

What moved: the drawn-curve count of 16 corpus cases, each join checked to be
two pieces of one circle at a seam or split (pipe and tube rims, a cylinder
section drawn as two arcs, arcs across +X); one recorded `expect({ count: 2 })`
that had been counting a tube rim's two halves, now 1; and no volume, face,
kernel edge or validity anywhere, and every seed part still builds.

One count was missed until 2026-10-13: `edges` beside a treatment in a reply
counted the kernel pieces the builder receives, so the beads' rims read 17
while `.expect` counts 16, and pasting the reply's number failed the build.
It is now the selector's own logical count
(`eval/cases/fillet-counts-a-split-rim-once.json`).

### A closed fillet ring was reported as crossing itself at its seam

The v0.0.14 release corpus failed on Windows alone:
`fillet-counts-a-split-rim-once`, the sixteen beads with every rim rounded by
0.2 mm, refused as "its surface runs into itself near (7.449, 2.859, 0.808) (a
face crosses itself)", with 0.1 mm measured to fail as well and 0.09 to build.
macOS built it — and the same macOS build refuses the same part at 0.1 mm (near
(6.022, 5.279, 0.613)) and at 0.15 mm (near (7.432, 2.840, 0.854)), while
building it at 0.05–0.09, 0.11–0.14 and 0.16–0.5. A round that cannot fit at
0.15 and fits at 0.14 and 0.16 is not a round that does not fit.

Each round is one rational B-spline face all the way round a bead (degree 2
across the section, 10 along it, 3 × 47–62 poles), closed by a seam edge where
its spine starts. The surface closes to 1e-9 mm there, and a 0.002 mm mesh of a
flagged ring has no two triangles crossing. The point named is on the 22.5° or
45° bead's ring, 9–19 µm from its seam, where that bead's own seam meets its
rim. `IntTools_FaceFace` of a face with itself runs
`IntPatch_PrmPrmIntersection`'s one-surface walk, seeded by the
self-interference of a polyhedron over the surface, which excludes triangle
pairs sharing a node and nothing else. The triangles on the two sides of the
seam share no node — the closure is topology the polyhedron never sees — so at
some radii they seed a walk, and every point walked from them has either both
preimages on the seam (v₁ = v_max, v₂ = v_min, u₁ = u₂: one point of the face)
or one preimage outside the face, 2–17 µm past v_max or u_max, where the
B-spline extended beyond its end lands on its own start. Stock
`BOPAlgo_CheckerSI` reports the same face, so this is OpenCASCADE's check and
not the fresh-face subclass; the closed analytic surfaces it skips by type —
cylinder, cone, sphere, the ring torus — would meet themselves at their seams
the same way. Which radius trips it is the last bits of the seeds and steps,
which differ between arm64 clang and x86_64 MSVC: the 0.15 of one is the 0.2
of the other.

`ParcadFaceSelfIntersection` (vendor/opencascade-sys `wrapper.hxx`) now reads
the verdict off the walked lines: a face crosses itself where some walked
point has both preimages inside the face (`IntTools_Context::IsPointInOnFace`)
and not both within tolerance of one of its seam edges — the checker's own
rule, an interference other than through a shared sub-shape, applied to the
one sub-shape the polyhedron cannot see. A face the stock check passes still
passes; the folded corner of `refuse-folded-blend-corner` is still refused,
its crossing being interior. `eval/cases/fillet-ring-closes-on-itself.json`
holds the 0.15 mm part, and `a_fillet_ring_closed_by_a_seam_does_not_cross_itself`
all three radii.

### Delabella, OCCT's other triangulator, meshes an extruded spline open

`IMeshTools_Parameters::MeshAlgo`, or the `CSF_MeshAlgo=delabella` environment
variable the default factory reads, swaps OpenCASCADE's Watson triangulator for
Delabella. It is faster — on ParCAD web's planter, 199k triangles over 37
revolved bumps, the mesher went 1.27 s to 0.94 s and the whole part 3.29 to
2.86 (M4 Max, release); in WebAssembly it saved 6% of the mesh time — and it
returns meshes that do not close. Two lines are enough:

```js
return extrude([[-10, 0], [10, 0], { bezier: [[0, 20]] }], 3);
```

82 of that shape's 240 mesh edges border one face instead of two, which the
worker's first backstop refuses; a `{ spline: … }` section reads 98 of 288. The
same shapes mesh watertight under the default. The failure follows the *surface*,
not curves in general: a box, a cylinder, a sphere, an `extrude` whose curve is a
circular arc, a `revolve` with a spline section, and a `loft` between those very
Bézier outlines all pass. What fails is a straight extrusion of a B-spline, and
the planar caps that curve bounds. Two corpus cases hold it down —
`parabola-bezier` and `curve-edges-by-kind` — and two more drift past tolerance
under it: `probe-port-meets-gallery` reads a 5 mm wall as 5.003, and
`thread-m8-3-turns` gains 6.2% triangles.

Delabella is not OCCT's default and its factory chooses a different algorithm per
surface type, so this is a less-travelled path; measured on OCCT 8.0, 2026-09-16,
and not reported upstream (their tracker's only Delabella item is an unrelated
pointer-arithmetic fix from February 2026). The symptom is all that has been
observed — free edges counted by our own check — not a dump of which face loses
its triangles. `MinSize` was measured at the same time and is not worth having
either: at 0.05 mm it removes 1% of the triangles and no time, because the count
is set by real curvature, not by slivers.

### A helix cut through its own cylinder opened past two turns *(fixed before it was diagnosed)*

A groove swept along a helix and cut from a cylinder on the same axis, at the
helix's radius, was recorded in the helix commit (`32feba99`) as building and
closing at one and two turns and not at three:

| `cylinder(3, 10).cut(pipe({ helix: { radius: 3, pitch: 2, turns } }, 1))` | at `32feba99` | on main since `a5f1ccda` |
|---|---|---|
| 1 or 2 turns | watertight | watertight, 275.82 / 268.90 mm³ |
| 3, 4 or 12 turns | 8 mesh edges border one face; refused | watertight; 3 turns 261.98 mm³ = closed form |
| a V groove, 8 turns | 261 open edges (117 in the original script); refused | watertight |
| a V ridge unioned onto a core, 8 turns | 1361 open edges (1043 in the original); refused | watertight |

**The boolean was never wrong, and neither was the mesher.** The defect was
parcad's own `Shape_drop_unused_seam_pcurves`, the pre-pass `clean()` runs
before `UnifySameDomain`. A helical groove splits the cylinder's side into
strips — one more per turn — that all lie on one `Geom_CylindricalSurface`,
and each strip's wire uses its piece of the seam line once. The pass read "used
once" as a stale seam and dropped one of the edge's two pcurves; but pcurves
are stored per surface, not per face, and the neighbouring strip was using the
one it dropped. Measured stage by stage in a C++ probe mirroring the pipeline
at 3 turns:

| stage | B-rep volume | BRepCheck | open mesh edges |
|---|---|---|---|
| `BRepAlgoAPI_Cut` | 261.9828 mm³ (closed form 261.982900) | valid | 0 |
| seam pass, unguarded | 205.7516 | `UnorientableShape` ×2 | 8 |
| seam pass, guarded | 261.9828, 0 pcurves dropped | valid | 0 |

Serial or parallel, one `Build()` or two, the same. The fix is the guard
`a5f1ccda` added for a different part — a cylinder unioned with its own rotated
copy, GOTCHAS "A correct solid can mesh as a closed fragment of itself" — which
keeps a seam another face on the same surface borders. The helix branch was cut
from main before that commit and measured there; nobody re-measured after the
merge. Confirmed in the real pipeline: the helix commit's own worker opens by
exactly the recorded counts, and the same tree with only that 15-line guard
applied closes every row with main's numbers. `eval/cases/helical-groove.json`
holds the 3-turn cut to its closed form.

At one and two turns the unguarded pass dropped pcurves too; in the pipeline
the result still meshed and exported right (STEP 268.903 mm³ at two turns),
which is why the table's first row passed.

### Threads: which construction measures right

`threadedRod` and `threadedHole` build an ISO 68-1 basic-profile thread as
`Op::Thread`. What was measured before choosing, on an M8 × 1.25 and then on
every coarse size M2 to M20 at 1 to 20 turns, both hands, against the slab
closed form `V = π r1² L + 2π L / P · ∫ r w(r) dr`:

| construction | from | result |
|---|---|---|
| tooth in the axial plane swept (MakePipeShell, Frenet) along a **one-edge** helix; core ∪ tooth; ends cut by two boxes | parcad's `sweep` | valid and closed; 206 of 220 within 1e-5, the rest 1–3e-5 — the fitted spine |
| the same along a helix of **one edge per turn** | FreeCAD `makeLongHelix` + PartDesign Hole | 220 of 220 within 1e-5 (the rods about 1e-6, the tooth alone 8e-7 of Pappus); bolt and nut pairs 36 of 36 |
| the same, end faces sewn on (FreeCAD's exact route) rather than `MakeSolid` | FreeCAD | the rods the same; the tooth alone 4e-9, below anything the boolean after it keeps, so parcad keeps `MakeSolid` |
| four ruled faces between helices, two planar caps, sewn | cq_warehouse `Thread` | rods right, but the tooth alone read +25% / −12% of Pappus while `BRepCheck` passed it: rejected |
| `ThruSections` (ruled) between two closed wires on coaxial cylinders | OCCT MakeBottle tutorial | invalid solids of wrong, some negative, volume at 3, 8 and 20 turns; the tutorial's two-turn ellipse is not a 60° thread, and it never fuses its thread either |
| one 11-section loft per turn, fused | bd_warehouse `Thread` | valid, closed, and short everywhere — the tooth 1.1e-4, the rod 8e-5: a loft approximates the helicoid |

And two ways to finish the chosen construction that return **valid, closed,
wrong** solids with no warning beyond `BOPAlgo_AlertFaceBuilderUnusedEdges`:

| finish | result |
|---|---|
| core **shorter** than the swept tooth, so the tooth overhangs the core's ends | 94 of 132 rods 16–100% short, some empty |
| ends squared by a **common with a cylinder** rather than by cutting boxes | fails the same way on the overhanging form; on the chosen form with a one-edge spine, 5 of 132 fail once the cylinders' seams are turned 37°. A box has no seam |

So `build_thread` in `backend.rs` sweeps along one edge per turn, gives the core
exactly the swept height, and cuts two boxes; and because the wrong answers
above were all valid and closed, it measures every thread it builds against the
closed form and refuses one more than 2e-5 off. Two things follow for authors:
the tooth crosses +X at z = 0 of the thread's own frame, so a rod and a hole
mate only a whole number of pitches apart (or turned by 360° × offset / pitch)
— `between_bodies` reads a pair out of phase as interfering — and a clearance
`c` on each part is `c` across the flanks, shortened by the lead angle to
`c (2/√3) / √(4/3 + (P / 2πr)²)`.

### Threads: how an end is finished

Squared off, a thread's 30° flank meets the flat at a knife edge, and the print
check fails every size. `chamfer` on `threadedRod` and `threadedHole` takes a
45° cone off that end (`ThreadEnd` in `graph.rs`), which leaves 75° there. The
cone stops `P/16` inside the root, or `P/16` past a hole's major diameter: on
the root itself it would meet the core along the end's own edge.

**It is an option, and square stays the default.** CadQuery's and build123d's
`IsoThread`, BOSL2's `threaded_rod` and FreeCAD's threaded rod finish an end
unasked, and ISO 4753 draws the chamfered one down to the minor diameter. But
parcad's commonest rod is a bolt with a head on one end, and there the cone is a
groove at the joint: on an M8 with 0.2 mm of clearance, 29.1 mm² in place of
36.9. Nothing in the reply would say so, and every saved part would change. A
square free end fails loudly, and the failure names the option.

**The countersunk cutter's cones are part of its core**, one turned solid the
tooth is fused to once. Two other constructions were measured:

| construction | result |
|---|---|
| each cone fused onto the threaded core | the cutter right to 2e-5, and every through hole it cut left a surface that did not close |
| one turned core, its seam at +X | left-handed, whole turns, both ends open: 1–38% wrong at every one of 15 sizes, caught by the volume gate |
| one turned core, its seam at −X | 1050 of 1050 rods and nuts, M2 to M40 × 3, 1 to 13.7 turns, both hands |

The tooth's faces join at +X once a turn, so a seam there runs through the same
points.

**A tooth is not a thin wall.** Its flanks enclose 60° less the lead angle, a
hair under the 60° from which the thickness sweep reads an edge, so every
thread under M10 failed the print check on its own crest, √3·P/8 across.
`ThreadReading::Tooth` marks that reading, and `ToothCrest` in `print.rs` judges
it by how much of the tooth stands narrower than the 0.3 mm floor: nothing said
where the crest is wider, flagged while at least half the tooth is laid, failed
past that. M4 × 0.7 loses 0.184 of 0.379 mm and is flagged; M3 × 0.5 loses 0.206
of 0.271 and fails.

### The volume integral misreads a wavy B-spline wall

`Shape::signed_volume` — `BRepGProp::VolumeProperties` with the adaptive
`Eps` — is the reference the mesh backstop compares every mesh with, and on a
wall extruded from a wiggly B-spline it is the number that is wrong. Measured
on a 120-point circle of radius 20 with ±0.15 mm of noise on every point,
extruded 10 (the true disc is 12566 mm³), against the area the curve's own
dense samples enclose by Green's theorem:

| curve through the points | samples × 10 | mesh at 0.01 mm | B-rep, eps 1e-7 | B-rep, eps 1e-10 |
|---|---|---|---|---|
| `{ fit }` at 0.2 mm, 35 poles | 12568.9 | 12564.1 | 12666.6 | within the allowance |
| `{ spline }` (interpolating), 123 poles | — | 12571.3 | 12828.3 | 11947.7 |

The mesh sits where a chord tessellation should, 0.04 % under; the integral
is 0.8 % high on the fit and 2 % high on the interpolant, and *5 % low* on
the same interpolant when asked for more precision — not converging, moving.
Nor is waviness needed: a 36-point cam fitted to 19 poles at 0.05 mm and
extruded 8 read 13045 mm³ against a mesh of 12662 and samples of 12666, and
the field suite's first model spent eleven refused calls on it. The surface
is the culprit, not the curve — `MakePrism` sweeps a B-spline edge into a
`Geom_SurfaceOfLinearExtrusion`, and the same cam as a ruled loft between the
section at its two heights (a `Geom_BSplineSurface` of the same shape) reads
12663.5. So `Op::Extrude` now sweeps every curved outline as that ruled loft
and keeps `MakePrism` for polygons; the three curved extrusions in the corpus
kept their volumes to the recorded digits and mesh in a fifth of the
triangles.
`BRepGProp::SurfaceProperties` has the same trouble one dimension down: on
the planar face a lamp section's fitted curve bounds (131 poles) it read
8488 mm² where the curve's samples enclose 8835, and the inset guard built
on it refused a good inset for "growing". Faces from arcs, planes and smooth
fits of few poles integrate to the last digit, which is why the corpus never
saw it; the backstop's refusal on such a part is a false alarm that reads as
a missing surface, and its message now says so. That was the fixed-order
rule: the adaptive one a reply's area has been read from since 2026-10-13
reads a 331-pole fitted cap to a millionth of Green's theorem over its
samples. Extrusions no longer make the surface it misreads, and the inset
guard measures both its areas by Green's theorem over dense samples of the
wires instead. A sweep along a straight path still can. Fit the curve at
a looser tolerance, or smooth the points, and the integral settles. `eps`
stays 1e-7.

### A curve that starts slowly meshed in ten times the triangles *(fixed)*

The mesher judged a face in its parameters, so how fast a curve ran through
its own parameter showed up in the triangle count even when the shape was the
same. One arc of radius 20 over 2.5 rad, extruded 10: drawn with `{ curve }`
in its angle, 240 triangles; with angle `t²/2.5`, so it starts at rest, 1030.
The involute is the case that matters: its speed in the roll angle is `rb·t`,
zero on the base circle — intrinsic, because its curvature is infinite there
and a polynomial can only follow that by stopping — so a certified 20-tooth
gear meshed in 20300 triangles against 1916 for a `fit` through the same
flanks, and its mesh took 182 ms against 117.

Two assumptions in BRepMesh, both about B-spline faces, and
`vendor/occt-sys/patches/0003-mesh-deflection-at-the-foot.patch` changes both:

- **The deflection check sampled a link at its parametric middle.** On the
  ruled flank wall a link running up the wall has its parametric middle
  `rb·dt²/8` along the wall from its own middle — 0.014 mm on one knot span of
  a module 2 gear, over the 0.01 mm deflection — so every diagonal "failed",
  was split, and the new diagonals failed the same way: eight passes and 450
  triangles a flank. The sample is now the foot of the perpendicular from the
  link's (or triangle's) own middle. Measured over the whole corpus that is
  also the more *correct* check: the parametric middle had let parts mesh
  outside 0.01 mm (the helical groove to 0.011, a helical spring to 0.017),
  and the parts that gained triangles are those, now all nearer their
  surfaces and seven of them inside the deflection.
- **A knot where the normal cannot be computed added a row of nodes.** The
  flank's zero-speed edge is such a place, and it sits on the face's
  boundary, where no node is ever inserted; the row it added at v = 0.5
  doubled every flank. Only knots strictly inside a face count now.

The node inserted for a failing element is the sample itself — the surface
point that failed. Inserting it at the parametric middle with the sample at
the foot was tried, and left every twisted or helical part measured outside
its deflection (`untriangle-v3` 0.0096 → 0.0166 mm worst; the split no
longer removed the deviation it was made for, and the passes ran out).

### A twisted wall's straight edge was one link *(fixed)*

`untriangle-v3` built on macOS and Linux arm64 and was refused on Linux
x86_64 with two of 38616 mesh edges bordering one face. Not the compiler.
BRepMesh discretises an edge by its own curve, so a straight ruling of a
twisted wall stays one boundary link however far the face's normal turns
along it, while every interior link is held to `AngleInterior` (1 rad). The
triangle standing on the ruling then always has a side to the far corner
spanning the whole turn; the interior splits that side at its middle each
pass, the new node is the next apex, half as near the ruling, and only the
11-pass cap ends it. On x86_64 the two walls sharing a ruling ended their
chains 0.0008 mm from it, and the 0.001 mm weld fused the pair into one
vertex with four triangles on each of its edges; arm64's rounding stopped a
pass short and they stayed apart. A MinSize floor against frontier
links was tried and measured inert: the chain runs through the angular
check, which never asks it. `vendor/occt-sys/patches/0005-split-edges-where-
the-normal-turns.patch` splits a boundary segment where the normal turns
more than `AngleInterior`, a node both faces share by construction, and a
Delaunay triangle cannot then reach from an apex near the ruling past its
neighbours on it. `crates/parcad-occt/examples/mesh_deviation.rs` is how
"the mesh got coarser" and "the mesh got worse" were told apart.

After: that arc 252 triangles, the certified gear 1996 in 120 ms (the fit,
1916 in 116), the seeded gear pair 36428 → 5452 and 415 → 302 ms. The whole
corpus, read back from STEP and meshed both ways, lost 12.6 % of its
triangles and 11 % of its mesh time, and no part's worst sampled distance
from its surface grew. `involute-gear` holds the count. Neither the knot
scale, double knots, nor the extrusion was the cause, as was once checked.

### A sideways inset of a leaning wall is thinner than the inset

Stepping a section inward by `t` in its own plane makes a wall `t · cos φ`
thick, square to a surface leaning `φ` from vertical. The fitted lamp shade
built as outer sections minus sections stepped in by 1.6 mm measured 1.211 mm
at its thinnest in `measure_wall_thickness` (kind `wall`, not a rim artifact),
and a horizontal inset of one sloped section measured 1.387 mm. `loft(...,
{ wall })` steps by `t / cos φ` from the built outside, so its `loft_wall_mm`
is the wall square to the surface. It now steps along the outside's surface
normal rather than sideways, with the height solved so floors and rims stay
level: the sideways step needed `t / cos φ`, which refused anything within
14° of flat, and a bowl or a dome was impossible to wall.

### `BRepLib::OrientClosedSolid` can reverse a solid that was right

It classifies the point at infinity by one line along a face's normal and
trusts the transition at its farthest crossing. A walled pleated shade
(`walled-twisted-pleats`: 288 points, 21 sections, a 35° twist) came out of
the sewing facing the right way; the classifier answered IN, the solid was
reversed, and the part was all of space except the shade — while
`mass_properties` reported `volume.abs()` and every check passed. The same
script with 25 sections and a 70° twist got OUT. Nothing about the geometry
is wrong; the line through dozens of walls 1.2 mm apart on large B-spline
bands misses a crossing. The skinner states which way is out and checks the
face, so a skinned loft is never classified. Everything else that turns
surfaces into a solid is classified per shell (`facing_outward`, a point
outside the box against each shell on its own — the same kind of ray, so it
can misfire the same way), and behind all of it the mesh backstop in
`serve.rs` checks every closed mesh shell's winding against its nesting,
which a turned solid cannot pass. Built by the fitter that came after,
the same shade faces the right way even under the old classifier, and no
lighter variant of it (48 tried) flips; the case is kept for the backstop,
which turns any recurrence red.

### Uniform knots over uneven points leave spans empty

A least-squares fit on uniform knots needs every span to hold points
(Schoenberg–Whitney). A pleated section sampled at equal steps along its
base star, then pushed out and in, had chord steps from 0.76 to 3.31 mm: on
256 uniform spans its fit plateaued at 0.15 mm, and on 511 — nearly one span
per point — it was still 0.163 mm off, because the long chords had spans with
no point in them and the matrix was only nominally invertible. Knots placed
by the parameters (same points per span) fit the same section to 0.0007 mm
on 508 spans. `PeriodicFit` refuses a factorisation whose pivots span more
than twelve orders of magnitude.

That section's 0.15 mm plateau is its own: at `z = 0` near (67, 27) its
points zigzag, turning ±1.4 mm every 0.77 mm, a staircase the pleat growth
left behind. Held to 0.05 mm the outside must follow it, and a 0.8 mm wall's
inside loops there at every refinement — refused, naming the place. At
0.25 mm the fit smooths it and the wall holds.

### `Edge::fit`'s closed seam is only G1, and can loop

`AppParCurves_TangencyPoint` fixes the *direction* of the tangent at each end
of the fit, not its size: `AppParCurves_LeastSquare` solves the two end
magnitudes (`lambda1`, `lambda2`) freely along with the poles. So the closed
`{ fit }` a section resolves to meets itself with one tangent direction and
two speeds, and where the least squares wants the curve slow — the inside of a
lamp at a star tip, where the offset turns with a radius of 0.4 mm — one
magnitude goes to nearly zero and the curve cusps and loops by 0.01 mm at its
start, at every span count up to the interpolation limit. The walled loft
found it and does not use `Edge::fit`: its sections are fitted periodic
(`parcad_core::skin::PeriodicFit`), with no seam at all.

A closed `{ fit }` section in an extrude, a revolve or anywhere else no longer
does either: `section_wire` fits it as a one-section skinned loft
(`skinned::fit_closed`) — parameters corrected to follow the curve, knots
following the parameters, the fewest spans that hold, C2 through where the
points start — and measures the deviation again on the edge OCCT holds. The
six-lobed outline of `fit-six-lobes` (180 points) measured:

| tolerance | `Edge::fit` | periodic fit |
|---|---|---|
| 0.6 | 35 poles, 0.594 mm | 22 poles, 0.436 mm |
| 0.1 | 131 poles, 0.042 mm | 27 poles, 0.067 mm |
| 0.05 | 131 poles, 0.042 mm | 49 poles, 0.044 mm |
| 0.02 | refused | 57 poles, 0.017 mm |

`Edge::fit` still makes the open fits between two corners, whose ends are
the corners and have no seam. Both keep a fit to four fewer free poles than
points: at the limit the loft's fitter used to allow, one fewer, a circle
with 0.3 mm of noise "held" 0.01 mm on 122 poles for 120 points, which is
interpolation.

### One large B-spline face meshes far slower than the same surface in bands

The fitted lamp as one smooth outer face and one inner (4 faces) spent 102 s
in the loft's bounding-box tessellation at 0.01 mm; the same two surfaces cut
into a face per stretch between its 15 sections (30 faces) took 18.7 s, and
the mesh after it 1 s. `ThruSections`' single smooth face in the older lamp
took 166 s. Splitting further, in `u` as well, did not help measurably (16 to
19 s under load) on that surface's few spans; on 512 it does (below). So a skinned loft is always banded at its sections, and the
edges between bands are `dihedral: "smooth"`.

Bands cut from one `Geom_BSplineSurface` do not stay bands, though:
`ShapeUpgrade_UnifySameDomain` counts two faces on the same surface *handle*
as one domain, so the cleanup after any boolean welded them back into one
face per skin. A lamp of two ruled 41-section lofts and a cut came out with 4
faces and took 78 s (35 s of it tessellating those faces) where
`ThruSections` had taken 17.6 s with 82. Each band is now its own segment of
the surface (`Geom_BSplineSurface::CheckAndSegment`, exact knot insertion),
which unify leaves apart; a whole-surface copy per band would too, but
segments are smaller and the same lamp built in 6.3 s against 10.6 s with
copies. The segments change only where the mesher puts triangles — it splits
a face at its own knots — so the fitted-frustum case meshes in 20422
triangles instead of 14842, within the same 0.01 mm.

The mesher also ran one face at a time: the binding built
`BRepMesh_IncrementalMesh` with `isInParallel` off, and a sample of the worker
showed OCCT's thread pool idle while it meshed eighty independent bands. It is
on now (`Mesher::new`, `Shape::write_stl`); every corpus case other than the
two skinned ones meshes to the identical triangle count, volume and area, and
the corpus's summed mesh-and-build wall time fell from 47 s to 29 s.
### A part seen whole is meshed to its size

Every build used to be meshed at 0.01 mm, whatever read it. On a pleated
shade that is 2.7 million triangles and 4.9 s of a 6.7 s worker (M4 Pro;
31.7 s of 38.7 on the hosted server), for replies that read numbers off it
or draw it whole at a few hundred pixels. Who reads the mesh, and what for:

| reader | needs |
|---|---|
| the window, ParCAD web, STL and 3MF | zoomed into or printed: 0.01 mm |
| a reply's `views`, the chat viewer (`view_part`, `open_project`) | the part framed whole: no pixel moved (below) |
| `size`, `bounds`, `stands_on`, `bodies`, `voids`, `watertight`, pieces, the mass when the B-rep's is not trusted (host, `measure_brep`) | numbers, each moved by at most the deflection |
| overhang, the edge lines (`edge_curves`), tag extents (worker) | the same; tag extents are exact boxes, pruned by the mesh's |
| the three backstops: mesh closes, every face triangulated, volume within `2 · area · deflection` | closing and coverage are topological; the volume allowance scales with the deflection |
| the thickness sweep — `measure_wall_thickness`, `wall` checks, the print check | where its samples go, a hundredth of the diagonal apart (below) |
| probes, motions, fits, the build's own checks (`backend::bbox`, `walls_at`) | `Shape::mesh()`, still 0.01 mm, on the shape itself |

So the worker meshes each body at `MeshFor::deflection`. `MeshFor::Showing`,
0.01 mm, is the window's and the files': the window's routes, STL, 3MF, and an
`edit_part` whose part goes to a screen a window is watching. Everything else
an agent asks for is `MeshFor::Overview`: `evaluate_part` and `edit_part` with
or without views, the chat viewer, a STEP export and the door before one.
There a body with a free-form face is meshed at a five-thousandth of the
diagonal of its edges' box (`perceive::rough_diagonal`: ends and middles of
every edge; a box of the faces, even from control points, took 4 s on
`pleated-shade`'s 546 offset faces), between 0.01 and 0.05 mm. A body of planes,
cylinders, cones, spheres and tori keeps 0.01: it meshes in milliseconds
anyway, and coarser it only moved its size, by up to 0.029 mm on the corpus's
torus. A free-form body's size moves too where its extreme lies inside a face:
`pipe-tee`, whose blend makes it free-form, reads 0.027 mm short on a 0.027 mm
mesh and 0.010 on a shown one. So the reply says what it got in
`resolution_mm`, a `size.is` check already widens by it, and a `size.max`
check can pass a part that a shown mesh puts up to that much over.

A kept body meshed coarser than a request asks is meshed again, and `BRepMesh`
redoes only the faces it finds coarser (`BRepMesh_Deflection::IsConsistent`):
the result is the mesh a fresh worker shows, triangle for triangle
(`an_overview_mesh_follows_the_size_and_is_refined_when_shown`). The
host's build cache serves a shown mesh to every caller and an overview mesh
only to a caller that wants one
(`a_build_meshed_for_an_overview_is_meshed_again_to_be_shown`).

**Views.** Every view at 512 and 1024 px, and a z section, rendered from a
0.01 mm mesh and from coarser ones and compared pixel by pixel (contact sheets
of all seven views, the share of the sheet's pixels that moved by more than
32 of 255, and the worst 32-pixel tile looked at):

| part | ÷ 5000 (the rule) | ÷ 2000 | ÷ 1000 |
|---|---|---|---|
| walled-twisted-pleats | 0.050 mm: ≤ 0.003 %, tiles alike | 0.128: ≤ 0.014 %, dark specks on a crest at 1024 | 0.256: ≤ 0.036 %, speckle along the folds |
| twisted-planter | 0.034: ≤ 0.002 % | 0.085: ≤ 0.007 % | 0.171: ≤ 0.019 % |
| pleated-shade | 0.050: none | 0.165: ≤ 0.001 % | 0.330: ≤ 0.002 % |
| flange, bracket | identical | identical | identical |

A view rendered from the rule's mesh cannot be told from a 0.01 mm one; the
next coarser candidate can, where the renderer's crease detection fires on
facets. The chat viewer frames the part whole as a view does, and is drawn
from the same mesh; like the window it zooms without limit, and at a close
enough zoom it shows facets a 0.01 mm mesh would not.

Measured, a median of three on an M4 Pro, worker only:

| part | shown | overview |
|---|---|---|
| walled-twisted-pleats | 6.67 s, 2 724 404 triangles | 2.17 s, 420 210 at 0.05 mm (458 478 at 0.046 under the edges' box) |
| twisted-planter | 2.82 s | 2.83 s (its faces are mostly meshed at 0.01 during the build) |
| thread-m8-20-turns, bracket | 1.77 s, 0.09 s | the same: 0.01 mm either way |

`view_part` on a fresh host, before and after: the planter 344 kB of Draco
against 272 kB; `untitled2-v1` 548 kB against 342 kB and 2.5 s against 1.3 s;
the walled pleats were over the viewer's limit of the time, 300 000 triangles,
refused after 1.8 s rather than 6.8.

**What the build already meshed stays meshed.** The build meshes many shapes
at 0.01 mm for its own checks (`backend::bbox` before and after a boolean or
a fillet, `walls_at` on a thickened wall), and `BRepMesh` keeps a finer mesh
it finds. The flange and the bracket mesh to the same triangles at every
deflection asked, and `pleated-shade` drops only from 3 492 160 triangles to
3 191 288, its 13.7 s barely moved. A lighter mesh needs a shape with no mesh on
it: `MeasureCache::glance` meshes a `bare_copy` of each body, and the kept one
stays as fine as it was. `crates/parcad-occt/examples/mesh_settings.rs`
clears the mesh before each setting, so its corpus survey — `BRepMesh` alone
13.9 s at 0.01 mm against 4.1 s under the rule without the analytic
exception, 221 scripts — is the most the rule could save, not what a build
saves. No solid in it stopped closing and no face went untriangulated. On the
walled pleats the overview reply's size is 0.003 mm shorter, its bed 0.19 %
smaller and its overhang 0.267 mm² over three faces against 0.025 over one;
volume and area are the B-rep's and do not move
(`eval/cases/walled-twisted-pleats-overview.json`).

**The thickness sweep.** The print check sweeps every part an
`evaluate_part` builds, and the sweep meshed each body at 0.01 mm to place its
samples: on the walled pleats it put the 2.7 million triangles back after an
overview build and took 8.25 s, more than the build. Its samples are a
hundredth of the diagonal apart and each is evaluated on the exact surface,
so the mesh only says where they go. A free-form body above the 0.01 mm floor
is now swept on a bare copy meshed at the overview deflection
(`perceive::swept_copy`, `Shape::bare_copy`): on a copy, where the samples go
and the mesh every exact search seeds from do not depend on what the shape was
meshed at before (`a_sweep_reads_the_same_whatever_mesh_the_shape_carries`).
The three guards that assumed the planning mesh strays 0.01 mm — a sample
near a face's rim may be off it, a thin reading beside a convex edge is
retried a step in, a ball under twice the stray against a neighbouring face
is an edge — take the copy's deflection. Planned on the shape itself without
meshing it first, the searches ran unseeded and a fitted star swept ten times
slower; the copy carries its own mesh. Analytic and small bodies are swept as
before.

Over seven free-form parts, at the print check's 2000 samples and 0.8 mm:
the thinnest wall the same on six, the walled pleats 1.1831 against 1.1776
(the loft's own reading is 1.1673; both are samples), every non-edge thin spot
the same, walls under 0.8 mm the same except the feathered star's count (190
against 230; flagged either way). Readings at edges move, since they hang on
how near an edge a sample lands; the print check does not read them. The
sweep alone on the walled pleats, interleaved on a loaded machine, 8–19 s
against 50–67 s (8.25 s before on a quiet one); `evaluate_part` with a view on
a fresh host, 10.3 s before the sweep moved and 3.6–4.0 s after.

**Two readers undid it until found.** A box of the faces, even from control
points, took 4 s on `pleated-shade` just to choose its deflection: the rule
reads the edges now. And a body pair's fit read both bodies' boxes off
`Shape::mesh()`, which re-meshed an overview body at 0.01 mm for a box the
pair's reply drops: 1.07 of `untitled2-v1`'s 3.6 s. Only `check_fit`, which
reports the boxes, reads them now. Any `Shape::mesh()` on a body after an
overview is a 0.01 mm mesh paid again.

**Which backstop weakens.** Only the volume check, on a free-form body: its
allowance is `2 · area · deflection`, five times wider at 0.05 mm — on the
pleated wall 19 746 mm³ of 117 781 against 3 949 — so a closed mesh of a
fragment missing less than a sixth of that wall would pass it in an overview.
All five `coincident-*` cases it was written for are planes, cylinders,
spheres and tori, which keep 0.01 mm, and anything the window shows or a file
holds is meshed again at 0.01 and checked again.

**No faster triangulator at the same quality.** Each `IMeshTools_Parameters`
field was measured on the pleated wall from no triangulation
(`mesh_settings.rs`): Delabella 3.54 s against 3.55; `MinSize` 0.05 slower,
more triangles; `AdjustMinSize` and both interior angles unchanged; serial 7×
slower (parallel is already on). The two that run faster only make a coarser
mesh under another name: `ControlSurfaceDeflection` off, 0.44 s with 24 % of
sampled points past 0.01 mm and the volume 1.8 % short; `DeflectionInterior`
0.05, 0.69 s with 33 % past. Time follows the triangle count, about one over
the deflection on a doubly curved face, so the lever is the deflection. A
mesh stretched along the pleats, fine across the folds and coarse along them,
would need far fewer triangles for the same 0.01 mm; BRepMesh has no such
mode.

Other OpenCASCADE tools set their display deflection from the box: OCCT's
`Prs3d_Drawer` 0.4 % of the largest side, FreeCAD 0.5 % of the mean side,
ocp-vscode 0.1 % of it — 0.15 to 0.7 mm on this shade, coarser than the
÷ 1000 candidate above that already speckles. `bounds_optimal` cannot replace
the mesh's size either: on `pleated-shade-box-cut` it reads 3.97 mm past the
mesh, since `AddOptimal` bounds a trimmed face by its parameter rectangle, not
its wires.

### A kept face met a neighbour meshed finer

Found 2026-12-17 in 0.0.58. `examples/screw-top-jar.js`, its floor changed from
2 to 3 mm, was refused by the worker that had just built it, "566 of its 14808
mesh edges border one face instead of two", and built on every fresh one.

An edit keeps the faces it does not touch, and their triangles. `BRepMesh`
decides face by face whether those are fine enough, and never asks whether two
kept faces put the same points on the edge between them. The jar's outer wall
carried 126 nodes round each rim and the shoulder and floor it meets 159:
2 × 125 + 2 × 158 = 566 open edges.

The finer ones came from the overhang check. An overview meshes this jar at
0.016 mm; the check cuts it at a ceiling to price a split, and each piece keeps
the faces the cut missed as the same `TShape`s. Meshing the pieces at 0.01 mm
re-meshed the shoulder and floor on the body itself, and left the wall, which
the cut went through. At the window's 0.01 mm nothing differs, so it took an
agent's overview of a free-form body large enough to be meshed coarser.

Two changes, each with a test that fails without it:

- **Trials are cut from a `Shape::private_copy`** (`overhang.rs`), so pricing
  one writes nothing on the body
  (`an_edited_jar_is_meshed_as_a_fresh_worker_meshes_it`).
- **`parcad_mesh` compares neighbours when it is done** and, where two differ
  along an edge, meshes the shape from nothing. The trials were not the only
  way in: with them on a copy, a window drawing the jar at 0.01 mm between two
  overviews still left 283 edges open
  (`faces_kept_at_two_finenesses_are_meshed_to_meet`).

Warm edits cost what they did: the jar 84 ms and 85, plate-rack 2.13 s both,
and at worst 291 ms against 301 (`board-case`, the copy). Over 3284 meshes of
the examples and corpus the comparison took 0.14 % of the meshing and found a
gap in one part, which is refused either way.

### A fitted curve is wider than its points

A `{ fit }` section's box was taken as its points' box plus its tolerance, and
a loft was refused when the solid reached past it. But a smooth curve peaks
between its samples: the star r = 30 + 12 cos 5a sampled at 60 points reaches
y = ±39.944 at the points and ±40.201 on the curve, and every loft of it was
refused as "bulging 0.20–0.27 mm outside its sections' own extent" — shifted
pairings and the unshifted one alike — while the fit was right. The check now
compares the solid with the curves as fitted (`BSpline::extent`, closed form
on each span of a cubic; a knot is a station, since a turn exactly on one
solves to the span's end). The graph's `framing_bounds` still use points plus
tolerance, since no curve exists before the kernel runs; the reported bounds
are measured.

The same lofts logged a ruled facet sag of 2.3–2.7 mm where two sections make
the ruled loft the smooth one. `Surface::distance_near` descended only from
the nearest point of a coarse grid, and on a wall twisted seven points round
another sheet passes nearer a grid point than the sheet the point is on; it
now also descends from the point it is given (`fitted-loft-shifted-star`).

### The volume integral misreads a thickened pleat

A pleated shade thickened to 1.4 mm read 160 731 mm³ through
`Shape::signed_volume` (adaptive, `eps` 1e-7), 153 800 through the fixed-order
default, and its mesh 165 584; Gauss–Kronrod over every knot span
(`BRepGProp::VolumePropertiesGK`, spans on) converged on 165 729.6 — the
mesh's number less its chord — but took 25 s at `eps` 1e-3, still 1.8 % off,
and 538 s at 1e-7. A deeper pleat read 15 % low.

A closed form settles which number is wrong. A surface lofted through one
pleated curve at three heights is a cylinder over the curve, with no Gaussian
curvature, so a wall centred on it and closed along its normals holds exactly
t × L × h, L the curve's length (half the surface's free edge length). For 24
pleats 4 mm deep round 60 mm, 200 mm tall, 1.4 mm thick
(`a_thickened_pleat_reports_the_volume_its_closed_form_gives` in
`surfaces.rs`, the `thickened-pleat-cylinder` case):

| reading | mm³ | off |
|---|---|---|
| t × L × h | 155 888.9 | — |
| Gauss–Kronrod span by span, `eps` 1e-4 | 155 896.8 | +0.005 % |
| the mesh at 0.01 mm (what the part reports) | 155 981.4 | +0.06 %, inside its chord bound |
| `signed_volume`, adaptive whole-face | 556 182.5 | +257 % |
| `BRepGProp::VolumeProperties`, fixed order | −170 703 | wrong sign |

So the whole-face integral cannot arbitrate a mesh on these walls, and the
mesh backstop, which compares the two, refused good shades. It now asks,
before refusing, the question the volume stands in for: does every face's
triangulation cover the face? In each face's parameter plane the triangles'
area must equal the area the face's own mesh boundary — the polygon every
edge was discretised into — encloses, to rounding (`Shape::uncovered_faces`);
a mesh of part of a face falls short. The nodes of a triangulation lie on
their surface, so a mesh that covers every face bounds the solid to within
its chord, and on these walls the part's reported volume is the mesh's,
never the integral's (see "A part's volume is the B-rep's, except on derived
surfaces" below). Only when some face fails does the old verdict stand. Anything
else that needs a B-spline solid's volume integrates span by span
(`Shape::volume_by_spans`); `stitchSurfaces` does.

### A part's volume is the B-rep's, except on derived surfaces

A reply reported the mesh's volume, area and centroid, which sit a chord's sag
inside every curved face: sixteen beads read 2148.23 mm³ against an exact
2152.326, 0.19 % short, and a 1 mm tube 0.53 %. They are now `BRepGProp`'s,
integrated adaptively over the exact surfaces (`Shape::volume_properties`, to
1e-7; `Shape::surface_properties`, to 1e-5), on every body whose faces all lie
on a plane, cylinder, cone, sphere, torus or B-spline surface, and whose
integral agrees with its mesh to the backstop's allowance.

The line was drawn by measuring, not assumed (`examples/volume_survey.rs`,
169 corpus and seed parts that build). On the 162 parts with no other kind of
face the integral and the mesh differ by a median 0.009 % and at most 0.54 %,
always in the direction a chord errs, and every case with a closed form now
records that closed form to its printed digits — the torus, the cone, the
parabola's 400.000, the 848.230016 of a spline pipe. The seven parts with a
face on an offset, an extrusion or revolution of a curve, or a Bezier patch
(`Shape::has_derived_surfaces`) are where the integral fails: the thickened
pleat 72 % low, the pleated shade 18.7 % high, a pleated cut 4.6 % low, while
four others agree. Those keep the mesh's figures, and the reply says so in
`volume_note`. Area follows the same line: the face listing's areas use the
fixed-order rule and read a spline hook's wall 5.8 % off, so the part's area is
the adaptive integral's, which read 1194.3795 mm² for a helix whose tube
formula gives 1194.380.

What it costs: the volume integral was already paid by the mesh backstop. The
area integral adds 4–100 ms to the mesh phase of an ordinary part, and 0.76 s
to `fitted-ring`, whose 187-pole inset wall the volume integral already takes
0.78 s over; below 1e-3 the bound changes nothing in that time, and at 1e-3
OCCT appears to fall back to the fixed-order rule.

### A skinned surface in whole bands meshes in minutes and unifies in seconds per face

A shade skinned on 512 knot spans, cut only at its sections, took 470 s to
mesh at 0.01 mm; in pieces of 32 spans along u, 91 s under load, and 23 s with
the mesher's faces on every core (`BRepMesh_IncrementalMesh`'s parallel flag,
which meshes the same triangles). The pieces must be *segments* of the
surface, not faces trimmed from one: `ShapeUpgrade_UnifySameDomain` asks
`GeomLib_IsPlanarSurface` of every neighbouring pair, which samples the face's
whole underlying surface — `8 + 3 × intervals` points each way — and an offset
of a 512-span surface is that for every one of 672 faces: 43 s of a boolean
that changed nothing, 0.5 s once each face had its own segment. The same
unify welds faces that *share* one surface back into one face.

### A thickened fold meshed open

A deeply pleated shade skinned on 1024 spans, its fold tips rounded to 1.5 mm
and thickened 1.4 mm, built, measured 1.4 mm everywhere and passed the
kernel's checker, and its mesh had 2094 open edges among 18.6 million. The
tips were rounded on the script's *points*; the curve fitted through them
turns tighter between points than the points do. On a closed form — 24
pleats round 60 mm, the fitted curve's tightest turn found by dense sampling
— 6 mm pleats turn at 0.740 mm (0.857 mm on the function sampled), so half of
a 1.4 mm wall leaves the inside skin turning at 0.04 mm. Its surface moves at
5 % of the speed of the surface it was offset from, and `BRepMesh` left holes
inside five of its faces, 0.4 to 5 % of each face's parameter area (19 %
with a finer angular deflection). Measured by pleat depth:

| pleats | tightest turn | offset × curvature | mesh |
|---|---|---|---|
| 5 mm | 0.912 mm | 0.77 | closed |
| 5.5 mm | 0.821 mm | 0.85 | closed |
| 5.8 mm | 0.770 mm | 0.91 | open in two faces |
| 6 mm | 0.740 mm | 0.95 | open in five faces |

Two faults let it through. `thicken`'s fold check sampled a 6 × 6 grid over
each face, and a face of 32 knot spans hides every pleat tip between those
points; and it refused only past 0.98. It now searches each face from four
points in every continuous stretch of its surface each way, climbs the
extremes to 1e-9 of the face's parameters (`Shape::bend_extremes`), and
refuses past 0.88, naming the radius, where it is, and the rounding that
would pass.

### `thicken` measures its wall on the part's own mesh

Reading the wall at 9360 points of a pleated shade by `Extrema_ExtPS` — a
sample grid rebuilt per point on each nearby offset B-spline face — took
12.5 s native and 18 s under WebAssembly, three quarters of the build. The
thickened solid is now meshed first, with the same `Mesher` the part's report
uses, so `NearestBoundary` seeds its Newton steps from triangles; and every
face the later cut leaves alone keeps that triangulation, which the final
`BRepMesh_IncrementalMesh` reuses rather than repeats. The readings are the
same exact distances (1.40000 to 1.40000 mm). What is left is the mesher
itself: 546 offset faces at 0.01 mm are about 28 s single-threaded in a tab
(3 s on every native core), and no parameter that keeps the deflection
bound makes that smaller.

Bounding them was the other half: `AddOptimal` on an offset face runs a
particle-swarm search per coordinate, 4.3 s for a shade's tag extent. Only the
faces whose enclosing box reaches past what the tag's mesh nodes already
reach are optimised now, which gives the identical box (checked bit for bit
on the corpus's tagged parts) from a few dozen faces.

### A thickened surface's rim leans

`thicken` closes the wall at a free edge with a face along the surface's
normals there, so the rim of a shade whose wall leans is not flat: a flared
shade stood 0.155 mm below its lowest section on a line, and `stands_on` read
0 mm². A print bed needs the flat ring, which is a cut: a slab off each end,
`shade.thicken(t).cut(slab.at(0, 0, rim - 10), ...)`.

### `clearance` is a word a lamp script reaches for

It is the fastener table's function, so `const clearance = wall + 0.8` does
not parse. Every export is a reserved word; name a local for what it is,
`closest`. Since 2026-09-18 the refusal names the word — the engine's own
said `Cannot declare a const variable twice`, or under QuickJS `invalid
redefinition of parameter name`, and a coin-holder session read that as a
mystery — proved by compiling the script without each name
(`__parcadShadowedBuiltins` in `dsl.ts`, docs/DSL_GAPS.md §7).

### A press fit is drawn 0.1 mm a side whatever its size

Models draw a pin pressed into a printed hole by one absolute rule, 0.05 to
0.1 mm a side, so a Ø5 dowel in a Ø4.8 bore stretches the bore's edge 4 %
(δ/r), past what most filaments take once, while a bearing seat at the
same 0.1 mm stretches under 1 %. A printer also makes holes smaller than
drawn, by 0.12 to 0.5 mm on desktop machines, which only the user's own
printer can say. `press_fit` in the verdicts says this for a closed bore
in a printed body past 1.65 % (the lowest strain any datasheet read
allows): ask the user how much smaller their holes print and which
filament it is, with the datasheet's strain and its URL, and write them as
`brief: { holesPrintSmallerByMm, material: { name, strainAtYieldPct, source
} }`; or offer a slit from the bore to the edge (no ring, nothing to
stretch), a looser bore, or a coupon of three bores. `fitsTestPrinted:
true` is the user's word that a print settled it. Never invent the
strain: the note quotes it as stated, with its source.

### A brief can size holes it comes after

The hole helpers return numbers (`clearance("M3") / 2` is a radius the script
goes on to use), so a hole's size is fixed the moment its helper runs. In a
project of several files the brief cannot come first: part.js's imports run
every module before part.js's first line, and a module sizes its holes at its
top. So a `brief: { holeFits }` that would size a hole already asked for another
way stops the script there (`HolesSizedEarly`), and `__parcadRunPart`, which
every runner wraps its run and build in (`engine.ts`, `script.rs`,
`tools/run.ts`), runs it again with that brief known from the first line. Only
the constants above the brief have run by then: on a large assembly of some
2,400 nodes the second run adds 16 ms to 276. A brief that reads a hole's size,
and so changes again, is refused by name. An imported part's own late brief runs
that import again the same way.

### Two bodies with one volume, one size and one centroid

Four holes turned 5° on their circle, or two dimples moved apart alike, leave a
body's size, volume, area, centroid and every count as they were, so a
comparison of totals answers "nothing changed". `against: "saved"` pairs every
face with one of the same kind, area, place, direction and radius within
0.001 mm, and every edge by its length and middle (`variants.rs` in
`parcad-evaluation`). An axis may be named from either end, a plane's normal may
not. A body that fails is tried as a rigid move before it is called reshaped.

### A function default is called, so one meant as the value is not there

`partParams({ label: (i) => "row " + i })` handed a part its function until
variants came. Now a default that is a function works a parameter out from the
others, `(q) => q.width > 70 ? 4 : 2`, and is called with all of them. For a
parameter that takes a function, write `null` and use your own when it is null:
`const label = p.label ?? ((i) => "row " + i)`. Each way of getting it wrong is
refused by the parameter's name: a function that takes its argument for one
value, one that returns a function, and an importer that passes a function where
the default works the value out.

### A part saved in one variant was checked in one

Until `variants`, a part's forms were constants edited by hand, and the checks
and the door read whichever was saved. The narrow form of
`eval/scripts/board-box.js` fails a check the part passes as it opens
(`variant-narrow-fails`), and nothing said so.

### A number does not say which call returned it

`clearance("M2")` and `holeDiameter("M3", "self-tap")` are both 2.4, and so may
be a literal peg hole beside them, so the reply's `holes` cannot tell by size
which hole a cylinder is. The sandbox runs the script once more with each
helper's number carrying a signature of its own, one to two millionths of a
millimetre, reads the signatures off the radii the script ends up with, and
throws that run away before it builds (`tracedPrimitives` in `dsl.ts`). What the
script adds to a number by hand keeps its name that way, and a literal has none.
The graph is always the real run's. It is run only for the reply, only when a
number helper was used, and never when the script has spent a third of what it
may (`room_to_run_again`); it takes 74 ms on the assembly above, whose build
takes 16 s. Where it could not run, or the script did something else on a signed
number, equal sizes are reported as "M2 normal or M3 self-tap".

### What a brief says of holes is not in the graph

`holeFits` and `drawHolesLarger` are spent in the script: the graph carries the
diameters they came to, and `stamped` leaves both keys out of it. The holes the
helpers sized go to the host beside the graph, as `note()`s do. So a part that
sizes its holes needs no newer host, and every script in the corpus builds the
graph it built before the helpers learnt to size. `holesPrintSmallerByMm` alone
draws nothing larger: up to 0.0.56 only the press-fit verdict read it, so a
saved part may state it and add it by hand, and would have grown on upgrade.
`drawHolesLarger: true` is the author saying so, and the reply names it when the
number is stated and the holes are not drawn by it.

### A slicer's hole compensation opens a hole by twice its setting

Cura's Hole Horizontal Expansion and Orca's and Bambu Studio's X-Y hole
compensation offset each hole's outline by the value, so the diameter moves
by twice it (Bambu's wiki says so; Cura's and Orca's code offsets the
polygon). Bambu's applies only to closed paths, so a hole lying on its side,
whose layers are open there, is not compensated; PrusaSlicer has only XY size
compensation, which moves the outside too. A coupon printed through the
user's profile measures printer and slicer together, which is what
`holeFits` should hold. The risk is a later change of the slicer setting:
then the brief's numbers no longer hold, and ParCAD cannot see it. The
`holes_note` says so beside calibrated holes: print `holeCoupon()` again
rather than add the two.

### An engraved glyph costs the kernel tens of milliseconds

Text is the font's quadratic outlines built exactly, a few faces a glyph,
and each is cut and then measured like any face. 48 labels of a few glyphs
each took 34 s through evaluate_part, against 0.2 s for the 42 holes they
labelled. `holeCoupon` engraves one number per column, shared by the
upright and the side trial, and one name per hole: about 40 glyphs a hole.
A part that labels many features engraves fewer, larger words.

### `offset_surface` lies

It returns valid-looking wrong answers rather than failing:

- On a union it silently **drops bodies** — a 44×24×34 part came back 20×20×34.
  `clean()` does not help.
- `offset_surface(+3)` can return an **inside-out** solid; the next offset then
  runs backwards (74×49×32 instead of 66×41×24).
- On **any body with a fillet on it** it returns that inside-out solid every
  time: right size, right shape, every face pointing in, and a later cut or
  union reads it as all of space minus the part — `box(50,30,20).edges("|Z")
  .fillet(5).offset(1)` cut *nothing* out of a block until this was caught.
  The bounding box cannot see it. `Shape::signed_volume` (`BRepGProp`) can:
  it comes back negative, and `facing_outward` in `backend.rs` finds and
  turns it (docs/VALIDITY_CHECKS.md); `ShapeFix` does not. Feed the builder the
  solid, not the compound a treatment wraps it in — `single_solid()` first —
  or the offset of a compound is a compound and the reorientation passes it
  through untouched.

This is why every offset carries a bounding-box post-condition *and* a sign
check. Don't remove either.

### A filleted box is a `Compound`, not a `Solid`

`BRepFilletAPI_MakeFillet` returns a compound holding one solid. A subsequent
boolean against it **succeeds and produces nothing** — the error surfaces much
later as "the result has no faces". Unwrap with `Shape::single_solid()`.

### `Rotate` and `Scale` don't commute with translation accumulation

`backend.rs` peels translations off children to accumulate offsets. Rotation and
scale must therefore build their child **at the origin** and translate
afterwards.

### The reported tolerance is not the one you asked for

`Request::deflection` is **advisory**. The vendored bindings hard-code 0.01 mm in
`Mesher::new`. `Success::deflection_mm` reports what the mesher *actually* used —
report that, never the request. (We once claimed 0.050 mm quality while meshing
at 0.010.)

### A blended union of face-touching solids is refused — it used to kill the kernel

Two solids that meet *exactly* on a plane — a hub standing on a flange face, a
gusset landing on a plate — cannot be blended at any radius: the seam has no
corner for a fillet to roll along, and OCCT raises instead of building. That
raise used to escape the bridge and take the worker with it (`SIGABRT`, blamed on
the radius); the fillet boundary now catches it, and the refusal names the
tangency, the overlap workaround, and — probed, not guessed — that no smaller
radius built either. Overlap the solids: bury the hub a few millimetres into the
plate, or blend two solids and union the third on unblended.
`examples/flange.js` and `examples/motor-mount.js` carry the workaround with a
comment; docs/DSL_GAPS.md §4 has the full table of shapes that trigger it.
`eval/cases/refuse-tangent-blend-union.json` pins the refusal, keyed on the
sentence our tangency detection writes, so it also goes red if an OCCT upgrade
rewords the raise that detection reads.

### A boss that pokes out of the far face gives the blend a second seam

A boss placed on the plate's *underside* plane rather than its top passes through
and stands out of the far face by exactly the depth it was meant to be buried:
the union then has two seams, the intended one on top and one round a stub
underneath, and a fillet cannot reach further along the stub than the stub goes.
That is the real ceiling behind a table this entry once carried — 1.88 mm on a
2 mm stub, 3.88 mm on 4 mm — and it reads convincingly as "the blend must be
smaller than the overlap". It is not: with the boss ending *inside* the plate
there is one seam and the radius does not depend on the depth at all, a Ø12 cone
buried 0.5, 1 or 2 mm into a 6 mm plate taking a 4 mm blend every time.

The tell was the bounding box: the part measured 45.08 mm tall and its lowest z
was −5.5, and nobody read the low end because the height matched a plausible sum
— read both ends. And a refusal that names a radius on a seam you did not intend
is telling you about the seam, not the radius. `examples/plate-stand.js` carried
the stubs for one commit; its pegs are now on the top face and buried 3 mm.

### A blend that ends on a face it is tangent to — fixed, and worth knowing anyway

The sibling of the case above, and the origin of a vendored kernel patch. A boss
standing on a plate exactly as wide as itself puts the blend's end against a face
it touches without crossing; stock OpenCASCADE returns `IsDone() == true` and a
solid that will not close. Found rebuilding a Fusion 360 part
(`reference/retainer.js`, gitignored with the export it was measured against):
**22 open edges**, and it looked right in the viewport, exported and measured.

**The trigger is tangency, not the curved seam and not the run-off.** Sweeping
the clearance between a boss and the plate's side walls, on a 20 mm version of
the same shape — every row measured, `blend: 2` throughout, current kernel:

| clearance | result |
|---|---|
| 0 (tangent) | valid, watertight — **fixed** by `vendor/occt-sys/patches/0001-tangent-pinch-corner.patch` |
| 1e-9, 1e-7 | valid, watertight — same fix (the union still builds the tangency vertex here) |
| 3.8e-5 .. 1e-4 | valid, watertight — always was |
| 3e-4 .. 2e-3 | refused, naming a measured fallback (0.25 mm builds at 3e-4, 1.82 mm at 2e-3); a caught SIGABRT before the boundary learned to catch |
| 3e-3 .. 1.999 | valid, watertight — the fillet runs 1.5 mm off the plate and is trimmed |
| 2.0 (= the radius) | invalid, refused by the validity gate (unchanged) |
| 2.001 and up | valid, watertight |

The fillet's width at angle θ is bounded by the plate's side plane, at radial
distance `R/|cos θ|` from the boss axis; at the tangency that equals `R` exactly,
so the strip pinches to zero width. It still has a valid topology — the toroidal
face trimmed by the wall plane, ending at an ordinary vertex where the trim curve
meets the inner contact circle at a finite angle. OCCT's own walking already
computed those points, then its generic corner code threw them away and filled
the corner with a GeomPlate patch; the patch replaces that corner treatment for
this configuration and nothing else. On the 20 mm shape the blend now adds
47.50 mm³ of fillet against the 5.17 the broken cap added, inside an exact
20 × 40 × 30 box, and the full retainer measures 143829.66 mm³ against the
reference B-rep's 143825.6.

**Open edges alone are not a success criterion.** At radius >= 3 this operation
once destroyed 23% of the retainer's volume *while reducing* the open-edge count.
Check volume too — that is why `check_blend` pairs containment with
`BRepCheck_Analyzer`, and why the worker refuses any welded mesh with an open
edge as a backstop that does not depend on knowing the cause. The face-touching
family above is a different defect, still refused rather than fixed
(docs/DSL_GAPS.md §4). `eval/cases/tangent-blend.json` and
`eval/cases/tangent-blend-retainer.json` hold the fix down;
`eval/cases/blend-runs-off-the-edge.json` remains the control proving overrun was
never the problem.


### A fillet that ends exactly on a hole's rim — fixed in the kernel

A 40 × 30 × 5 base, a 3 mm fin across it, a Ø5 through hole at x = 6 and a
2 mm fillet on the fin's root: the fillet's trim line on the floor (x = 3.5)
touches the hole's rim at one point. Found by @FuruRok comparing OCCT with
NVIDIA's usd-brep (2026-10-13). The part is well defined — a point contact
removes nothing, so its volume is the hole-clear part's, 7303.330 mm³ — and
stock OCCT 8.0.1 builds it `IsDone()`. What it hands back is a floor face
whose outer wire touches its inner wire with no vertex there, which
`BRepCheck_Analyzer` rejects (`IntersectingWires`) and ParCAD's
self-intersection check reported as an edge meeting an edge. Every curve in
it is right; only the topology does not say the two boundaries meet.

**The fix is a vertex, and it belongs to the fillet builder.** ChFi3d is
its own filler for the TopOpeBRep data structure: it writes the contact
curves, their ends, and the points where they land on the face's edges, but
never asked where a curve touches an edge along its length.
`vendor/occt-sys/patches/0007-fillet-touch-on-a-face-edge.patch` adds that
question to `ChFi3d_FilDS`, with the test `BRepCheck_Face` itself runs
(pcurves intersected in the face's parameter space), and writes a touch as
one point with a leaving and an entering interference on the curve and on
the edge; the builder then cuts both there and the face's boundary passes
through the vertex. Two builder rules had to follow, each measured on the
way: a pave pair of one vertex at one parameter is a pass-through, not a
closed-edge cut (it rotated the rim to start at the touch and dropped the
half past the seam vertex: 7297.122 mm³, a shell that would not close), and
a face in the data structure is rebuilt when an edge of it carries geometry
(the hole's cylinder kept the whole rim while the floor had its pieces:
three free edges). A crossing is left alone: the 0.5 mm overlap trims
itself as it always did. What the kernel does once the foot runs *into* the
hole is the next entry.

The session that landed it first wrote the same vertex in after the build,
in the treatment history. That mended ParCAD's result and nothing else, and
recomputed an intersection the filler had in hand; it was taken out once
the kernel did the work.

**The STEP export carries the touch as two vertices on purpose.** OCCT's
writer runs `SplitCommonVertex` before `DirectFaces` (`ToSTEP.exec.op`),
because the STEP schema does not let a face's bounds share a vertex; its
reader's `FixShape` heals it on the way back.

Held by `eval/cases/fillet-ends-on-a-hole-rim.json`, with
`fillet-overlaps-a-hole` (the hole 0.5 mm into the fillet's foot) and
`fillet-clear-of-a-hole` (the volume the touching part must match) as its
controls, by `chamfer-ends-on-a-hole-rim` for the chamfer builder, which
writes the same data structure, and by
`a_fillet_ending_on_a_hole_rim_builds_valid_with_the_touch_as_a_vertex` in
`backend.rs`. The standalone harness that found the two builder rules —
the three patched sources compiled against the prebuilt static libraries,
shadowing the archive members, a two-second cycle instead of an OCCT
rebuild — is the way to iterate on any kernel patch.

### A foot that touches the plate's own edge — fixed in the kernel

A 60 × 60 × 10 plate, a Ø18 post at x = 17 and a 4 mm fillet at its root: the
foot, a circle of radius 13, touches the plate's side at (30, 0, 10). Refused
as "its surface runs into itself" until 2026-12-16, with the chamfer, the
blended union and the same part on a round plate, though patch 0007 had fixed
the touch on a hole's rim. The solid really was faulty and the refusal right:
the volume was the closed form's, 42575.168 mm³, but `BRepCheck` rejected a
face. **0007 was claimed for "an edge of the face" and measured on one part**;
its successor,
`vendor/occt-sys/patches/0014-fillet-foot-touches-an-edge-anywhere.patch`, is
claimed for what this table holds and no more:

| the foot meets | 0.01 mm short | exactly | 0.01 mm past |
|---|---|---|---|
| a straight side, or several; a round plate's rim | builds | builds | builds |
| a corner of the plate | builds | builds | builds |
| a hole's rim, a pocket's edge, the pocket's corners in the same fillet | builds | builds | builds |
| another foot at a point, round or straight | builds | builds | refused |
| a face's edge, or another straight foot, all along it | builds | refused | refused |

**Past an edge the kernel's fillet is not what a rolling ball leaves.** In each
plane through the post's axis it draws the fillet's arc, tangent to the post and
ending on the edge (the rest-line blend). With the foot on a corner of the plate
that gives 42504.606 mm³; a 4 mm ball kept out of the solid leaves 42505.915,
1.31 mm³ more. Stock OpenCASCADE already drew it this way past a side, and the
patch keeps it. Past another foot there is nothing to rest on. What was wrong,
by contact:

- **An edge.** 0007 skipped a touch at the point where the foot's circle starts
  and closes, at a vertex the plate has already, and between two circles, which
  the intersector reports as a short shared segment. The builder drew a piece
  of a cut circle in the wrong place on the fillet, 26 mm off: it moved the
  pcurve by the part of a turn the piece starts at. And the plate's top came
  out as one wire tangent to itself, or as one face over two regions where the
  foot touches twice. `BRepCheck` walks such a wire one way or the other by
  rounding: the same part passed at some angles and failed at others. **A
  kernel fix tried only square to the axes proves little; turn the part by
  arbitrary angles.**
- **A corner.** The fillet rests on one side, passes the corner and rests on the
  next. The walk gave up there, two parameters were read from the wrong place
  where the edge and the face end together, and a foot that starts on the
  corner cut an edge twice.
- **Three sides or more, the foot starting between two of them.** The kernel
  sorts the pieces of a closed foot and dropped one of them.
- **Another foot.** `ChFi3d_StripeEdgeInter` refused any two feet that meet.
  Two that only touch now share a vertex there.
- **A round plate's rim, in the mesh.** The solid was right and 14 of 400 random
  parts were still refused, their mesh 3 to 35 edges open. Two circles that touch
  part so slowly that the rim's chord passed on the wrong side of the foot's
  first node, at 0.8 to 2.2°, and the mesher's check for crossing boundaries
  skips any crossing under 5°: all 14 had such a crossing and none of the other
  386. `0015-separate-the-chords-of-curves-that-run-close.patch` gives the chord
  one more point there. **A valid solid of the right volume can still fail to
  mesh, so a kernel test has to mesh too.**
- **A contact is a distance in millimetres.** The search compared curves in the
  face's own parameters, which along a cylinder are radians: on a drum of radius
  1000 a hole's rim 5e-5 mm clear of a rib's foot was joined to it. It is now
  measured on the surface.

Still refused: the last two rows; a chamfer whose foot runs past the plate's
edge or over its corner; a foot touching the rim of a round plate less than
about 0.9 mm larger in radius than the foot (docs/NEXT.md, "A fillet touching
the rim of a plate hardly larger than its foot"); some parts between 1e-11 and
1e-5 mm off a contact; and, at some radii, two feet that touch on a curved face,
where a foot is a fitted curve known to about 5e-5 mm. Why a used-up face is
another problem is in docs/NEXT.md, "A fillet that uses its face up exactly".
The table is
`a_foot_meeting_an_edge_a_corner_or_another_foot_builds_or_is_refused_as_documented`
in `backend.rs`, each part meshed, volumes against closed forms and an integral
of the section above; the cases `*-touches-*` hold one part of each kind through
the whole path.

### A fillet that runs over a hole is built before the cut, and the cut made again

Sweeping the radius on the hole-rim part above, once the touch built: from
2 to 4.5 mm OpenCASCADE builds something, from 4.6 to 7 mm it reports not
done (`ChFiDS_TwistedSurface`, then a faulty vertex at the far rim), and from
7.1 mm it returns `IsDone()` with the hole's rim left dangling in the
cylinder's face — one free edge, `BRepCheck_NotClosed`. Stock 8.0.1 and the
patched kernel behave identically. The cause is a definition, not a bug:
ChFi3d treats the rim as an *obstacle edge* and, between the two points where
the foot crosses it, rolls the ball along the rim (its surface/rest-line
blend, "bypass of obstacle" in `ChFi3d_Builder_6.cxx`). That bridges the
hole. It works only while the contact stays on the near half of the rim,
folds once the foot passes the hole's centre, has no corner case for the
tangency at the far rim, and is never triggered when the foot clears the
hole, so the cylinder is then never cut up through the new material. And
where it works it is a different solid from what anyone means by a hole:
7366.770 mm³ at 3 mm against 7367.599 for the hole through the fillet.

**The kernel cannot know the edge is a hole; the graph can.** A fillet or
chamfer whose stripe runs over a cut made before it means "the treatment as
if the cut were not there, then the cut through it" — the only reading with
one meaning at every radius, and what every mainstream CAD builds. So
`treat_before_cuts` in `backend.rs` builds the treatment on the solid before
the chain of plain cuts under it and makes those cuts again through the
result, exactly, and the reply's treatment lists them as `reordered_before_cuts`
(renamed from `before_cuts` after Haiku read `before_cuts: [7]` backwards).
Measured: every radius from 1 to 8 mm builds valid with the same 13 faces
(7570.740 at 5, 7870.907 at 7, 8057.336 at 8, the harness's fillet-then-cut
numbers to the micron), the chamfer the same, and the tray whose bottom
chamfer ran through its walls into the pocket — refused since the
self-intersection gate landed — now builds as a tray with its corners cut
open, 9423.01 mm³. It is taken only on evidence: the selector must name the
same edges on the solid before the cuts as after them, piece by piece
(`EDGE_MATCH_MM`), so edges a cut created are never treated before it, and a
tool of those cuts must come within the treatment's reach of a selected
edge (`treatment_reach`, the rolling ball's centre distance plus its radius,
a bound and not an estimate); otherwise the treatment runs where it was
written. A blended cut ends the chain: its blend runs on the seam the cut
makes. Held by `fillet-over-a-hole-centre`, `fillet-past-a-hole`,
`chamfer-over-a-hole` and `chamfer-through-a-tray-wall`, with
`fillet-overlaps-a-hole` re-recorded for the hole through the fillet, and
by `a_chamfer_through_the_wall_behind_it_is_built_before_the_pocket`; the
kernel's own self-crossing chamfer stays refused in
`a_chamfer_through_the_wall_behind_it_is_refused_with_a_size_that_builds`,
which puts the cut tray to the kernel directly.

### A chamfer with unequal legs is measured, because a chain takes its first edge's legs

`.chamfer(1.2, { face: "-z", other: 0.4 })` is `BRepFilletAPI_MakeChamfer`'s
own `Add(Dis1, Dis2, E, F)`: `Dis1` on face `F`. `Add` grows a contour from
`E` along every edge that meets it without a corner, and a later `Add` for an
edge that contour already holds is skipped without a word
(`if (!Contains(E) && myEFMap.Contains(E))` in `ChFi3d_ChBuilder::Add`). So
along a chain the first edge handed over decides which side the first
distance lies on, and an edge whose named face is on the other side of the
chain would come out with its legs traded, a valid solid of nearly the right
volume: on the corpus plate the traded bevel differs by 0.40 mm³ in 11,754.

So the legs are read off the result before the part is returned
(`ChamferSides::measured` in `backend.rs`): for each treated edge, the least
distance from the edge to the rail its bevel shares with what each of its two
faces became, and for `angle` the turn between the bevel and the first face.
A leg more than a micron off, or an angle more than 0.01° off, is refused
with both numbers, and the probes below a failed size are held to the same.
The least distance and not the rail's ends, because past a reflex corner of
the outline a rail runs on beyond the end of its edge.

Two things found building it. The faces a history hands back (`Generated`,
`Modified`) do not carry the side the solid wears them on: the first reading
of a 30° bevel was 150°, until the normals were taken on the result's own
faces, found by identity. And an edge names its face the way a selector's
`adjacentTo` does, by the outward normal at the edge's start, or by tag;
exactly one of the two faces must match, and `refuse-chamfer-face-on-no-edge`
holds the refusal that says which selector keeps the edges that qualify.

### `ThruSections` quietly untwisted a loft — `CheckCompatibility` re-origins wires

A ruled loft between a square and the same square listed a quarter turn on should
twist 90° over its length — that pairing is the wall definition. With
`CheckCompatibility(true)` (which the vendored wrapper used to set, following
upstream), the builder re-origins the section wires to *minimise* twist first,
and the same two sections came back as a straight prism: right height, right
sections, 3000 mm³ instead of 2000, no error anywhere. Found recreating
UnTriangle v3, whose whole geometry is that twist.

`Solid::loft_sections` now passes `CheckCompatibility(false)` — the authored
vertex order *is* the pairing — and `validate_loft` requires every section to
carry the same point count, because with the compatibility pass off OCCT no
longer invents a correspondence for mismatched wires.
`eval/cases/twisted-loft.json` holds the volume against the closed form (⅔·a²·L:
the twisted bar is two thirds of its prism), the tripwire for this pass ever
being turned back on.

### `adjacentTo: { faceNormal }` also matches a hole's own wall

A rim edge borders two faces: the flat face it sits in, and the cylindrical wall
of the hole. The wall answers to axis-aligned normals, so both end rims of a bore
drilled along X match `adjacentTo: { faceNormal: "+z" }`. On a part with
cross-drillings — `examples/manifold-block.js` — the "opens onto the top face"
query silently picked up two extra rims. Use `at: { z: "max" }` there; the
face-normal form is fine when every hole is drilled along one axis.

### A name on a face ends at `clean()`, and a moved copy is not the face it copies

Two ways face provenance died before it worked, both measured on the V holder:

- **The boolean's history stops at the boolean.** `unified()` runs
  `ShapeUpgrade_UnifySameDomain` afterwards, and the coplanar faces it merges —
  a cup's side face with the fan's — are new faces the boolean never saw. The
  cup's outer corner had no tagged face and `{ on: "cup" }` missed it. The fix
  is `Shape::into_unified`, which keeps the unify pass's own
  `BRepTools_History`, and `unified_tracked` in `backend.rs`, which follows
  every name through it.
- **`Modified(S)` answers only for the sub-shape it was given.** Carrying a
  tracked face through a rotation by transforming it separately produces an
  exactly placed *copy*; the next boolean reports it neither modified nor
  deleted, the copy survives with its old boundary, and after the union it
  matches nothing. `through_transform` therefore trades each moved copy for
  the transformed shape's own face or edge with the same geometry before any
  later operation asks. The mirrored cup is what found this: the unmirrored
  one kept its name and the mirrored one lost it at the same union.

### A tag's face list doubled at every boolean layer *(fixed 2026-11-05)*

The planter saucer — a dish fused with 37 revolved bumps — built in 1.3 s
untagged and never finished with `.tag("saucer")` on the union. Nothing in
the boolean: a `sample` of the worker put all of it in `EdgeLineage`'s
`modified_face` loops, allocating and freeing face handles. The lineage kept
each name's faces as a `Vec`, and two entries can be asked about one face:
when a fuse splits a face on the same domain (the dish's bottom plane and a
bump's coplanar bottom disk), OCCT's `Modified` returns *both* pieces, and the
unify pass after it merges the pieces back into one face. One face, two
entries; the tag then appends every result face on top. At the next boolean
each entry is asked about again, so the list doubled per step — 2^37 for the
saucer, bumps fused one at a time as they were then. A plate with n posts
stacked at one spot, every post its own boolean layer, measured the law at
HEAD: 17 / 97 / 1479 / 5028 / 20652 ms tagged for n = 8 / 16 / 20 / 22 / 24
against ~40 ms untagged. `boolean_in_layers` had hidden the saucer by fusing
non-overlapping tools in one layer; it never hid overlapping ones.

A tag names a *set*. `EdgeLineage::unique` now keeps each name's faces and
edges once each, by sub-shape identity (`Identity`, `IsSame` — the same
`TShape` at the same location — in the vendored crate), after every history
it is carried through and after every tag written; `boolean_in_layers`' seam
edges the same. Nothing a reader asked changed: `face_tags`, the extents, and
`equivalent_sources` already wrote each tag once per face, so a duplicated
entry meant one face everywhere. The corpus's tag extents and face counts are
unchanged; `eval/cases/tagged-stack.json` holds the 26-post stack under the
20 s budget it used to miss by a factor of four. Not `tag_extents`, the first
suspect: `AddOptimal` over all 44 saucer faces is 16 ms.

### Which node made a face is not a tag per node

Every evaluation reports `made_by` for each face: the node that made it and
every op above it (docs/ARCHITECTURE.md, "Which nodes made a face"). The
first way tried was the lineage that already existed, a synthetic tag on
every node, read back off `FaceSummary::tags`. Measured 2026-11-15 on a
165-node part, release worker:

| | build |
|---|---|
| nothing reported | 14.7 s |
| a tag on every node | 144.8 s |
| `FaceMakers`, one record per shape | 1.5 ms more |

A tag costs every boolean its own pass: `through_boolean_all` asks the
history about each tag's faces, and `cut_collisions` intersects every tagged
solid with what a cut removed. The record that replaced it is asked about
each face once per op, whatever the number of nodes. The 1.5 ms is timed
inside the build, around the record's own code; by the clock the two builds
cannot be told apart (15.0 against 15.3 s, the median of three cold runs
each on a quiet machine), and the STL is the same file byte for byte.

**An intersection kept no history at all**, which is what that run found.
It went through `AdHocShape::intersect`, which returns a shape and nothing
more, so every name under an intersection ended there and every face came
back made by the intersection. The faces lost had been turned twice first,
and the transform was blamed; a name and a chain both cross a rotation
(`a_chain_runs_through_two_rotations_and_an_intersection`).
`BooleanShape::common` is the same `ParcadBoolean` a cut and a fuse are. A
feature's solid is still not carried across one: it is the feature before
it was clipped, and a later cut measured against it would report a collision
with both operands of every intersection.

Two places where a chain written the obvious way is wrong:

- **A node id from the cache is from another document.** A subtree's key
  ignores ids, and one node used twice in the document that built it can be
  two nodes in the document that hits it. A map from old id to new sends
  both uses to one of them; a chain is renumbered by walking it down from
  the subtree's root (`Renumbering`). A treatment's records carry a chain
  for the same reason, though nothing reports it: the treatment's id alone
  cannot say which copy made an edge, or which cuts it was built before.
- **A treatment built before its cuts is still above them.**
  `treat_before_cuts` fillets first and cuts again, and a chain written in
  build order would put the fillet under the cut it follows in the script.

A moved shape's faces are paired with the original's by position, not by
boundary geometry as a name's are: `BRepBuilderAPI_Transform` copies faces in
the order it finds them, measured on a move, a turn, a mirror and both
scales by `a_moved_copy_lists_its_faces_in_the_originals_order`.

### `generatedBy` names the cut, not the tool

Lineage records the boolean node's tag, so `blank.cut(grooves, shaftBore, grub)`
gives all three tools one name and `generatedBy: "bore"` — the tool's own tag —
matches nothing at all. `timing-pulley.js` asked for `{ generatedBy: "machined",
curve: "circle", role: "hole", at: { z: "min" } }` and passed `expect({ count: 1
})` only because the twenty groove rims beside the bore rim were split into open
arcs by coplanar face splits, and `role: "hole"` wants a closed circle. The
backend now merges those faces (`unified`, in `backend.rs`), the arcs close, and
the same query matches 21 — the assertion had been resting on how fragmented the
topology happened to be. Cut in one tagged step per feature, as `knurled-knob.js`
does, and the name means something.

That merge moves counts elsewhere too, always downward: the D-bore lead-in in
`knurled-knob.js` used to select five arc fragments and now selects the two
curves they always described. A count over fragments is a count over how the
kernel happened to split a face — assert over features.

### A cutter coplanar with the face it cuts loses the rim

`countersink()` first built its cone with the wide end exactly on the top face —
where a countersink geometrically ends. OCCT merged the cone's flat top into that
face, and the rim stopped being an edge the cut had generated: the selector
matched one edge instead of five, and no dimension looked wrong. The helper now
builds the cone 0.5 mm taller and wider along its own taper, so the section at
the face is still the called-out head diameter. Same rule as every cutter in
`examples/`: run past the material.

### A cut needs overlength at both ends, and the entry end is the silent one

The rule is usually stated for where a cutter *exits*: run past the material,
because a tool ending exactly on the face it leaves through makes a
zero-thickness sliver. Nothing stated it for where a cutter *enters*, because
until `display-bezel.js` every seeded part cut through something. An external
session recessing glass panels into a model car found the other half: its
cutters' outer faces were meant to lie on the body surface, and it shipped a
**0.004 mm** feather edge that `measure_wall_thickness` found afterwards and
nothing caught when it was made.

**Exact coincidence is not the trap — it is the safe case.** A 60 × 40 × 20
plate, a 30 × 20 pocket 4 mm deep, and the cutter's outer face put at four
distances from the front face it enters:

| the cutter's outer face | volume | faces | mesh | thinnest wall |
|---|---|---|---|---|
| exactly on the face | 45600.00 mm³ | 11 | 28 tri, watertight | 10.000 mm |
| 3 mm proud | 45600.00 mm³ | 11 | 28 tri, watertight | 10.000 mm |
| 0.001 mm short | 45600.60 mm³ | 12 | 24 tri, watertight | 0.001 mm |
| 0.004 mm short | 45602.40 mm³ | 12 | 24 tri, watertight | 0.004 mm |
| 0.1 mm short | 45660.00 mm³ | 12 | 24 tri, watertight | 0.100 mm |

The bottom three rows are not a pocket with a thin lid over it; **they are not a
pocket at all.** The part is a solid block with a sealed void inside it, the
front face is unbroken, and the extra volume is the lid. Nothing that reads like
a failure moves: same bounding box, same watertight mesh, fewer triangles than
the correct part. What moves is the volume, up by the lid, and the face count —
also up, because a void adds surfaces rather than removing them.

**The microns come from arithmetic, not from typing them**, so the trap needs a
face that is not axis-aligned. Take a block whose front face rises 20 mm over
85 mm and a 4 mm panel recessed into it. Write the gradient the way a sketch
reads it — `0.235`, where the exact value is `20 / 85 = 0.23529…` — and the
recess's outer edge runs *inside* the face by `(65 − x) · 0.000294 · cos 13.24°`:
0.0029 mm at one end of the cut and 0.019 mm at the other. OCCT builds it,
reports watertight and 11 faces, and removes 4519.86 mm³ against the
parallelogram's exact 4519.87 — the cutter's own volume and not a micron more, so
the membrane is intact and nothing in the reply mentions it.

**The measurement that finds it used to miss it.** `measure_wall_thickness`
fired from sampled surface points, so it reported a membrane only when a sample
landed on one: on the sloped case above, when it sampled seven rendered views at
96 px it reported a minimum of 10.82 mm and *nothing* under a 1 mm threshold,
while 256 px reported 0.0104 mm — the formula's value there to six places. A
membrane is a wall between two faces that share no edge, and those are now
searched for on the exact surfaces whatever the sample count, and read where
they are thinnest; a sliver whose faces meet is a feather, found from the edge
itself and reported at 0. `eval/cases/pierced-membrane.json` holds a 0.004 mm
lid at 200 samples. docs/PERCEPTION.md §5, "What is certain", has what still
rests on the samples.

So the rule has two ends: **a cutter crosses every face it meets** — past the
material where it exits, proud of the material where it enters. `holeFor` and
`countersink` already do it at 0.5 mm; `examples/display-bezel.js` does it on a
recess, at the entry of its seat and at both ends of its aperture.

### The cut that seals a void is refused; coincidence itself is not, and the table above is why

The kernel refuses one shape of this defect, and it is worth being exact about
which. It does **not** refuse on coincidence, or on any measured clearance. It
counts closed shells across a subtract: a cut that *adds* an internal void has
broken through no face and removed nothing reachable, so the result is a solid
with a cavity sealed inside it — watertight, plausible in every render,
unmanufacturable. There is no threshold in that rule, which is what makes it
safe; row 1 of the table stays at zero voids and goes on building.
`crates/parcad-occt/src/backend.rs` carries it;
`eval/cases/refuse-sealed-void.json` and `coincident-cutter-entry.json` pin the
accident and the safe row against each other.

One limit, real. It catches a cut that closes behind itself, not a cut that
lands thin: a blind hole one micron shy of breaking through the *far* face is
an ordinary blind hole by every topological measure, and stays silent.

Nothing broader fires, and both reasons still hold. Row 1 of the table is correct
geometry — what a boss trimmed back to a face or a slot cut flush with an
underside produces, and `examples/v-block.js` ships one — so a refusal on
coincidence would refuse a legitimate part; and what is actually wrong is
*near*-coincidence, a continuum where 0.004 mm is an accident, 0.4 mm is a
design, and any threshold between them is a number some part reaches
legitimately.

Measuring the outcome instead of the cause fails on trust, not cost: the wall
sweep runs in 10–40 ms at 96 px, but swept over `examples/` it returns
**0.0055 mm** for `hydraulic-line.js` and **0.0069 mm** for `timing-pulley.js`,
both correct parts. Two false alarms, two causes, one fixable. The hydraulic-line
sample sits at z = 20.000, where the bend's arc is trimmed by its own end plane:
both fields are zero, `max` ties, and the gradient comes back as the *plane's*
normal while the tube surface there is vertical, so the ray runs along the face
and the crossing is f32 noise — 0.0055 mm at 96 px, 0.0096 mm at 256 px. (A real
feature reports the same number twice; `thickness.rs` drops *collapsed* gradients
via `GRADIENT_TOLERANCE`, but the wrong branch of a `max` has a perfectly good
unit one.) The other cause cannot be fixed: a tangential feature genuinely has no
minimum wall. The ring between that boss and its O-ring groove is
`0.5 − √(1 − (x − 4)²)` mm thick — x along the boss axis, the torus centred at
x = 4, 1 mm minor radius — so it tapers to zero at the rim, and sampling nearer
returns a smaller number without limit. Every groove, fillet and blend that runs
off an edge does it.

Two false alarms in twenty-one shipped parts teaches an agent to ignore the line,
which is why there is no thin-wall number in every reply: "the thinnest material
anywhere" is not the question "is there a wall here too thin to make". The shell
count escapes that by having a discrete answer where a measurement would need a
threshold nobody can defend. Where a defect can be restated that way it can be
refused; where it cannot, the entry-side rule stays in the examples, in this
file, and in `display-bezel.js`'s comments.

### A multi-tool cut is one cut

`outside.cut(cavity, bore)` — a cavity sealed 3 mm inside every face, and a bore
through the top that opens it — was **refused** as a sealed void, while
`outside.cut(bore, cavity)` built the identical part. The cut ran one boolean
per tool and judged each intermediate, so the cavity was condemned before the
bore reached it. The same fold refused `cut(box(4, 4, 4), box(10, 10, 20))` as a
sealed void and the reverse order as a tool that "meets nowhere", and a blended
`union(left, right, plate)` failed because the two bosses fused first share no
seam to blend.

Now a union or a cut applies all its tools before anything is judged
(`boolean_in_layers` in `backend.rs`): the void count is taken on the result,
a tool is a miss only when it left no face *and* is clear of the original
material (a tool inside another tool's volume is not a miss), and a blend
rounds the whole seam once. `eval/cases/cut-opens-its-own-cavity.json`,
`cut-with-a-redundant-tool.json`, `blended-union-any-order.json` and the two
`refuse-multi-tool-*` cases pin it.

Tools whose boxes are clear of each other go into **one** OCCT boolean: 144
holes in a plate built in 70–100 ms against 1.3–4 s one at a time, 64 bosses in
25–45 ms against 0.3–0.9 s. Tools that overlap go into successive booleans,
because OCCT also intersects the tools of one boolean with each other: forty
slots crossing at a centre took **70–140 s** as one boolean and 1 s in turn.
Intersection stays a fold: `BRepAlgoAPI_Common` with several tools intersects
with their *union*, and an empty common at any step is empty at the end
whatever the order, so its refusal was never order-dependent.

Two things are still order-dependent, deliberately. A chain is several nodes:
`outside.cut(cavity).cut(bore)` still refuses, because `outside.cut(cavity)` is a
shape the script made and could return — list both tools in one `cut`. And the
fold's old hazard, "A union of pieces that do not touch each other kills the
fuse" below, did not reproduce on OCCT 8 in either form (three quarter-torus
arcs listed before four runs build in 27–29 ms either way), but a layer can
still hold disjoint pieces.

### A shape inside another is zero apart only where the holder is a bare solid

`Shape::least_distance_to` is `BRepExtrema_DistShapeShape`, which measures
between boundaries and then, for a shape whose own type is `TopAbs_SOLID`, asks
whether a vertex of the other lies inside it and answers zero. A compound gets
no such pass, and two things parcad builds are always compounds: the result of
an `intersect`, and a body in more than one piece. So the same box around the
same piece read **0** as a plain box, a solid, and **3.5 mm** — the gap between the two
skins — once it had been through an intersection.

The missed-cut check asked exactly that question. `two.cut(swallow)`, with
`two` a pair of 10 × 10 × 3 pieces and `swallow` an intersection holding the
left one whole, was refused as "removed nothing … meet nowhere" over two
extents that plainly overlap. The boolean had been right all along — measured
beside the refusal: 6 faces, 300 mm³, the right piece alone — and only the
check misread it. The mirror case was refused too: a tool inside the pocket
another tool of the same cut makes, in a body of two pieces.

`clear_of_material` in `backend.rs` now holds a miss to three things: the skins
are apart, no shell point of the material is inside the tool, and none of the
tool's is inside the material. A shell clear of a boundary is wholly on one
side of it, so one point of each shell settles it — the argument `clear_by_at_least`
already rests on. A real miss inside the material's box (a cutter in the gap
between two pieces, or in a bore) is still refused, and the message now gives
the measured gap, because there the two extents it prints overlap.
`eval/cases/cut-swallows-a-piece.json`,
`cut-with-a-redundant-tool-in-two-pieces.json` and
`refuse-missed-cut-between-pieces.json` pin the three.

Anything else that reads a zero from `least_distance_to` as "these overlap"
has the same hole. The fit check does not: it takes the common volume first.

### A union that drops solids

Two domes 9 mm across (a revolved smootherstep, flat where it meets the floor)
unioned onto a plate 8.64 mm apart, so their feet overlap by 0.36 mm: the fuse
returned a watertight, valid plate with **one** dome, 1643.64 mm³ and 7 faces,
and raised no alert. 8.4 mm apart it builds both (1687.19 mm³, 8 faces), and
so does 8.0, 7 and 6; spheres at the same places always build. What matters is
two surfaces meeting at a grazing angle over a sliver of overlap, not the count:
a planter saucer with 48 such bumps, in rings whose neighbours sat 8.64 apart,
lost 19 of them, and a hex grid 8 apart lost the dish and came back as 15
separate bumps.

Nothing in the kernel's own reporting is enough to catch it. On the saucer the
boolean's history said no bump was deleted and `DumpWarnings` was empty; on the
hex grid one layer reported `BOPAlgo_AlertFaceBuilderUnusedEdges` and the rest
of the loss was silent. Unioning the bumps together first, one at a time, or
with a 0.3 mm vertical step at the foot lost them too.

So a union is checked on its result (`require_inputs_kept` in `backend.rs`):
every point of an input's faces is inside or on the union of it with
anything, and a 3 × 3 grid per input face is classified against the result at
1e-3 mm. A point outside, and more than that from the result (see the next
entry), refuses the union, naming the inputs lost and any alert the kernel
raised. With a blend the check reads the boolean before the
blend, which may take material off a convex seam. It costs 150 ms of 2.1 s on
the twisted planter's 38-input saucer and 20 ms on 48 spheres, paid once per
build. `eval/cases/refuse-union-grazing-domes.json` holds it. Which OCCT step
loses the input is not found yet.

Only a point that could be off the result is classified. A face of an input
that is itself a face of the result (`IsSame`) has every point on it, and so
has a point inside a face of the result on the same surface, where a boolean
leaves what it kept of a face it split (`Shape_face_grid_off`); the next entry
counts both as kept whatever the classifier says. One classifier serves every
input. On a keycap's union of a 55-section loft with its wheels and mirrors
that leaves 82 of 642 points, 64 of them buried inside the result, and those
are what the check still costs: 1.2 s, 15 ms a point, each a ray that crosses
the boxes of the skin's section rings and runs `Extrema_ExtCC` against every
one. Classifying a buried point against the other inputs instead would be
cheap and is not the same check: a void the kernel left where two inputs
overlap is inside both.

### A point on a B-spline wall read as outside the union that kept it *(fixed 2026-11-09)*

A shelf base with a lip ring on top, the ring's inner wall `inset()` of the
shelf's spline outline, was refused as a union that had lost the lip: 1 of 137
points outside, in the middle of one of the inner wall's faces. The union was
right. It measured 4759342.29 mm³, the sum of the two pieces, which touch only
at z = 18, and `lip.union(base)` built the same solid.

The guard's own classifier was what failed. `BRepClass3d_SolidClassifier`
casts one ray from the point toward a point inside the first face it finds.
With the base first, that face is the base's underside, so the ray points
straight down, and a ray straight down from a point on a vertical wall lies
inside the wall. On a plane, the face intersector reports the line as parallel
and the classifier measures the distance instead. On a B-spline surface it
reports a scatter of tangent points (18 here, none at the ray's start), the
classifier skips tangent points, and the first real crossing, into the base at
z = 18, made the point OUT. The same contour built with a hand-written offset
passed by luck: the input order, the sample and the ray all decide it. Any
union with a sample on a vertical B-spline wall above the first input's
underside can trip it.

A point the classifier puts outside now has its exact distance to the result
measured, and counts as on the result within the guard's 0.001 mm. Only points
already read as outside are measured, so a union that passes pays nothing. The
grazing domes still refuse, because their lost dome's points lie millimetres
from anything. `eval/cases/union-inset-lip-onto-a-shelf.json` holds the shelf.
The classifier itself is unchanged. Its other callers probe points placed off
the surface on purpose, so their rays never start on a face.

### `BRepBndLib::Add` does not enclose the shape

It reads as the cheap enclosing box beside `AddOptimal`'s tight one, and for a
spline face inside its surface's parameter range it is: the hull of the poles.
Outside that range `GeomBndLib_BSplineSurface::Box` falls back to a grid of
sampled points, `GeomBndLib_OtherSurface::Box` (offsets, extrusions and
revolutions of anything but a line or circle) only ever samples, and a B-spline
*curve* is a sampled box grown by 1.5 × the deflection it measured. A sampled
box can sit inside the shape, so "these two boxes are apart" proves nothing.

`Shape_bounds_enclosing` (`vendor/opencascade-sys`) is the box that does: every
pole of a spline, a whole sphere or torus, the edges of a plane, cylinder or
cone (a ruled face reaches no further than its boundary), `AddOptimal` for
whatever is left, grown by the shape's largest tolerance. `boolean_in_layers`
and `cut_collisions` ask it first and compute the tight box only for a pair it
leaves open (`Reach` in `backend.rs`). A keycap whose eighteen single-tool cuts
each optimised the box of the same 55-section loft spent 5.3 s of a 13.9 s
build in `BoxOptimal`, and 0.5 s after. Over the corpus's 2,439 pair decisions
the enclosing box never called a pair apart that the tight one did not.

A loft's check that it stays within its sections' extent asked for the tight
box too, 0.4 s for each of that keycap's skins. `Shape_proven_within` proves
the skin inside the extent instead, from boxes that hold each Bezier patch,
halved where one pokes out, in about a millisecond; the tight box is measured
only for a loft the proof does not cover, which is one that bulges.

### An edge beside a B-spline face cost a boolean thousands of searches *(fixed 2026-11-15)*

A keycap shaped like a car: a 55-section smooth loft, its recesses cut 0.6 mm
deep by prisms that had each had a second loft, 0.6 mm inside the first, cut
out of them. 7.4 s of B-rep build, 4.2 s of it inside OCCT's booleans, and
most of that in `BOPAlgo_PaveFiller::PerformEF`: 2.4 s of wall, 20 s of CPU on
fourteen threads.

`PerformEF` intersects every edge with every face whose boxes overlap. On a
B-spline face that is `IntCurveSurface_HInter`: a polygon of the edge against
a polyhedron of the face, and an exact root search from every place the two
come within their deflections of each other. An edge that runs beside the face
without meeting it starts thousands of searches, and each fails only when its
iterations run out. One tyre's circle, 0.12 mm from one band of the skin,
started 21,805 searches and took 0.64 s to find nothing. Of the 1,172
edge/face pairs in the part's last cut, 855 had no common part, and they took
5.2 s of the 6.6 s the pairs cost on one thread.

Patch 0009 (`vendor/occt-sys/patches/`) proves such a pair apart before
intersecting it, and skips the intersection on a proof. The proof is exact:
each piece is enclosed in a box certain to hold it (the control points of a
Bezier piece of the spline; the corners of an analytic piece grown by its
second derivative's bound), and boxes that will not separate are halved until
they do or a budget of 20,000 comparisons runs out. Nothing is sampled, and a
pair it cannot prove is intersected as before. 806 of the 1,172 pairs were
proven, in 39 ms in all.

What was tried and dropped or had to be put right, with its number:

- **Splitting the faces first** (`ShapeUpgrade_ShapeDivideClosed`): the split
  shape fails `BRepCheck` and the boolean errors. A split that held would
  still move every intersection curve in its last digits.
- **`SetUseOBB`**: slower, 2.14 s against 1.93 s for the same cut. A band of
  the skin is a ring, and a ring's oriented box is its axis-aligned one.
- **Dropping the start points on a stretch of the edge proven clear of the
  face**, which would have taken the pairs that do meet from 50 ms to 1 ms:
  **wrong**. Three of five booleans came back with other face counts. The
  search reaches a root from start points far along the edge from it — one
  ring found its only crossing, at parameter 0.626, from starts at 0.534 to
  0.571 and from none nearer — so the polygon and polyhedron do not put a
  start beside every root, and the far ones are load-bearing.
- **A proof that recursed as deep as its budget**: the first version crashed
  four corpus parts (`helical-groove`, `wash-bottle`, `smooth-boss-root`,
  `refuse-tapered-pipe-through-itself`) with SIGILL. A boolean's pool threads
  have 512 KB of stack, and a Bezier patch that closes on itself, split by
  the distance between its ends, halved the wrong way as deep as the budget of
  20,000 without shrinking. The split goes by the length of the control net now, and a proof
  gives up 128 halvings down whatever its budget. The keycap never met it;
  the corpus did.
- **The same proof for face/face pairs**: 408 of 670 pairs proven in the same
  cut, a third of the face/face time, about 0.1 s of the cut. Not taken:
  `IntTools_FaceFace` intersects each face over a rectangle it has enlarged,
  and two analytic faces on their whole surfaces, so "the faces are apart" is
  not yet "it finds nothing".
- **The same proof for the classifier's ray against an edge**
  (`BRepClass3d_BndBoxTreeSelectorLine::Accept`, a global optimisation per
  spline edge the ray's box crosses): not exact. `Extrema_ExtCC` also reports
  *parallel*, at any distance, and a parallel edge makes the classifier throw
  the ray away and pick another.

With that patch, a loft's extent proven instead of measured, the union's
check classifying only the points it has to and intersections run on every
thread (the entries above and `vendor/opencascade/PARCAD-CHANGES.md`), on a
release worker, medians of three:

| | before | after |
|---|---|---|
| the keycap, built cold | 7.37 s | 4.76 s |
| one tyre 0.05 mm narrower, on the worker that built it | 4.40 s | 2.89 s |
| a 25-body assembly, built cold | 2.08 s | 1.83 s |

The replies are the same bytes, timings apart, for all three and for 234 of
the 245 scripts in `eval/scripts/` and `examples/` that build alone. The other
eleven, every one an offset, a shell or a thickened surface, do not come out
the same twice from one worker, before or after: most list the same faces in
another order from run to run, and two move an edge by microns. Summed over
the 245 the
build time did not move, 47.4 s and 48.2 s. Inside the keycap's build its 20
cuts went from 3.38 s to 2.41 s, its unions from 2.24 s to 1.52 s, its twelve
intersections from 0.47 s to 0.23 s, and what follows a skin's crossing check
from 0.92 s to 0.05 s.

What is left is pairs that do meet and run close on the way, which start the
same failing searches and which no proof of this kind can take, and the 1.2 s
of rays in the union's check ("A union that drops solids"). Getting the keycap
under 2.5 s means changing what the kernel computes for those, and then the
reply is no longer the same bytes.

### A mesh refused on a sound solid

Found 2026-12-21, looking for why hosted builds were still refused at meshing
after "A kept face met a neighbour meshed finer". The seeds and the corpus were
edited one number at a time on one warm worker
(`crates/parcad-occt/examples/warm_edits.rs`): 14 958 edits built, 27 were refused at meshing, and a fresh worker refused every one of the
27 too. The worker's memory was not the cause. What was, over the 15 parts they
came from:

| | parts | the refusal was |
|---|---|---|
| the solid meets itself along a line: a bore tangent to its tube, two pieces corner to corner | 5 | right, and unreadable |
| the check merged corners closer than a micron | 3 | wrong |
| the mesher left a hole, or folded, at that one deflection | 3 | wrong |
| an operation returned a solid OpenCASCADE's own checker refuses | 3 | right, and named no line |
| `{ blend: -1 }` on a cut, taken for a sharp seam except by the fillet that runs over it; now refused at its line | 1 | right, and named nothing |

- **A line where the solid meets itself has four faces at one edge**, so the
  count read "1 of its 2328 mesh edges border one face"; no hole has one edge.
  It is a refusal of its own now, with the line's ends and the two ways out
  (`refuse-bore-tangent-to-its-tube`).
- **A micron's weld opened a closed mesh.** `Tessellation::welded` still welds
  at a micron; where that merged two corners that were not the same point and
  left the mesh open, it welds at 1e-5 mm and takes that if it closes. Every
  pair a micron would merge must also be joined along the mesh within 0.1 mm,
  or two walls a hair apart would pass as closed (`dome-pointed-at-its-top`).
  Every reader of a mesh welds through it, at no measurable cost.
- **A sound solid's mesh that does not close is made again**, from nothing, at a
  half and then a fifth of the deflection, and refused only if neither closes
  (`spurred-letter`: a letter's flat face, open at 0.01, 0.007 and 0.0033 mm,
  closed at 0.005 and 0.002). `deflection_mm` reports the finer one.
- **Each of these refusals names a node**: `node_that_broke` follows the part
  down to the first operation whose result fails the same way. A treatment's
  result is not put to the checker when it is made, so a broken one failed at
  the mesh and named no line. One of the three was the kernel's and is fixed
  there: the next section.

Neither second look lets through a solid rightly refused: both hold it to more,
one the checker refuses gets neither, and every backstop reads the mesh kept.

### A vertex on the seam that no seam edge reaches — fixed in the kernel

A Ø10 port in a Ø8 bore, its flat floor tangent to the bore's lowest line. The
cut is sound; a 1 mm lead-in on the port's rim, 24 mm away, took off the right
volume and left the port's wall `BRepCheck_UnorientableShape`.

The bore opens two holes in that wall, each touching the floor's circle at a
point, and the chamfer has the kernel build the wall again. At a vertex a face
meets in two places in (u, v), `BOPAlgo_WireSplitter` must leave from where it
arrived, and it knew such a vertex by a seam edge ending there. One contact is
on the seam, where the hole has taken the seam's end: the walk arrived at
u = 2π, went on from u = 0, and closed the floor's circle as a wire of its own.
`0016-tell-a-seam-vertex-from-itself-a-turn-away.patch` compares the places at
any vertex whose edges end over half a turn apart. Of 486 parts 45 were faulty
before, all with the seam at a contact, and none after.

- **It takes no chamfer**: a second cut through such a wall tore it too.
- **Where a seam lies is part of a test**: with the port turned 30° about its
  own axis the same part always built, and a script cannot see the seam.

`smooth()` on `smooth-blend-has-no-edges` with the outline's first corner at
(-18, -19) is **another defect, still refused**, with and without 0016. That
corner kinks inward by 17°, and the edge the blend ends on there comes back
0.55 mm loose (measured on a 2.5 mm blend) and crosses the blend's foot. The
1.5 mm blend builds at y = -19.5 and at -21.

### A warm worker and a fresh one differ in the thirteenth digit, and in which of two equal clearances they name

Found on 2026-11-15 comparing replies while adding the worker's measurement
cache, and older than it: both are on `f61a307b`.

- A one-body keycap edited on a warm worker reports four faces' `area_mm2` and
  `centroid` differing from a fresh worker's from the thirteenth significant
  digit (11.4880114938663 against 11.4880114938685). The faces belong to
  subtrees the build cache handed back, which the previous build's booleans
  had been run against.
- A 25-body assembly evaluated again on a warm worker names the other of two
  equally near point pairs for one clear pair: `closest_mm` at x = 4 where a
  fresh worker says x = 11, `clearance_mm` 11.65 both times. The bodies are
  mirror-symmetric there, so both are closest pairs.

Volume, bounds, topology, verdicts and every clearance agree, which is what
docs/ARCHITECTURE.md claims for the cache. The likely cause is that a boolean
adds p-curves and widens tolerances on the operands it is given, which the
cache then hands to the next build. Cutting the overhang trials from a copy
(2026-12-17) moved the named pair on `hinged-box` and no clearance, which fits. A comparison of a
warm reply against a fresh one has to allow for both. The measurement cache
makes the second one rarer rather than commoner: a pair neither of whose
bodies changed is no longer measured again.

### The oldest idle worker took every other request

Found on 2026-11-15, when the window started measuring body pairs in one-second
steps after drawing the part: on a 25-body assembly the status line counted
14, 4, 27, 8, 32, 28 of 300 pairs. The pool handed a request the idle worker
released longest ago, and a thumbnail drawn while the part opened had started a
second, so the steps went to the two workers in turn; each built the part
again and measured the pairs the other already held. `Worker::take` now hands
out the worker whose cache was last filled from the same document, else the
one used last, and `a_part_goes_back_to_the_worker_that_built_it` fails on
either of the other two rules.

### A worker that kept two builds forgot a part's first variant at its third

The worker dropped what its last two builds had not used, and counted every
request as a build, so a probe or one more step of a motion sweep aged
everything. A part judged in four variants, edited, and judged again found
nothing of its own left: every body, pair and sweep was measured afresh. Now
documents are counted and not requests, and eight are kept while the worker
holds under 256 MB (`BuildCache::turn_to`, `keep_within`). Past that it is two,
as before, and the host still retires a worker at 512 MB.

The window measures the variants that are not on screen on a worker apart
(`on_a_worker_aside`): sharing the one the part is edited on would push that part
out of the cache its next edit is quick by.

### A sweep reads one shape from every core

Found on 2026-11-16, making the measuring of a keycap faster: 336 faces, 215
of them B-spline, one body. Everything after its build ran on one thread of
fourteen. What was taken, each on the evidence that the reply is the one
thread's reply:

- **The thickness sweep, by face.** A reading is chained only within a face:
  the last ball's radius there is the first radius tried at the next sample,
  and nothing else carries over. The faces are swept on separate threads
  (`perceive::Finished::sweep_face`, `parcad_core::par::map_with`), largest
  first, and the readings put back in the order one thread took them. Each
  thread builds a `NearestBoundary` of its own, 17 ms, because the class
  answers from projectors, classifiers and surface adaptors it changes as it
  goes. The walls between close face pairs are settled the same way.
- **Point-in-solid, in runs.** `BRepClass3d_SolidExplorer` carries one thing
  from a point to the next, the parameter it aims its ray from, and moves it
  only when a point finds no face to aim at. occt-sys patch 0010 lets a caller
  read it: `Shape::classify_points` classifies in runs side by side and keeps
  the answers only when no run moved it, and `SolidProbe` keeps a solid loaded
  between calls and reloads after one that did.
- **Integrals, descriptions and boxes, by face.** `BRepGProp`'s adaptive loops
  (occt-sys patch 0011), `Shape_faces_json` and `Shape_bounds_optimal` each
  compute a face at a time and combine in face order. The faces are computed
  with `OSD_Parallel` and combined in that order, so a sum is the same
  additions of the same numbers.
- **What the sweep asked for twice.** It described every face and bounded the
  body again; both are now read from the measurement kept for that shape.
- **A motion check, by unit** (2026-12-13). A `turns` or `slides` check is its
  moving body against each body it names, a long pair in spans of its range,
  each unit with a budget of its own: `CERTIFY_BUDGET` was charged across
  every body a check named, so whether the last was proven depended on what
  the ones before it cost. Its pieces come from a mesh made for the sweep on a
  copy: read off the body's own, they followed whatever a window or export
  had meshed it at, and a tool call and the corpus located one bite 0.1°
  apart. docs/ARCHITECTURE.md, "One worker serves many requests".

Two rules follow, and breaking either changes replies in the last digits
rather than failing: nothing a result depends on may cross the unit that is
handed to a thread (a guess shared between faces would depend on which thread
got there first), and a reduction combines in the order one thread would, never
in the order threads finish. The shape under all of it is only read, which
OCCT's own parallel booleans and mesher rely on as well — except by a boolean
run in a unit, which may widen the tolerances of what it is given in place: a
motion pair's depth reading works on `Shape::private_copy`s of its own.

Measured through `/api/evaluate` on fourteen cores, medians of three, before
and after interleaved; "drawn" is the window's first reply (`measure_later`)
and "whole" the reply an agent waits for:

| | drawn before | drawn after | whole before | whole after |
|---|---|---|---|---|
| keycap, opened | 5.06 s | 3.84 s | 11.10 s | 5.13 s |
| keycap, one dimension edited | 3.29 s | 2.08 s | 9.27 s | 3.34 s |
| 25-body assembly, opened | 1.94 s | 1.90 s | 7.55 s | 7.25 s |
| 25-body assembly, a colour edited | 0.07 s | 0.07 s | 0.34 s | 0.33 s |

Every reply, the window's steps included, is the same parsed JSON before and
after, timings apart, and the corpus passes unchanged. Of the edited keycap's
3.3 s, 2.1 s is its build and mesh, nearly all of it booleans, 0.45 s volume,
area and overhang, and 0.9 s the wall check's sweep and the print check's.

### Body pairs are measured one after another, and the two ways round that were dropped

The 25-body assembly above did not get faster: 4.5 s of its 7.25 s is its 300
body pairs, and they stay as they were. Tried on 2026-11-16:

- **Measuring the clearances ahead of the booleans.** A pair's fit intersects
  the two bodies and then measures their distance, and a boolean widens
  tolerances and adds curve representations on its operands in place.
  `BRepExtrema` reads those tolerances (`BRepExtrema_ExtPF`, `ExtCF`,
  `DistanceSS`), so a distance taken before the booleans it now follows is not
  proven to be the same distance. Not taken.
- **Pairs that share no body, side by side.** This one keeps every body's
  pairs in their order: pairs were taken in waves, each wave the pairs next
  for both their bodies, with bodies that share topology grouped. The replies
  were identical and the assembly slower, 8.2 s against 7.2 s. The 300 pairs
  make 47 waves however many cores there are, the costly pairs are the ones
  touching the body everything else sits in, which no wave can hold two of,
  and `BRepExtrema_DistShapeShape` already runs on every core
  (`SetMultiThread`), so a wave only divided the cores it had. Reverted.
- **The box each fit takes of both bodies.** `fit_between` meshes both
  operands for a box that a pair's report does not carry, 0.7 s over the 300.
  The mesher is asked again after booleans have touched the body, and nothing
  proves it leaves the triangulation alone then, which later sweeps read. Not
  taken.

### Only the nearest body pairs are measured exactly

Measured 2026-12-02. The 24-body controller (`eval/scripts/knob-controller.js`)
took 5.8 s of kernel time measuring all 276 of its pairs exactly, for a reply
that lists 16; measuring the 42 it needs takes 1.6 s.
A build now measures exactly the pairs some reader ranks
(`parcad_evaluation::pairs_exactly`): every pair that could touch or
interfere, every pair a check reads, and the 17 nearest clear pairs of the
part, of its references among themselves, and of each body a reply's `bodies`
names — the 16 a reply lists and the first it leaves out, whose clearance is
the least of the rest. Every other pair is certainly clear, and carries
`clearance_at_least_mm` instead of `clearance_mm`.

- **The bound** (`backend::clear_by_at_least`) is the gap between the nearest
  two boxes that hold each face, `bounds_enclosing` per face. Faces apart do not
  make solids apart, since one can hold the other: a box buried in a wall has
  every face 0.5 mm from the wall's. A shell clear of the other's boundary is
  wholly inside or outside it, so one vertex of each shell (`Shape::shell_points`),
  classified, settles it; a body of several solids proves nothing and is
  measured. The same proof lets the fit skip its boolean (`fit_apart`).
- **The order.** Pairs are measured nearest bound first, and a bound settles
  once 17 measured clear pairs of each group it is in are nearer than it by
  2 µm (`SETTLED_BY_MM`): a reply ranks clearances rounded to the micrometre,
  and two closer than that can round alike and swap by list order.
- **Who reads a bound.** No evaluate or edit reply: it lists only measured
  pairs. The window's "N more pairs clear" counts bounded pairs, a README reads
  "clear by at least", and an export's `measured.between_bodies` carries the
  bound where it carried the clearance. A ring face's box covers its hole, so
  every shaft through the controller's plate is measured however far it is.

The corpus measures every pair as before and, for each of its 32 multi-body
parts, again as a host now does (`pairs_bounded`): each measured pair the same
bits, each bound at most its pair's clearance, none of the nearest bounded.
`a_reply_from_the_nearest_pairs_is_the_reply_from_every_pair` holds the rule
to `reply_budget::hold` over random parts, and fails without the 2 µm, the
references' group, or the 17th pair. Cold, release, local:

| part | pairs measured | kernel before | after | window, all measured, before | after |
|---|---|---|---|---|---|
| knob controller, 24 bodies | 42 of 276 | 5,753 ms | 1,558 ms | 6.52 s | 2.14 s |
| a 24-body mockup, its keys turned 12° | 100 of 276 | 6,499 ms | 4,710 ms | 7.15 s | 5.26 s |
| the same mockup, 8 bodies | 24 of 28 | 2,479 ms | 2,466 ms | 2.81 s | 2.73 s |

An 8-body part has nothing to gain: a reply needs 17 of its 28 pairs. Turned
faces have loose boxes, which is what holds the mockup to 100.

### `role: "hole"` does not match a conical opening

A countersink rim is an inner boundary of the top face by any reading, and
`role: "hole"` drops it — `cover-plate.js` selects on `curve` and position
instead. Related to the D-bore case in docs/DSL_GAPS.md §6: the term matches a
narrower thing than its name suggests.

### A clamped primitive has no gradient inside itself

`cuboid` is the standard exact form: `length3` of the three clamped-positive
terms, plus the negative interior term. Inside the solid all three clamp to zero,
so the exterior half is `sqrt(0)` — and the derivative of `sqrt` at zero is a
division by zero. The gradient is **NaN throughout the interior**, not merely
undefined on the surface. `cylinder` is built the same way and has it too.

Pinned rather than fixed because it is measured not to reach output. Both
consumers of the gradient normalise behind `len > 1e-9`, which NaN fails, so a
NaN becomes the `[0, 0, 1]` fallback instead of a NaN normal; and `faceted`
samples off the crease toward each triangle's own centroid, which lands outside
the solid. `a_box_is_shaded_by_its_own_faces` measures the cost on a real mesh —
0 of 1152 shading normals wrong, checking the 576+ that sit unambiguously
mid-wall. The weak version of that test passes while proving nothing:
`[0, 0, 1]` *is* a legitimate top-face normal, so counting axis-aligned normals
finds no fault however broken the shading is; it has to be checked against the
wall each vertex is actually on. Fixing the NaN means an epsilon under the
`sqrt`, which moves the zero level set everywhere — a deliberate change to make
against `eval/cases/`, not a drive-by.

### `.at(x, y, h)` vs `.at(x, y, h - wall)`

A latent bug in an example: placing a lid at `h` instead of `h - wall` sealed the
box in *both* backends, so nothing looked wrong. Geometry that is subtly wrong in
the same way everywhere is the hardest kind to see.

### A seam's gap is stepped near its line

One puzzle cut in four was refused, on parts wider than their cut face: "the
kernel's offset builder could not step this outline inward, nor at any smaller
distance". The gap was made by stepping in the whole side under the line, a box
as large as the part. `BRepOffsetAPI_MakeOffset` finds the medial axis of that
whole box to move a line by 0.2 mm, and with a long straight wall beside a small
curve it returns an open wire (`BRepFill_OffsetWire::FixHoles`, "Wrong wire").
It is the box that does it: on one line, walls three line-widths away failed on
33 of 60 faces and walls half a width away on none of 240.

So `Seam::region` closes the line twice. `near` is a box 0.5 mm past its ends and
8 mm behind it. `near_seam_wire` steps that in, drops the box's walls and closes
what is left round the whole part with straight ones. Where the kernel refuses
`near`, `stepped_seam_wire` steps in the whole outline as before. Every inset is
measured by `inset_wire`, so either is right.

A trap on the way: the kernel keeps the inset of a B-spline as a
`Geom_OffsetCurve` with its exact image on the builder's own plane. Join that
edge to a fresh one, which has no such image, and the face is laid on a new
plane, onto which the offset curve is projected 0.0068 mm off: neighbours cross
and `BRepCheck` says `UnorientableShape`. `Edge::written_out` makes each a
B-spline within 0.00001 mm first.

Still refused on some faces: a row of three or more arcs meeting in sharp cusps,
and a `{ fit }` line. A `{ spline }` through the same points builds.

### A round piece was stepped in with a spline

`dropIn` refused about one rounded ring in three, "went from 2174.263 to 0.000
mm³", and which one depended on where it stood: the corpus ring built on a Mac
and was refused on Linux and Windows. The offset builder answers a one-edge
outline in two halves, and `parcad_one_edge` joins them as one B-spline, so a
circle stepped by the gap came back a spline and its wall an extruded surface.
Against the torus of a rounded rim the boolean then lost the whole piece. A
circle's inset is now the circle of the other radius (`ParcadInset::step_circle`).

Two more refusals had the same wall behind them. An oval was refused as growing,
because the volume integral misreads an extruded curve by up to 4 %: `swept` in
`backend/ops/joints.rs` rules such a wall between its ends, as `extrude` does.
And a free curve with a rounded top was told its walls do not run straight: that
check cuts the piece by a column of its own outline, and where the two walls are
one the kernel can lose the piece. A column 0.02 mm wider is asked before
refusing. `eval/cases/drop-in-rounded-tops.json` holds one piece of each kind.

### Every outline with an inward corner was refused as an inset *(fixed 2026-11-09)*

An L of 100 × 100 less a 40 × 40 corner, inset 10, was refused: "strays
4.142 mm from lying 10 mm inside the outline; the most this outline takes is
about 0.12 mm". Both numbers were the measurement's. The kernel's inset was
right — intersection joins put the corner opposite (60,60) at (50,50), on the
bisector 10·√2 from it, where two offset lines meet — but the guard held
every sample to one distance, and 10·√2 − 10 is 4.142; bisecting then found
the distance at which that same 0.414·d slipped under the tolerance, a number
true of nothing. The measurement now knows a valley (`ParcadInsetMeasure`,
`vendor/opencascade/include/curve.hxx`): a point `d` from the tangent line of
one of an inward corner's edges, inside, and no further than
`d / cos(turn / 2)` from the corner is that corner's; every other point is
held to `d`, a fold (`short`) and a dropped stretch (`excess`) refused by
name and place, and a smaller distance named only where a smaller distance
is the answer. `eval/cases/inset-l-shape`, `inset-notch` and `inset-step`
hold the closed forms; a unit test in `backend.rs` holds the negatives.

The second refusal was OCCT's: a tray round a spline meeting a straight edge
at a 7° inward turn "could not step inward" at any distance.
`BRepOffsetAPI_MakeOffset` with intersection joins fails on any curve that
meets its neighbour at a re-entrant corner — the medial axis's fallback
bisector points out of the domain, and a curve's parallel stops where a
line's runs to infinity, so the result never closes. Patch 0008 in
`vendor/occt-sys/patches/` fixes both; its header and
`vendor/occt-sys/PARCAD-CHANGES.md` carry the measurements. Polylines were
never affected, which is why the corpus's insets never saw it.

### `shell` refused every revolved B-spline wall at the volume identity *(fixed 2026-11-09)*

`shell` subtracts the part's inward offset from the part, and then held
`hollow = part - cavity` to 1e-6 of the part's volume as proof the cavity lay
inside. On a turned cup with a spline wall the three integrals disagree by
1.9e-6 (1645.289 against 1645.300 mm³, the same with round and sharp joins),
so every such shell was refused as "the cavity is not inside the part": the
volume integral's own noise on B-spline faces, not the geometry. What a shell
is, is measured instead now: samples over the cavity's faces, each inside the
part and no nearer its boundary than the wall, and for a round join no
further either (`Op::Shell` in `backend.rs`); the identity stays at 1e-4 as
the backstop for a cut that removed nothing. `eval/cases/shell-spline-wall.json`
holds the cup. On the bell that motivated the branch, the same check read the
round join's real failure on a 0.65 mm spigot step, narrower than the 1 mm
round it wants to sit on, and named `corners: "sharp"`, which built it
(2026-09-24; the bell is not in the repo).

### A sharp shell builds three corpus parts a round one cannot, and loses nine

`shell(t, { corners: "sharp" })` shrinks the part with `GeomAbs_Intersection`
joins instead of `GeomAbs_Arc`, so an inside corner of the cavity stays square,
as Fusion's Shell leaves it. Where it builds it is exact: the L block of
`eval/cases/shell-sharp-corners.json` holds 958.000 mm³ to the digit, where the
round default leaves 956.283, 0.18 % apart, which is more than the corpus
tolerates, so a Fusion shell recreated here needs the sharp join to hit its
volume. Measured over every corpus and seed part shelled by 1 mm on 2026-11-09
(`crates/parcad-occt/examples/shell_corners.rs`, one process per part and
join, after the wall check above replaced the volume identity): of 246
scripts, 31 are several bodies and 45 do not build unshelled; of the 170 left,
51 shell both ways, 9 only round (`fillet-spans-seam-and-rim`, `rounded-plate`,
`smooth-uprights`, `stadium-extrude`, `tangent-blend`,
`tangent-blend-retainer`, `thickness-under-a-fillet`, `pipe-tee`,
`shaft-coupler`), 3 only sharp (`fillet-past-a-hole`, `smooth-bar-root`,
`plate-stand`), 95 neither, and 12 abort the kernel with either join, the
five shells of a shell among them (on those the offset builder throws
`StdFail_NotDone` through the binding, which the worker's crash handling
reports as a kernel crash; the same with either join).
Where both build, sharp leaves up to 0.71 % more material, the square inside
corners, and takes the same time (medians 135 against 159 ms). Where only one
builds, the other's offset mostly fails to close: a round of the wall's radius
has no room on a fillet or a step narrower than the wall, and an intersection
join runs two faces past each other where a round would have turned. So round
stays the default; a step or fillet narrower than the wall takes
`corners: "sharp"`, a turned wall is `revolve`'s `wall`, and a bell blended to
tubes is its outside minus a cavity built the same way (docs/DSL_GAPS.md,
"hollowing a part with faces left open"). In September, over 144 parts, sharp
built none that round could not and lost 5; two of today's three are parts the
corpus gained in October, and `plate-stand`'s round offset aborts the kernel
today.

### A fillet built or refused by where the solid stood *(fixed 2026-12-23)*

`.fillet(3, ">Z")` on an 18 mm slab with 23 edges round its outline built in
31 s, or was refused with "contour 6: the kernel gave up on it without saying
why" and 0.1 mm as the largest radius that builds. Load had no part in
it: 200 fresh processes, eight at a time, gave one reply byte for byte. The
refused scripts also placed the filleted body a second time, 0.05 mm aside.

A move is pushed down to the primitives, so a body moved after its fillet is
filleted again where it stands. That is sound only if the kernel's answer does
not depend on the place, and it did, in two ways, wherever two fillets meet at
a corner that turns inwards. Five radii at 30 positions each, 33 of 150 sound:

| | what decided | what came out |
|---|---|---|
| the walk past the corner | each fillet is walked on over its faces extrapolated, 0.3 of its contour's length; a spline wall curls round out there, the walk stops where it turns square to the edge, and no polynomial follows the section into that point | refused, or a surface 0.3 mm off its section taken as good, by the last digits of where the walk stopped |
| the seam | a fillet's cylinder starts at U = 0, on its own seam, so a corner curve's first point reads as 0 or 2π by the sign of a rounding error | a face whose wire does not close, or a solid that runs into itself at the corner |

`vendor/occt-sys/patches/0018` fits such a walk again short of the point it
stopped on, and `0019` finds such a curve again with the seam turned away. Both
act only on a sweep or a curve measured to be off; every other is the one it
was. All 150 now build, with one volume per radius; at 3 mm that is
391151.82 mm³, the extrusion less the round's section swept along the outline
in closed form.

The 31 s were one sweep, the one ending on the fold: 151,266 sections looked up
in a linked list. `0017` keeps them in a map: 1.4 s, and the same reply byte for
byte. Most of what is left is the first fit of such a sweep, which still fails
before it is cut.

When a build is refused only sometimes, build it at ten offsets before looking
at load or a warm worker. A "largest radius" is always one that was built and
checked; a build out of time names the operation it was in and quotes none.

Held by `eval/cases/fillet-wherever-it-stands.json`.

## Rust/wrapper

- `offset_surface` **consumes `self`**. The fork adds `impl Clone for Shape`
  (cheap — `TopoDS_Shape` is a handle onto a refcounted `TShape`).
- `Shape.inner` is `pub(crate)` upstream, which is the *only* reason we forked.
  `opencascade-sys` already binds every OCCT call we needed.
- TypeScript: `isLineSegments` doesn't exist on the intersected three.js type.
  Use `isLine` — `LineSegments extends Line`.
- `Shape::write_stl` **re-meshed at 0.001 mm** — ten times finer than the
  0.01 mm the worker had just meshed at, so every face was triangulated twice
  and the second pass cost 1.1 s per filleted boss. Eighteen bosses spent the
  kernel's whole 20 s budget writing a file for a slicer, and the timeout blamed
  "an unknown operation". The writer now takes the tolerance; the worker passes
  the mesher's (`vendor/opencascade/PARCAD-CHANGES.md` has it). The CLI and the
  app no longer ask for that file at all: both write the welded viewport mesh
  themselves, binary, a sixth of the bytes and the same triangles on screen and
  in the slicer.

## One malformed tool schema hides the entire MCP surface

`probe_step_export` returned `Json<serde_json::Value>`. A `Value` has no schema,
so schemars emitted an output schema with no `"type"`, and a client that
validates `tools/list` rejects **the whole array** over one bad entry. Every
model saw no parcad tools at all, for a day, while the server went on answering
`tools/list` correctly to anything that asked it directly. Fixed in `c426c465`;
`every_advertised_schema_is_an_object` in `mcp.rs` is the regression, and it
covers input schemas too because a client validates the whole descriptor.

**`--mcp-config` cannot report it** — it says `connected` and swallows the parse
error. `claude mcp list` prints it, and `CLAUDE_CONFIG_DIR` keeps the probe out
of the real config:

```bash
CLAUDE_CONFIG_DIR=/tmp/probe-cfg claude mcp add --transport http parcad http://127.0.0.1:4344/mcp
CLAUDE_CONFIG_DIR=/tmp/probe-cfg claude mcp list
```

**From the field suite it reads as "no model can use these tools."** The tell is
uniformity: every trial failing the same way in both models and both arms, which
a real distribution does not do.

## A tools/list reply without `ttlMs` and `cacheScope` hides the surface too

Same symptom as the malformed schema above, different cause, found the same
way. Claude Code 2.1.268 negotiates MCP protocol 2026-07-28 and validates
every `tools/list` reply against a schema in which `ttlMs` (a number) and
`cacheScope` (`public` or `private`) are required; rmcp 3.1 leaves both off
the wire when unset. `--mcp-config` said `connected`, the model saw no
parcad tools, every field trial failed the same way, and curl saw fifteen
tools. `claude mcp list` did not show it either this time — only
`claude -p --debug`, in `~/.claude/debug/`, with `tools/list failed (Invalid
result …)`. `mcp.rs` now writes its own `list_tools` with both fields;
`the_tool_list_carries_a_ttl_on_the_wire` pins them.

Found beside it: the client truncates server `instructions` at 2048
characters and says so only in that debug log. Ours were 3511, and the
paragraph that fell off was the one about selectors.
`the_instructions_fit_the_client_window` holds the length.

## Protocol 2026-07-28 has no session, and refuses a request that acts as if it did

The other side of the same version, met writing `parcad call`. rmcp 3.1
serves 2026-07-28 statelessly (SEP-2567): there is no `Mcp-Session-Id`, and
every request after `initialize` must carry, in `params._meta`,
`io.modelcontextprotocol/protocolVersion` and
`io.modelcontextprotocol/clientCapabilities`, or it is refused with
"request _meta is missing". Every POST must also repeat its method in an
`Mcp-Method` header and, for `tools/call`, the tool in `Mcp-Name`
(SEP-2243) — the body alone gets "missing required Mcp-Method header". Both
rules are gated on the `MCP-Protocol-Version` header the client sends; the
older versions keep their session and want neither. `call.rs` in the CLI
speaks the new one only, and says so.

## A tool reply over 50,000 characters reaches the model as a 2 KB preview

Claude Code 2.1.273 counts a tool result's text in **characters, not bytes**,
and at **50,000** it stops handing the text to the model: longer than that,
the result is written to a file under
`~/.claude/projects/…/tool-results/` and the model gets a
`<persisted-output>` note saying `Output too large (NN.NKB)` with the first
2 KB. The KB there is characters ÷ 1024. A model with no Read tool — every
field trial, and any client that denies it — cannot open that file, so the
rest of the reply does not exist for it. Nothing fails: the call succeeds,
and the model works from whatever else it has.

Measured on 2026-09-16 with a one-tool stdio server returning `n` copies of
one character, asked once per `n` by haiku:

| text returned | reached the model |
|---|---|
| 49,000 × `x` | whole |
| 50,000 × `x` | whole |
| 50,001 × `x` | persisted, 2,368-character preview |
| 51,000 × `x` | persisted |
| 50,000 × `—` (150,000 bytes) | whole |
| 30,000 × `é` (60,000 bytes) | whole |

A second form hides a reply completely: `Error: result (61,261 characters)
exceeds maximum allowed tokens. Output has been saved to …`, with no preview.
Sonnet got it for the gears branch's 61,261-character `dsl` topic, where haiku
got the preview form, and sonnet got the preview form for a 53,601-character
reply. The client's token cap, `MAX_MCP_OUTPUT_TOKENS` (25,000 by default), is
the likely trigger; that is not measured. Handed the error, sonnet went looking
for PowerShell, Grep or Read in 10 of 12 trials.

For a tool that returns a struct through rmcp's `Json`, the counted text is
the compact JSON (`Value::to_string()`, non-ASCII unescaped), so a newline in
a document costs two characters and a quote costs two. `read_docs` was the
tool it hid: the `dsl` topic ran 58–62 KB on the gears branch, and in
`eval/field/how-close-to-the-involute.md` every trial got the preview, read a
seeded part's source instead, and graded LUCKY. `gotchas` was 53,601 on main.
`docs.rs` now serves any topic longer than `SECTION_BUDGET_CHARS` (12,000
escaped — the client limit is a ceiling, not a target) as its contents and then one `section` per call;
`every_reply_fits_in_what_a_client_shows` holds every reply under
`CLIENT_RESULT_LIMIT_CHARS`. Any other tool that can grow — a long
`list_entities`, a large probe — has the same ceiling. The field grader no longer counts such a call as
reaching its tool, and shows how many replies were hidden: field/README.md,
"A call is not a read".

evaluate_part and edit_part met it next, on parts in many bodies: the
plant-shelves session (2026-11-08..11) lost 9 of 32 of those replies to the
error form, the largest 87,631 characters, 64,610 of them `between_bodies`
listing 465 pairs of 31 bodies. `reply_budget.rs` now holds every such reply
under `REPLY_BUDGET_CHARS` (12,000, WRITING_FOR_MODELS rule 1): each list that
grows with the part is ranked problems first and cut at a cap — 6 bodies, 16
pairs, 4 printed bodies, 16 tag extents — and `<list>_unlisted`, right after
the list, counts what was cut and names the `bodies` or `tags` argument that
lists it. Past the caps the lists halve in tiers, detail first and a failed
check's evidence last, so any part fits. probe_part, list_entities and
measure_wall_thickness trim to the same budget and say what they left out. The
window still gets every pair; only the MCP reply is held.

### Halving every list for the longest one emptied the verdicts *(fixed 2026-12-15)*

A reply over its 12,000 characters halved all its lists together until it fit.
On a large assembly, 4,400 characters of print tricks and 2,300 of notes were
in no list, so every list was halved to nothing and the reply was still over:
it read `"verdict": "failed"` with no failed check under it. Three causes, each
fixed: tricks and notes are lists now; a `fix` repeated word for word is given
once and is `as above` after; and where the halving cuts what a verdict rests
on, the lists are cut further and then given back what fits, failures first
(`reply_budget::hold`, `EASED`). Five of the eight tricks were on reference
bodies, which nobody prints, and are not listed. Numbers a script worked out are
written to a millionth, in notes and in a check's own name: 4.5, where it was
4.4999999999999964.

## rmcp's `Json` widens an f32 to seventeen digits

A tool returning `Json<T>` is serialised through a `serde_json::Value`, text
block and `structuredContent` alike, and a `Value` holds every number as an
f64. An `f32` field that serde would print as `6.3` reaches the client as
`6.300000190734863`: list_entities' edges carried
`-51.60611343383789` for a centre, and its 60 edges were 11,765 characters.
Round such a field to f64 where the reply is built (`round_point`, as
`service::entity` does now); a comment there used to say f32 needed none.

## opencode 2.0.29 stalls before it starts an MCP server

Measured 2026-11-12 with `opencode run --standalone`: with any server under
`mcp` in `opencode.json` — parcad's `/mcp`, `parcad mcp` over stdio, or a
30-line stdio echo server — the run's `serve --stdio` child starts and then
logs nothing and never spawns the server, and no run of nine had answered
after 60–120 s; without
`mcp` the same command answers in 3 s. The v2 shape is `"mcp": { "servers":
{ … } }` (the top-level form is deprecated), and both shapes stall. Two more
traps on the way: `--format json` with a space prints the help, and `--auto`
before `--format=json` in one quoted argument does too. Its free models
(`opencode/…-free`) refuse any other client — "FreeUsageLimitError: Free
models work in OpenCode" — so they cannot be reached around it. No open model
has been put to the field suite for that reason.

## An MCP argument the host did not read was dropped, not refused *(fixed 2026-09-18)*

No request struct in `mcp.rs` carried `deny_unknown_fields`, so serde dropped
a field it had no slot for and the call went ahead without it. The coin-holder
session (docs/COIN_HOLDER_REVIEW.md, L4) asked `evaluate_part` for
`section: { axis: "x", offset: -38 }`: `offset` is not a field — `at_mm` is —
so the cut went through the middle of the part, and the model reasoned about
coin fit from that picture. The reply's resolved `section` said where the cut
really was, and nothing read it. A wrong measurement, not a retry, which is
the class of failure this file exists for.

Every request struct now refuses an unknown field, and `arguments::Args`
names the field that was meant (`offset` → `at_mm`) and the shape of the whole
argument, from the schema `tools/list` publishes, so the two cannot drift. The
same rule one layer down is `envelope::check_node`, which refuses a graph
field the host would silently drop. `eval/field/where-was-it-cut.md` measures
whether a model reads the refusal.

## A union of pieces that do not touch each other kills the fuse that joins them

`pipe()` builds a tube as runs and bend arcs and unions them. Assembled with
every arc first and the straight runs afterwards, OCCT **hung** on a two-bend
route and **segfaulted** on a three-bend one; assembled in path order — run, arc,
run, arc — the same route builds in milliseconds.

The fold is pairwise. Arcs at different corners are disjoint solids, so fusing
them first produces a compound of separate lumps, and the boolean that finally
bridges them has to resolve every contact at once; fusing along the chain means
each step touches what is already there. **The rule:** when unioning a chain of
shapes, union them in the order they touch. Cheap to get right and expensive to
debug, because the failure is a SIGSEGV three operations later.

## The MSI names a bundled file after its source, not its target *(fixed 2026-09-27)*

Tauri 2.11's WiX template writes each resource as `<File Source="…"/>` with no
`Name`, so Windows installs it under the source's file name and ignores the
target's. `vendor/opencascade/LICENSE` mapped to
`licenses/LICENSE_opencascade_LGPL_21.txt` was installed as `licenses/LICENSE`
on Windows only; once ParCAD's own `LICENSE` joined it in `licenses/`, `light.exe`
failed on two files of one name and the 0.0.11 tag built no release. The CLI
archives had the same collision in a `cp`, which kept whichever came last.
**The rule:** a resource keeps its own file name and gets a folder of its own
when that name is taken; `bundled_resources_install_under_their_own_names`
in `crates/parcad-cli/src/stdio.rs` holds it.

## A point classification next to a B-spline edge costs milliseconds *(fixed 2026-09-27)*

`BRepClass3d_SolidClassifier::Perform` asks whether its test ray passes through
an edge, and for every edge whose box the ray crosses it runs `Extrema_ExtCC`,
which on a B-spline edge is a global optimisation (`math_GlobOptMin`). Loading
the solid is not the cost, so `classify_points` does not help. Bridge detection
classified one probe per boundary *segment of the mesh*: on `blade-shade` the
ring's ceiling meets four fitted blades, the 0.01 mm mesh cut their outlines
into hundreds of segments, and the overhang pass took 11.7 s of a 20 s budget
on an M4 Max and all of it on CI, where it failed the 0.0.10 release. **The
rule:** probe per B-rep edge, never per mesh element; the count of exact
classifications must follow the geometry, not the tessellation.
`overhang::held_edges` does, and the case runs in 1.3 s.

## A coaxial torus groove in a cylinder segfaulted `UnifySameDomain` *(fixed)*

```js
cylinder(12, 14).cut(torus(11.5, 1))   // SIGSEGV, before OCCT 8.0.1
```

That is an O-ring groove, which is the shape a torus exists for. The **boolean
was fine** — the crash was in `unified()`, the `clean()` / `UnifySameDomain` pass
every result goes through to weld away imprint edges, and it died on the two
coaxial circular seams the cut leaves in the cylinder wall.

What did *not* crash, kept because it is how the next crash of this family gets
narrowed down:

| shape | result |
|---|---|
| `box(30, 30, 14).cut(torus(11.5, 1))` | fine |
| `cylinder(12, 14).cut(torus(20, 4))` — enters from the side | fine |
| `cylinder(12, 14).cut(cylinder(11, 20))` — coaxial, no torus | fine |
| `cylinder(12, 14).cut(torus(11.5, 1))` | **SIGSEGV** |

**Vendoring OCCT 8.0.1 fixed it**, and the `known_defect` marker came off
`eval/cases/torus-gland.json` — that marker working as designed rather than a
case being quietly relaxed. The case still runs, so the fix cannot silently
regress, and `examples/hydraulic-line.js` now carries the groove in a real part.
What that part cannot do is a *catalogue* gland: a torus cut is a circle in
section, and a standard gland is rectangular and wider than the cord. The blocker
moved from the kernel to the section — docs/DSL_GAPS.md, "arcs in a section".

## A release build of the app compiled the host three times

Measured on 2026-09-14, from an empty `target/`, running release.yml's cargo
steps in order on a 14-core M4 Pro (two runs each):

| | `tauri build` step | whole sequence |
|---|---|---|
| as it was | 213 s, 193 s | 326 s, 294 s |
| `crate-type = ["rlib"]` only | 143 s, 145 s | 225 s, 229 s |
| and the CLI in tauri's own cargo invocation | 81 s, 80 s | 191 s, 185 s |

Two independent causes. `parcad-app` declared `["staticlib", "cdylib", "rlib"]`,
Tauri's template default: the first two exist for iOS and Android, and on a
desktop build each is a full thin-LTO link of the whole app. And
`beforeBuildCommand` built `parcad-cli` in its own `cargo build` before tauri
ran another for `parcad-app`. Features unify per invocation, so the second saw
different features on `serde`, `libc`, `syn`, `tokio` and 94 more crates and
rebuilt all of them — and a later `cargo build -p parcad-cli` step rebuilt 93
again for the same reason.

CI now overrides `beforeBuildCommand` to the frontend alone and hands tauri
`-- -p parcad-app -p parcad-cli`, so one invocation builds both. The override is
CI's, not tauri.conf.json's: a plain `bun run tauri build` still has to produce
the `parcad` the macOS bundle carries, and `tauri dev` reads the same runner
configuration. Do not add a `cargo build -p parcad-cli` after it; assert the
binary exists instead.

### The push check compiled our crates three times

Found on 2026-12-24, by comparing `cargo … --unit-graph` for each step. The
`--no-corpus` lane tested a workspace without the OpenCASCADE crates, built the
CLI and the worker with `-p`, then ran the kernel's host tests over the whole
workspace. Each selection had its own features on crates.io packages, so each
compiled `parcad-core` again, and two of them `parcad-host`. Units left to build
at each step, after a commit's `--fast`:

| step | before | one selection |
|---|---|---|
| workspace tests | 461 | 499 |
| `parcad` | 1 | 1 |
| the worker | 56 | 4 |
| host tests with the kernel | 63 | 0 |

Every step of that lane now selects `--workspace --exclude occt-sys` and narrows
with `--bin`; `tools/build-worker.sh --with-workspace` is that selection for the
worker. The corpus had the same fault in release: `cargo run -p parcad-eval`
after `cargo build -p parcad-cli -p parcad-eval` compiled 20 units again, so the
gate runs the binary. A new step reuses a selection already there.

### A release bump compiled everything from nothing

Found on 2026-12-24. Every crate took `version.workspace = true`, and cargo
hashes a crate by its version, so after a bump none of our crates had a build to
start from, in any checkout. A push check right after 0.0.77 took 287 s, about
170 s of it compiling; the ordinary tests took 12 s.

Building every test after a bump, machine at load 37 to 76:

| who takes the release's version | |
|---|---|
| the two programs, and `parcad-core` by its build script | 39 s, 33 s |
| `parcad-core` alone, by its build script | 27 s, 25 s |

So every crate of ours stays at 0.0.0, and `crates/parcad-core/build.rs` reads
the number out of the root `Cargo.toml` into `envelope::HOST_VERSION`, which
everything else quotes. A bump then compiles as an edit to `parcad-core` does. A
release changes the files it did before, except `Cargo.lock`.
`packaging/check_plugins.py` fails when a crate takes the version again. Setting
it when a program starts would save the rest, and a program that forgot would
report the wrong version, so it is compiled in.

### A check started at low priority takes several times as long

Measured on 2026-12-24 on a 14-core M4 Pro at load 48, with other builds
running: the same 26 corpus cases, `parcad-eval --jobs 6`, alternated twice.

| started | wall time |
|---|---|
| plainly | 0.7 s, 0.6 s |
| under `taskpolicy -c utility` | 4.7 s, 4.5 s |

A whole gate under it was still in its corpus six minutes in, its workers at
6 to 28% of a core each, with 42% of the processor idle. Every child inherits
the clamp and none can lift it, so `git push` under `taskpolicy` clamps the
gate too. `tools/check-turn.py` refuses such a start and names the fix. The low
priority was for several checks at once, and only one of a kind runs now.

## A fit's reference was built from the part's cache

Found on 2026-09-17, and there since the warm worker (`fdd010e7`,
2026-09-14). `check_fit` builds the part and then the reference inside one
build-cache scope, and the memo of subtree keys that scope keeps is indexed by
node id and was filled by the part: the reference's node `i` was looked up
under the part's node `i`.

| `box(40,40,10).cut(box(20,20,20))` against | answered | right |
|---|---|---|
| `box(19.5,19.5,30)` | interfering by 12000 mm³: the plate, the part's node 0 | clear by 0.25 mm |
| the same `.at(0,0,0.001)` | touching: the 20 mm cutter, the part's node 1 | clear by 0.25 mm |

A cold worker answered the same: the part fills the cache in the same request.
It is a hit only where the part built that node at the same offset, so a
reference placed where the part built nothing came back right — the laptop in
`does-the-laptop-fit` read 0.5 mm on the old worker — and was then kept under
the part's keys. After fitting `box(40,40,10).cut(box(20,20,20).at(0,0,3))`
against `sphere(4).at(0,0,3)`, which answered correctly, the next
`evaluate_part` of `box(40,40,10).cut(box(20,20,20))` on that worker cut the
ball: 15774.534 mm³ and 7 faces for 12000 and 10.

A node id means something only in its own document. The scope now records the
document its memo belongs to, a node of any other document is built without the
cache, and `check_fit` builds its reference under a memo of its own
(`in_document` in `backend.rs`), so both are reused. Nothing had caught it
because nothing asked: no corpus case called `check_fit`, `between_bodies`
measures the bodies of one document, and the unit test called
`backend::check_fit` with no cache installed. `eval/cases/fit-in-the-holes.json`
now asks three references twice each on the worker that has just evaluated
the part.

## Parts are not in Documents

Found 2026-09-18: the pencil handed `~/Documents/parcad/bracket.parcad/part.js`
to Cursor, and Cursor answered `NoPermissions (FileSystemError)`. macOS guards
Documents, Desktop, Downloads and iCloud Drive per app (TCC). ParCAD having the
grant says nothing about the editor it hands a file to. That editor was
already running, launched from the Dock, so the read was its own. The same
wall stands in front of every agent, shell and launchd service that reads the
folder. So the folder is `dirs::data_dir()/parcad` — `~/Library/Application
Support/parcad` on macOS — which no app needs a grant for. The files are the
same plain files. Nothing moved an older folder over; one user, done by hand.

## ParCAD web: the host in a tab

Found building `crates/parcad-wasm-host` on 2026-09-17; docs/ARCHITECTURE.md,
"A third host: ParCAD web", is the design these constrain.

### QuickJS's stack check misfires under Emscripten, and then trips too late

With Emscripten's default 64 KB stack, every script failed with "Maximum call
stack size exceeded": QuickJS measures its depth against the stack it starts on,
and a stack that small puts the limit below address zero. The host links a
16 MB stack. Then the opposite failure: QuickJS's recursion nests several wasm
frames per JavaScript call on the *engine's* native stack, which runs out long
before the 16 MB shadow stack does, as a `RangeError` trap that leaves the
module's state unusable. Measured under Node 22, plain self-recursion:

| `set_max_stack_size` | what a runaway recursion gets |
|---|---|
| 64 KB | a clean exception at depth 162 |
| 256 KB | a clean exception at depth 654 |
| 512 KB | the engine's trap |

`script.rs` sets 256 KB on this target. In Chrome's worker the same runaway
recursion came back as QuickJS's clean refusal, not a trap; Firefox and Safari
are not measured. A script that recurses 650 deep builds on the desktop and not
in a tab, and says so in words.

### A tab's call runs twice when it needs the kernel, so it must ask before it writes

`page.rs` pauses a call at its kernel request by unwinding, and runs it again
once the page has the answer. Anything the call wrote before asking is written
again on the second pass. `save_project` used to snapshot and write `part.js`
and then build the thumbnail; its second pass then kept the *new* script as a
snapshot and reported that. It builds first now. A tool that
writes and then builds has the same bug in a tab only.

The second pass also names new scratch files, so an answer is matched to its
request with `step_path` and `stl_path` blanked, and a carried file is written
to the new request's path by what it is (the STEP, the STL), not where it was.

### A call that waits must hand the page its events first

`set_script` with `wait_s` waits for the window to report the new revision —
and the host worker delivered session events only when a call *finished*. So
the page heard of the edit only when some other call ended, which was the agent
chip's status poll four seconds later, and every `set_script` took 3.9 s. The
worker now delivers events before any call waits: 0.14 s, measured through the
relay with the window drawing the part.

### rmcp's HTTP service answers only a loopback `Host`

`StreamableHttpService` checks the `Host` header against an allow-list that
defaults to loopback, and answers anything else with 403 "Host header is not
allowed". The tab has no host name of its own, so `page.rs` builds every request
as `http://localhost/mcp` with `Host: localhost`, whatever the relay received.

Behind a tunnel or a reverse proxy the same check bites the other way: the
`Host` the host sees is the public name, so every request through the proxy is
that 403 while `curl` on the box works. `parcad serve --hosted` therefore
requires `--public-host NAME` and adds it to the list — loopback stays on it,
so the container's health check and a shell inside it still get through — and
the same name is the `url` the MCP status reports. The end-to-end test in
`http.rs` sends one request with a `Host` the list was not told and expects
the 403, so a change to the list's defaults fails there rather than on a server.

### rmcp opens every SSE reply with an empty event

rmcp 3.1's `StreamableHttpServerConfig::default()` keeps sessions and sets
`sse_retry`, so every SSE reply on a session begins with a priming event,
`data: ` with nothing after it, for a client to resume from. The MCP Python SDK
before 1.25 parses each event as JSON-RPC and fails the handshake on it ("Error
parsing SSE message"), while 1.25 and later skip it. Measured 2026-11-06 against
the hosted server: 1.22 failed, 1.25 and 2.3 connected. Nothing here resumes a
stream, so `mcp::transport` sets both settings that send it to `None`: the
service config's `sse_retry`, which primes the handshake, and the session
manager's `session_config.sse_retry`, which primes every reply after it. The
session stays, because the window's count of connected agents is kept per
session. `a_session_streams_each_reply_with_no_empty_event_before_it` in
`http.rs` holds it.

### claude.ai hides a JSON-RPC error from the model

A tool that refused by returning `Err(ErrorData)` reached the wire as a
JSON-RPC error. Claude Code puts its message in front of the model, so every
field round read the refusal and fixed the script. claude.ai and the Claude
phone app do not: the model sees "Error: the tool failed (unavailable)" and
nothing else. On 2026-11-06 a cut that missed its material came back that way,
and Opus told the user "ParCAD не отвечает" while the server was up and had
named the fix. `Parcad::call_tool` now turns every tool's refusal into a result
with `isError: true` and the message as its text, the form the spec gives tool
errors, and keeps the `kind`/`line`/`node`/`stage` under `_meta`, not in
`structuredContent`, which a client checks against the output schema. Only an
unknown tool stays a protocol error.
`a_refusal_reaches_the_model_as_a_tool_result_naming_the_fix` in `http.rs`
holds it.

### A script that does not build is an answer

Both directories count every result marked `isError` as a failed call, and in
the hosted totals of 2026-12-08 to 21 half of ours were `evaluate_part` saying
a script does not build: 177 of 354. The tool is asked exactly that, so since
2026-12-21 it answers `{ built: false, error }` as an ordinary result
(`unbuilt.rs`), as it already did for a failed check. ChatGPT quotes an
`isError` result inside a stack trace (below) and shows this one as it was
sent.

`isError` keeps its meaning, a call that did not do its job: a bad argument, a
project that is not there, a limit, a timeout, a kernel crash, a solid the
meshing backstops threw away, and any refusal from a tool that writes, where
an ordinary result would read as written. The totals count a script that does
not build as failed either way, `_meta["parcad/refusal"]` is on both, and
`parcad call` exits 2 on both.

Claude Code shows a model an ordinary result's `structuredContent` and drops
its text blocks, where it shows every block of an error. The offer to write to
the developer (`stuck`) is a block of its own, so a reply that opens with one
carries no `structuredContent`. docs/PERCEPTION.md §44 has the trials.

### ChatGPT shows a model a refused tool call as an exception

An `isError` result reaches a model in ChatGPT as `Script error:
INVALID_ARGUMENT: … RuntimeException: Error calling MCP tool:
[TextContent(type='text', text="…"), …]`, every content block quoted inside
a stack trace. The model still reads a refusal's numbers and fixes the script
from them; a request meant for the user, which Claude passes on from the same
result, it drops (docs/PERCEPTION.md §37). Nothing on the server changes the
wrapping of an error, and a tool with an output schema cannot answer a refusal
as a plain result, so say to ChatGPT only what a stack trace can carry.
`evaluate_part` has no output schema, and answers a script that does not build
as an ordinary result (above).

### A pasted image is a placeholder in the Claude apps

claude.ai and the Claude phone app do not load an image a reply links to from
another host: each `![view](https://…)` a model pastes is a black "Load image"
box the user has to tap, and on 2026-11-06 the tap opened a download sheet,
because renders were served as `attachment` (they are `inline` now). Those
clients draw open_project's part in 3D themselves, so a view carries
`markdown` only for a client that does not declare the viewer's media type;
`DRAWS_THE_PART` in `mcp.rs` carries that per call. Codex and Claude Code,
which declare nothing, still get the line, and `show-me-the-part` still
measures that they paste it.

### New page script against an old host module reads nonsense

Under `vite --mode web`, rebuilding the host module while a page is open
and letting the page reload can pair the new worker script with the module the
old one fetched. An argument added to an export then lands in the wrong slot:
`host_answer` read a pointer as a length, the reply packet "had 211936156 bytes
past its end", and the call asked the kernel again, forever. A production build
cannot mix them — both files sit under one content hash — and an unreadable
reply now ends the call with "reload the tab", but restart the dev server after
rebuilding either module.

### Two checkouts sharing one `CARGO_TARGET_DIR` overwrite each other

Cargo hashes a path dependency's artifacts by its path *relative to the
workspace root*, so a git worktree building into the main checkout's `target/`
writes the same files. Building the committed code for a benchmark that way
left the main checkout's `parcad-host` compiling against the worktree's
`parcad-occt` ("no `packet` in the root"). `cargo clean -p` the workspace
crates afterwards, or give the worktree its own target directory and reuse only
OpenCASCADE through `PARCAD_OCCT_PREBUILT`.

## `checks: [...]` on its own line is a label, and built a part with no checks

A Haiku 5.5 field run, the night "requirements first" shipped, wrote the
request's checks as a statement before `return part;`. JavaScript reads
`checks: [...]` as a labelled expression statement: legal, evaluated, and
discarded. The host built the part, reported no checks, and said nothing.

Every runner — the sandbox, the editor, `tools/run.ts`, `importPart` — now
refuses it through `__parcadLabelledPartKeys` in `dsl.ts`, which asks the
engine rather than reading the text: a label may not repeat inside the
statement it labels, so the script wrapped in `checks: { … }` compiles unless
it has a `checks:` label of its own, and renaming every other `checks` in turn
says which occurrence it is. Strings, comments, templates, regex literals and
object keys never trip it, because the parser that will run the script is the
one asked; a label inside a nested function is not found, by the same rule. It
costs two compiles of the source on a script without one — 15 µs on
JavaScriptCore and 75 µs in the QuickJS sandbox for the 55-line bracket, paid
once per source since the sandbox keeps results by it — and the editor
underlines the word through the same call. The list of keys is `PART_KEYS`; `brief` is a call, not a key, so
`brief: { … }` as a statement is the same trap and not yet caught.
`eval/cases/refuse-checks-as-a-label.json` holds the refusal.

## A hosted host: many accounts in one process

### A task-local does not cross `spawn_blocking`, and rmcp spawns every handler

The request's tenant is a tokio task-local that the auth middleware in
`http.rs` sets around `next.run(request)`. Two things lose it. `spawn_blocking`
runs on a thread with no task context, so a `blocking()` helper must capture
`tenant::current()` first and re-enter it inside with `tenant::scope`, which
both helpers do. rmcp serves every `/mcp` request on a task it spawns, so no
task-local set by any middleware reaches a tool body: the tenant also rides on
the request's extensions, and `Parcad::call_tool` reads it off the HTTP parts
rmcp hands each handler and enters it itself. A new `spawn_blocking`, or a new
`ServerHandler` method that reaches `service` without going through
`call_tool`, is where this comes back.

The symptom differs by mode, which is the trap. In a local process a request
outside every scope falls through to `local` and nothing is wrong. In a hosted
one (`tenant::require()`) `tenant::current()` panics: "a hosted request reached
the service outside tenant::scoped/scope: wrap the spawn_blocking". That panic
is deliberate — the alternative is one account's files in the operator's own
folder — and because `require()` is process-wide, the test for it runs its
panicking half in a child process.

### A hosted call holds its slots from its script to its reply

The build gate used to sit in `service::kernel()`, so a script spinning in the
sandbox, a render or a probe's perception held nothing, and one account could
keep every core busy. Admission now happens once per call, in
`Parcad::call_tool` and in `http::admitted` for `/api` (`limits.rs`), and the
call's slots ride to the blocking thread on `tenant::handoff()`, beside the
tenant, so they stay held until the work there ends even if the client hangs
up. Two things follow. A new `spawn_blocking` must carry the handoff, not the
tenant alone, or its kernel calls lose their slot. And a hosted kernel call
outside an admitted build is refused as a bug ("reached the kernel without a
build slot"): a new tool that builds belongs in `limits::BUILD_TOOLS`, which
`every_tool_is_classified_for_the_limits` holds against the router.

### A call over five minutes was answered with nothing *(fixed 2026-12-15)*

rmcp closes a session it has heard nothing in for 300 s, and a call still
running is nothing heard. `timeout_s` goes to 600, so a part that took longer
than five minutes ended in a 200 with no message in it: no error, no reply, and
the work thrown away as far as the client knew. A client on protocol 2026-07-28
has no session and never saw it. The session now outlives the longest call the
host allows (`session_idle_limit` in `mcp.rs`).

### An error with `structuredContent` fails an SDK 1.x client's schema check

The MCP TypeScript SDK 1.x (1.32.2, `Client.callTool`) validates a result's
`structuredContent` against the tool's output schema even when `isError` is
true, and throws "Structured content does not match the tool's output
schema" on a mismatch; 2.0 skips the check on an error. A limit's
`{ type, retry_after_seconds, limit }` block in `structuredContent` would turn
every limit reply on a schema'd tool into that protocol error, which claude.ai
shows a model as "the tool failed (unavailable)". So the block rides in
`_meta["parcad/limit"]`, as a refusal's details ride in
`_meta["parcad/refusal"]`, and the sentence in the text is what a model reads.

## The editor does not check the length of an array

`app/src/intellisense/analyzer.ts` drops any diagnostic whose cause bottoms out
in TypeScript's 2620 or 2621 — *"Target requires N element(s) but source may
have fewer"* and its opposite. Both mean the same thing: the compiler agrees the
element types are right and cannot prove how many there are.

A part is JavaScript, so it never can. `hull(points).map(([x, y]) => [x, y * k])`
is a `number[][]`, the DSL wants `[number, number][]`, and there is no
annotation a `.js` file can carry to say otherwise. Before the filter the seed
corpus produced ten of these and no other complaint at all — a checker that is
wrong on every shipped example is worse than no checker, because the first
squiggle a reader dismisses is the last one they read.

What survives is everything that is not about length: a string among the
numbers, a misspelt method, a missing argument, an option key that does not
exist, and a written-out `[0, 0, 0]` where two are wanted, which is code 2618
and still reported. `analyzer.test.ts` runs every part in `examples/` and
requires zero, and runs seven mistakes and requires one each.

## A part in somebody else's editor

`crates/parcad-host/src/editor_types.rs` writes `jsconfig.json` and a `.types/`
folder at the root of the parts directory, so the pencil in the titlebar opens a
file VS Code can hover. Three things about that file were each measured wrong
first:

- **`"include": [".types"]` does not work.** TypeScript will not walk into a
  directory whose name begins with a dot, and says nothing about it — the
  declarations simply resolve to nothing and every DSL name reads as undefined.
  It has to be spelt `".types/**/*"`. The folder stays dotted because
  `projects::walk` skips dotted entries, and a visible one would appear in the
  parts picker as a collection the user did not make.
- **`"moduleDetection": "force"` is load-bearing.** Left as scripts, every
  `part.js` shares one global scope, and the second part to write `const plate`
  redeclares the first. Twenty parts in a folder is twenty files of errors about
  each other.
- **`"checkJs"` is off, and stays off.** A part ends in `return`, which is an
  error outside a function body. The window's own editor compiles the document
  wrapped in one (`intellisense/part-file.ts`); a file on disk cannot be.
  Completion, hover and signature help need no wrapper, and they are the whole
  point of the file.

The declarations are generated from `script::surface()` — the DSL evaluated in
the sandbox — so they are the names `new Function` binds, not the names a parser
found. A `jsconfig.json` without parcad's marker comment belongs to the user and
is never replaced.

## The completion details panel is outside its parent

CodeMirror hangs `.cm-completionInfo` off the completion list as a *child*, and
then positions it entirely beside the list — parent right edge 361, panel left
edge 365, in the measurement that found this. Any `overflow: hidden` on
`.cm-tooltip` therefore does not trim the panel, it deletes it: the layout still
reports a sensible box and sensible text, and nothing is painted.

That is what makes it worth writing down. The panel was invisible for three
commits while a check that read `innerText` off the element reported it working,
because `innerText` cannot see a clip. `document.elementFromPoint` inside the
panel's own box is the test that finds it — it answered `CANVAS`, the viewport
behind.

So the radius is clipped on `.cm-tooltip-hover` and `.cm-completionInfo`, which
need it because a section rule is drawn past their padding, and never on the
list.

## The webview is not the browser you tested in

`requestIdleCallback` does not exist in WKWebView. It is in Safari, it is in
every browser this app is developed against, and it is not in the webview the
desktop app actually ships. Calling it unguarded in `ui/editor.tsx` threw
inside the editor's mount effect, which took the whole Preact tree with it: no
viewport, no parts picker, nothing but a titlebar and a report — because the
report's text comes from a path that had already rendered.

Three things let it through, and all three are worth keeping in mind:

- **Every check was a browser check.** The dev server, the production bundle
  served over HTTP, a second app instance read through Chromium — all of them
  render correctly, because all of them are not WKWebView. The failure needs
  the app's own window.
- **`tools/test-desktop.sh` was not in `tools/check.sh`.** Its own header says
  browser-only tests are "intentionally insufficient for this suite: its
  purpose is to catch failures in Tauri's WebKit host and IPC bridge" — and a
  nine-stage green gate said nothing at all about this.
- **The viewport spec asked what the viewport *knew*, not what it drew.**
  `bracket.e2e.mjs` projects an edge and hovers it, and passes perfectly while
  every mesh is invisible. `draws-the-part.e2e.mjs` renders the scene twice,
  once with the part hidden, and compares the frames; it needs to know nothing
  about the background or the theme, and a scene that draws everything except
  the part cannot satisfy it.

Before reaching for a browser API in the frontend, check it against WKWebView
rather than against caniuse's "Safari" column — the two are not the same
thing. Where one is worth using anyway, guard it and provide the fallback, as
`idle()` in `ui/editor.tsx` does.

## Bambu Studio 02.08.02 calls every plain 3MF "invalid config"

Bambu Studio 02.08.02.60 and .61 open any 3MF that carries no Bambu project
config behind a modal, "The 3mf file has invalid config, load geometry data
only": ours, Fusion 360's, the 3MF Consortium's own samples
([bambulab/BambuStudio#11927](https://github.com/bambulab/BambuStudio/issues/11927)).
`check_project_config` in their `Plater.cpp` failed any config without
`nozzle_diameter`, and a core-spec 3MF has no config at all. The geometry loads
intact; the dialog is the only effect. Upstream fixed the check in `926a61e`
and turned the dialog into a toast in `2ba84fc`, both in 02.08.03.66 and later.

Don't silence it by writing `Metadata/project_settings.config`. That is
Bambu's undocumented project format, which `threemf.rs` stays out of on
purpose, and a non-empty config is one Bambu goes on to load as settings.

### How slicers read a 3MF's colours and objects

Measured 2026-12-19 on three coloured bodies in one `printedTogether` and a
lid beside them, from `export_part`:

- **Bambu Studio 02.09.02.65** asks to "simplify colours", reads all four,
  maps each to a filament slot, and loads two objects: the tag of three
  parts in their places, and the lid.
- **OrcaSlicer 2.5.4** loads the same two objects and a filament per colour,
  but colours a whole object only: `bbs_3mf.cpp` keeps one colour per
  `m:colorgroup`, the last, and sets an object's extruder from its `pid`, so
  parts come in uncoloured. Hence a group per colour in `threemf.rs`; one
  group of four gave every object the fourth.

Both drop each build item to the bed alone, so stacked colours must be one
object of parts. Per-part colour in Orca would need Bambu's
`model_settings.config`, which `threemf.rs` stays out of (above).

## A smoothed three-edge corner is not even tangent

`smooth()` is a fillet with a different cross-section, built inside
OpenCASCADE's own fillet machinery (`vendor/occt-sys/patches/0006`), so every
part of a fillet it does not change is inherited, the corner construction
included. Where two smoothed edges meet at a vertex the two blends are
intersected, which is right. Where three meet, `ChFi3d` fills the corner with
its generic plate patch, and against curvature-continuous blends that patch
measures 2.8° off tangent with a curvature jump of 12.9/mm, on a solid
`BRepCheck` calls valid: the circular case's spherical corner, by contrast,
meets its cylinders at 8.5e-7°. The harness that measured it is described in
the patch's header.

So the kernel is not asked: `backend.rs` counts the selected edges at each
vertex before building and refuses a `smooth()` whose edges meet three or more
at a corner, naming the corner and the count, and says to `fillet()` those. The
same reasoning removed `.vertices().smooth()` from the language, since every
corner vertex of a solid is such a corner. After every `smooth()` that does
build, the angle and the step in normal curvature between each blend and the
face it was rolled on are measured along every rail, and the build is refused
above 0.05° or 1 % of 1/R; the number is the reply's `curvature_jump_per_mm`.
A G2 corner patch, an n-sided patch with curvature constraints, is the open
item in docs/NEXT.md.

## `Shape_faces_json` described the first solid only *(fixed 2026-11-09)*

The vendored `Shape_faces_json` walked the faces of the *first solid* in a
shape, while the mesher and `shape.faces()` number every face of it, so for a
body that is a compound of several solids (a union whose operands never met,
a boss floating over an open cavity) or a surface, `perceive::describe_faces`
returned fewer summaries than there are face numbers, and indexing the one by
the other read the wrong surface. The motion sweep learned this first: a base
whose boss did not touch it came back with no `plane` kinds past face 6, every
face was treated as curved, and the sweep spent its whole budget in the kernel;
it reads planarity off each face's own triangulation since.

In a part of several bodies the short list shifted every later body.
`Assembled::append` numbers faces by the shape's own count, and appends the
descriptions it was given, so after a body of four screws in one union each
face read the description 9 places on. In `plant-shelves-v4` three such bodies
put 27 between them: the chat viewer drew the eight cones last in the list with
no faces at all, since their numbers ran past the end of `faces`, and hiding
`pot4` hid the top of `soil`. The writer now walks the whole shape in the
mesher's traversal, with neighbours numbered the same way;
`every_meshed_face_is_described_in_its_own_body` in `serve.rs` holds it. One
measurement moved with it: overhang counts an undescribed face as not planar
and then builds no support, so `chamfer-through-a-tray-wall`, a floor and a
wall ring, reports its 1999.176 mm³ of support only now.

## A body after a reference body drew as the reference *(fixed 2026-11-06)*

`serve::Assembled::append` offset each body's face numbers by the part's own
face count, which leaves references out, so the body appended after a
`.reference()` body reused its numbers: in `hinged-box`, `object2`'s six faces
came back as 72–77, `object`'s, and `faces[78..83]` were never referenced.
Everything that reads a face by its number — window picking, regions and
materials, `face@N`, the chat viewer's per-body grouping — credited `object2`'s
triangles to `object`. Face numbers now run through every body, references
included (`BodySpan::faces` says so); the part's own counts still leave
references out. Two numbers, two jobs: don't fold them back into one.

## A drag on the chat viewer scrolled the chat on an iPhone

`touch-action: none`, which three.js's OrbitControls already sets on the
canvas, is advice to WebKit's own scrolling only. A host that holds the MCP
App's web view in a native scroll view — what the Claude iOS app behaved like
— lets that scroll view take every vertical drag that starts on the part: the
model turned *and* the chat moved. A touch the page cancels (`touchstart`/`touchmove`, non-passive,
`preventDefault`) is the only signal that reaches it: `app/src/hold-touches.ts`,
on the canvas and on the motion sliders. That is also why `Slider` reads
pointer events itself rather than wrapping a native range input, whose own
touch handling cancelling would switch off. Measured in a native harness on
the simulator: the same drag moved the chat 155 pt before, 0 after; a drag
that starts on the body chips still scrolls it, as it should. A touch that
lands while the chat is still coasting after a fling belongs to the scroll
view whatever the page does, so test drags from rest.

## The chat viewer's frame stopped growing

The ext-apps `App` reports the page's height with a `ResizeObserver` on
`<html>` and `<body>`; `style.css` gives both `h-full`, so their boxes are the
frame's and never change when content grows inside them. The viewer measured
428 px before its panel rendered and stayed there. `viewer.html` sets `h-auto`
on both, so the client is told the height the page needs.

## Claude's Code tab drew the chat viewer and forwarded no calls

**It forwards them now.** On 2026-12-24, Claude for macOS 19.56994.1, the page's
own `view_part` call brought the 3.2 MB photo scene of a 66-body part into the
panel. Its app holds back a reply over 4 MiB, and the page is told only "Claude
Code could not complete the call": a 13.7 MB scene, answered in 3.8 s, never
arrived. So a photo's scene goes in pieces of 3 MiB (`in_pieces.rs`), and a test
page that stands in for a chat has to refuse what the chat refuses. What follows
is why the mesh still rides in open_project's reply: an
older app, or another chat, may not forward.

Claude for macOS 6.28899.6, Code tab, parcad over stdio: the tab declares the
MCP Apps media type, reads `ui://parcad/viewer` and hands the page
open_project's result, so the reply said `shown_in_chat: true`. The page then
fetched the mesh with `callServerTool("view_part")`, and the tab answered that
call itself with "IPC not available for MCP tool call": an empty frame with the
error in red. Nothing on the server side ever saw the call.

So the mesh rides in open_project's own result, under `_meta["parcad/drawn"]`
(`{ error }` under `parcad/viewer` when the part did not build for it), and
`shown_in_chat` is true only when it went. Until 2026-12-24 a part over 768 KiB
went without it and without a word, so the panel kept the part before: now the
reply says so in `not_in_chat` and the page says it too. `view_part` is the fallback for a result that arrives
without `_meta`; a host that will not forward it — no `serverTools` in its
capabilities, a rejected call, or an error result that carries neither
`parcad/refusal` nor `parcad/limit` — gets a sentence instead of its error.
Each case was run against the real `viewer.html` behind the SDK's `AppBridge`.
The reply is 13 KiB (heat-sink) to 518 KiB (twisted planter) and the model's
text is unchanged, about 140 characters; a part the window or save_project
already built answers in 70–120 ms. In the Code tab itself, through the
installed 0.0.18 `parcad mcp` relaying to a 0.0.30 host, the twisted planter's
518 KiB reply drew both bodies on 2026-11-30. The page's
`ui/update-model-context` report reaches the model there too, through
`read_widget_context`, but only once the user has typed a message after the
card drew: a session driven only by another session's messages read nothing,
and in a chat the user typed into it read "drew 'spur-gears' for the user:
103.9 × 64.0 × 8.0 mm" from the hosted 0.0.31.

## The viewport showed linear colour *(fixed 2026-11-06)*

The outline pass made the viewport an `EffectComposer`: the scene rendered into
an 8-bit target and the outline `ShaderPass` drew it to the canvas. three
tone-maps and sRGB-encodes only what is drawn straight to the canvas, and the
outline shader did neither, so the canvas showed linear values: every colour
darker and greyer than asked for. The sky asked for `#e8ecf1` and showed
`#cbd1dd` (linear-shown-raw predicts `#ced6e0`); the parts' `#aeb8c6` showed
near `#6c7a90`. That was most of the "overcast" a phone saw in the chat viewer.

The beauty target is now half-float and an `OutputPass` comes last. The
workbench's colours had been tuned against the bug, so they moved with it: its
sky is now the colours it used to show, and Neutral tone mapping replaced ACES,
which desaturates. The backdrop goes through tone mapping with the rest of the
scene, and Neutral's toe sinks a dark grey to black, so `backdrop()` in
`viewport.ts` fills it with the inverse of the curve: it shows the colour the
look names. The silhouette pass is not antialiased; widening it stair-steps
every outline, so a look widens the kernel's edges (`LineMaterial`) instead.

## A swinging body's shadow fell on an invisible floor *(fixed 2026-11-06)*

The ground — grid and shadow catcher — lay at the part's lowest point as
drawn. A mechanism can carry a body below that: a key holder's lever swung
its hook 9.3 mm under the frame's bed, so the transparent shadow plane cut
across the lever and the hook's shadow fell on nothing. The window and the
chat viewer hand `Viewport.setTravel` every pose each body passes through
(`travelPoses` in `motion.ts`: every knot, turns stepped at most 2°), and the
ground goes under the lowest vertex any pose reaches. It stays put while the
mechanism plays, so at rest a part may stand above its shadow by that drop;
a floor that followed the pose would read as the part moving. The sun's
shadow covers the same swept box, or the swung body's shadow is clipped.

The same box left references out *(fixed 2026-11-08)*: shelves drawn among
`.reference()` walls got their ground 537 mm up, with the walls through it.
`layGround` now counts every drawn body; the camera still frames the part alone.

## A translucent wide edge beaded along every curve *(fixed 2026-11-09)*

A look that gives edges a width (the chat viewer's) draws them as
`LineSegments2`: one screen-space quad per sampled segment, with round ends.
Neighbouring quads overlap at every joint and three edges overlap at every
corner, so at the old opacity of 0.85 those pixels were blended two or three
times, and a curve came out as a row of dark beads on a grey line. Blending is
in linear light, which is why the beads stood out: one coat of 0.85 near-black
over a cream face lets about 40% of the face through once encoded to sRGB, two
coats about 2%. On a ring 2.5 device px wide the darkest pixel per column read
6–68 along the curve.

Both looks now draw edges opaque, where overlap cannot show. If a look ever
needs translucent wide edges again, give each one a stencil bit where it draws
and skip pixels already marked (bit 7 sits above the section caps' crossing
counts), so every pixel is blended once; that was measured to remove the beads.

## An edge drawn from its own samples dashes on a curved face *(fixed 2026-11-16)*

The viewport drew each edge through `Edge::approximation_segments`: points
0.1 rad apart on the exact curve, chosen with no knowledge of the mesh. The
mesh is cut to 0.01 mm. On a convex curve every chord of the line runs inside
the surface, and the mesh's shorter chords run nearer it, so between its
points the line lay behind the triangles: on the tp device's dial (R 36 mm) by
0.045 mm against the mesh's 0.005. A sharp rim hides this, because a chord of
it lies in the plane of the flat face beside it. A tangent edge between two
curved faces has no such face, the part's `polygonOffset(1, 1)` does not span
the gap on a face seen square-on, and the line came out as dashes: visible at
each sample, hidden between.

`serve::edge_curves` now draws an edge through the nodes the mesh itself put
on it, `Edge::polygon_on` (`BRep_Tool::PolygonOnTriangulation`), so every
segment of the line is an edge of the triangles on both sides. Where no face's
mesh carries the edge it falls back to the samples. The edge's key, id,
`length_mm`, `center` and `direction` still come from the samples, because
selection and `treatment_owners` key on them and a reported length must not
depend on the mesher. Over the seed parts and tp, 37 in all: 6125 edges, every
field but `points` unchanged, 2140 edges moved onto the mesh, 93 373 points
drawn before and 95 429 after.

Do not fix this kind of thing with a larger polygon offset: it lets edges on
the far side of a thin wall show through, and it still depends on the view.

## A smooth blend drew half of its boundaries *(fixed 2026-12-05)*

A slab over a squircle plan with `.smooth(1.5)` around its top drew short dark
stubs across the blend, each ending in a hook, and nothing along it. Neither
the mesh nor the depth test was involved: all 20 drawn edges ran through mesh
nodes, and on the GPU every one had the same pixel count with the depth test
on and off. The picture was already in the reply. The kernel wrapper
(`parcad_join` in `surfacing.hxx`, then `parcad_is_split`) leaves out
an edge whose two faces are one surface there, and compared their normals to
1e-6 rad, their mean curvature to 1e-6 relative and their pcurves to 1e-6 mm:
inside what a blend builder leaves behind. Of the smoothed slab's 24 blend
boundaries, measured at the three points the rule samples:

| boundary | n | turn | step in mean curvature | old rule |
|---|---|---|---|---|
| top / blend | 8 | 2e-13° | 2e-14 /mm | hidden |
| wall / blend, straight | 4 | 2e-13° | 2e-15 /mm | hidden |
| wall / blend, on a corner | 4 | 1.3e-4° | 2.9e-6 /mm, pcurves 2e-6 mm apart | drawn |
| join across the blend, between two of its pieces | 8 | 2e-10° | 2.9e-5 /mm | drawn |

The eight joins were the stubs and the four corner rails the hooks. A
`fillet()` drew the same eight joins (4.5e-6 /mm against its own step of
0.33 /mm at each rail), and a selector counted every one of them as an edge.

The tolerances are now the ones `smooth()` is already held to,
`SMOOTH_TANGENT_TOLERANCE_DEG` and `SMOOTH_CURVATURE_TOLERANCE` in
`backend.rs`: 0.05° of turn, and a step in mean curvature under 1% of the
larger of the two curvatures there. The pcurves may be apart by twice the
edge's own tolerance, and the Gaussian term is gone: two faces tangent along a
curve can differ only in how they bend across it, and the mean curvature
carries that. Over 211 corpus and seed parts that build, the relative
step of every edge under 1° of turn falls in two groups with nothing between:
round-off up to 4.8e-4, and real steps from 1.6% (a wash bottle's shoulder)
up. One seam at 0.59% on `plate-rack` is the only edge the rule hides between
them. Three parts draw fewer lines, `plate-rack` 488 to 470, `smooth-boss-root`
14 to 12 and `twisted-planter` 463 to 426, and no part builds differently.

What is left is drawn by how the faces meet. The same three samples that
decide a split say whether the faces stay within 1° of one tangent plane; a
second pass over the faces for it cost a third of a spur gear pair's
evaluation, whose flanks are large B-splines. Such an edge is `tangent` in
the reply, and a look draws it at a share of a crease's weight
(`SceneLook.edges.tangent`): fainter as a hairline in the window, narrower as
a wide line in the chat viewer, where a translucent line beads. So a fillet
shows its rails lightly and a smooth blend shows none, which is how the two
differ on the part.

`cargo run --profile iterate -p parcad-occt --features kernel --example
edge_continuity -- part.json...` prints the tally these numbers came from.
Rerun it before moving either tolerance: the two groups have to stay in
different cells.

## A server out of kernel time measures the rest of the pairs in the next call *(fixed 2026-12-01)*

A 24-body part on the hosted server failed evaluate_part twice with "the
geometry kernel was still measuring the clearance after 60s", and told the
model to pass `timeout_s (up to 600)`, which `Limits::hosted` caps at 60
without saying so. Its 276 body pairs were two thirds of its kernel time, the
reply lists 16 of them, and the server runs about ten times slower than an M4.
The retry failed the same way because a timeout kills the worker, and its
build and pair caches with it; the host keeps only what succeeded.

An evaluate now starts body pairs only within `PAIRS_SHARE` (three quarters)
of its kernel budget, counted from when the request reaches the worker
(`Pairs::Within`), and replies with the rest pending instead of being killed
mid-pair. Until every pair is in, the snapshot leaves `between_bodies` out
(all or none, as for the window) and the author's checks unjudged, since they
read the pairs; the print check reads none and is judged. The MCP reply opens
with `still_to_measure`, which says what is left out and to call again. The
next evaluate of the same graph finds the build in the host's cache and asks
only for more pairs, telling the worker which it already holds
(`FitPairs::known`), so a worker that lost the part carries on rather than
starting over. The door (save, export, a writing edit) refuses while the
checks are unjudged, with the count and "call again with the same
arguments". The chat viewer draws first (`service::evaluate_to_view`) unless
a motion check (`turns`, `slides`, `moves`, `pushes`) gives it a slider or a
fail mark that reads judged checks, and asks for 60 s, since nobody can pass
open_project a `timeout_s`. A part drawn first has its mesh's volume, which
reads a few mm³ off the exact one, so the viewer header says so in
`measuring` and the card shows the size alone. A timeout's advice is now
the host's (`service::said`): only the host knows the account's cap.

Measured on a local `parcad serve --hosted --limit kernel-s=4`, the cap scaled
to this machine, with `eval/scripts/knob-controller.js` (24 bodies, 1.3 s to
build and mesh, 4.4 s of pairs): 0.0.31 failed both calls at 4.0 s; now the
first call answers in 3.6 s with 202 of 276 pairs, the second finishes the
other 74 in 2.6 s, the third is a cache hit in 0.04 s, and view_part answers
a cold build in 1.0 s. The corpus case `knob-controller` measures every pair
again over three requests on workers that hold nothing and requires each to
equal the one evaluate's.

Field case `does-the-knob-sit-on-the-plate`, haiku, 4 trials an arm, on the
same host with an 8 s cap under `taskpolicy -c utility` (where this part takes
1.7 to 4.2 s to build and 8.5 s of pairs): 0.0.31 0/8 SOUND, six unable to
save and resending `timeout_s: 600`; now 8/8, each calling again on
`still_to_measure` or on the refusal and quoting the measured 245.09 mm².

A held pair is never pending: a worker that measured these shapes before
returns their pairs at any deadline. A test that needs pairs left over needs a
graph no warm worker in the process has built, or an uncached request.

## A hosted link served the last part exported, whichever it was handed out for *(fixed 2026-12-06)*

`export_part` wrote every export without a `filename` to `.exports/part.<format>`,
and a hosted reply's `url` is signed over the path alone. Two exports in one
account were therefore one path with two valid links, and the earlier link
served the later part: a lidded box exported as 3MF (1351 bytes), then a
flange, and the first link returned 166237 bytes of flange. Nothing failed —
the link verified, the file was a 3MF — and a `filename` given twice did the
same.

Where a reply carries a link, `service::keep_export` now writes the file under
a folder named for its bytes (the first 12 hex digits of their SHA-256), so a
path a link names is written once: the old link keeps fetching the old part
until it expires, a re-export of an edited project is a new path, and the same
file exported again is the same path signed afresh. The sweep removes the
folder with its last file. A local user has no link and keeps one flat file
per name, replaced by the newest export.

The default name is the project's, then the body's (`service::export_name`):
`lidded-box.3mf`, `lidded-box-lid.3mf`. A script sent whole has no name and is
still `part.<format>`; the tool's schema says so beside `filename`.
`a_link_handed_out_earlier_still_fetches_its_own_part` (`http.rs`) holds the
link, `an_unnamed_export_is_called_after_its_project_and_its_body` the name.

## A projection that finds no point throws, and Rust cannot catch it *(fixed 2026-12-09)*

`Face::normal_at` projects a point onto the face's surface with
`GeomAPI_ProjectPointOnSurf` and reads the parameters of the nearest hit. On
a fitted surface the search can fail to converge. `LowerDistanceParameters`
then throws `StdFail_NotDone`, nothing between it and `main` catches a C++
exception, and the worker aborts: the part came back as "the geometry kernel
crashed while reading the edge finish". A smooth loft through fitted outlines
with a revolved cap unioned into it was enough, and a model asked for a small
figure drew exactly that.

`normal_at` now asks `NbPoints` first and answers a zero vector. Every caller
already read a zero normal as "none here": the finish census skips the strip,
the overhang and step searches skip the edge, the teardrop search finds no
bore. `eval/cases/cap-on-a-fitted-loft.json` holds the shape.

The general rule: an OpenCASCADE query object that has an `IsDone` or an
`NbPoints` must be asked before any accessor, because the accessors throw and
the wrapper binds them as infallible.


## A cone standing on its base failed the print check *(fixed 2026-12-09)*

Every edge whose faces enclose under 60° of material is a feather, read at
0 mm, and a feather fails the print check. `cone(10, 2, 10)` has one all the
way round its base: 51° between the face on the bed and the wall leaning in.
So did a loft that flares at its foot. Neither could be saved or exported.

That edge is the outline of the first layer. The nozzle lays it as a whole
line and the material widens above it. `outlines_first_layer` in
`crates/parcad-evaluation/src/print.rs` leaves such a feather unjudged: the
seam is on the bed where it is sharpest (`Overhang::bed_level_mm`) and the
material rises from it at half the wedge, which is one face lying on the bed.
The same cone on its side or upside down still fails, and so does a wedge
turned thin edge up. `measure_wall_thickness` reports the edge as before.

## A sharp corner drawn in an outline failed the print check as a grazing cut *(fixed 2026-12-13)*

A plain five-pointed star, raised lettering with an M or a 2 in it, and engraved
lettering with almost any letter all failed the print check, so export and save
were refused: every point narrower than 60° is a *feather*, material thinning to
0 mm, and a feather was always read as a cut that grazed a feature. Engraved
`PUMP 2` failed twice more, on readings inside the sliver of plate the M's
notch leaves (a 0.145 mm "wall", and a ball under its foot that touched the
floor at 24°).

A slicer prints such a point as drawn, and stops where it narrows under its
line: nothing comes loose and no two spaces join. So the worker now tells a
corner one outline drew from two features that met (`ThicknessSample::corner`):
- *one outline*: some chain of makers from the face to the root is the same
  for both faces (`one_outline` in `perceive/corners.rs`). The first maker alone is not
  enough — two copies of one star cutter share it, and the wedge of plate
  where their pockets cross is an accident (it still fails).
- *a straight edge along an axis*, the seam's sharp stretch, or for a sliver
  whose sides do not meet, the cross product of its two contacts' normals.
- *a point*: the width across, square to the edge, read by lines
  (`RayCaster`) — for a feather from its seam to where it reaches
  `CORNER_TIP_WIDTH_MM` (0.3, the print check's floor), for a sliver walked
  both ways until it ends in a point one way and widens to the floor the
  other (`drawn_tips`); a web widens both ways and is not one. Any other
  reading within 0.3 mm of a tip's narrow stretch, seen along its edge, is
  that tip.

The print check flags such a corner, all of a body's in one line, when its
edge runs the way the body prints (within 1°) and the point lost is at most
`CORNER_MAX_TIP_MM`, 1 mm (`corner_in_plan` in
`print/drawn.rs`). Measured after: the
star, raised `PUMP 2` and engraved Latin, Cyrillic and digits all flagged;
still failed: a hole breaking 0.3 mm through a side (two makers), a drawn 6°
spike (3 mm of point lost), the star lying on its side (edges across the
layers), a 0.2 mm fin (a wall), and the crossing pockets of two copies.
`eval/cases/drawn-corner-tip` holds the point to its closed form, 0.15 / tan 20°
= 0.4121 mm for a 40° corner; `grazing-cut-is-not-drawn` and
`engraved-notch-is-drawn` hold the two sides of the rule.

### A colour running out failed the print check as a wall of 0 mm *(fixed 2026-12-20)*

Each body's walls were judged alone. In a picture printed in colours a wing
ends in a point against the back, and that read as material thinning to 0 mm:
12 of 19 bird drawings laid on a coaster failed, and a failed part has no 3MF.
The nozzle lays the other colour there, so the print is whole.

Judging a `printedTogether` fused into one body would answer it, and the kernel
refused 6 of 36 such fuses. So `perceive/beside.rs` asks of each thin place:
going out of one of its two sides, and never into air, is there room for a line
in another body of the object within 0.6 mm? `ThicknessSample::beside` names
that body and how thick it is there, looked for up to 0.8 mm. The print check
(`in_object` in `print/drawn.rs`) passes a place from 0.3 to 0.8 mm beside 0.8,
flags one under 0.3 mm beside 0.3 or more, and judges any other as before. A
`wall` check counts a place as thick as what is beside it.

What keeps real defects failing, each found by a part that slipped through:
- *a side, and not a foot.* A fin has its plate under it. The look out starts
  0.1 mm clear of the side's rims, and a knife edge is asked all along.
- *another colour, and not its own*, which is round the corner of any wall's root.
- *no air on the way*, past 0.06 mm; a slicer closes 0.098 mm itself.
- *a colour that gets printed.* A piece thin throughout, over 1 mm long, is
  never excused: none of it would be laid.

One body exported alone is judged alone (`Door::writing`): its file has no other
colour to fill in.

`eval/cases/colours-run-out`, `thin-beside-a-colour` and `edge-half-carried` hold
the two sides. A
colour 0.2 mm high all over, which a printer does lay as one layer, still fails.

`Object::inside_by_face` is why the worst of them costs 0.15 s and not 20: a
face says which side of the boundary a point is on, and the solid itself,
0.46 ms a question, is asked only where none can. They agreed on 35 831 points.

## A drawing is settled first

`svg()` used to build each colour as its shapes cut by every later shape over
them. The kernel refuses, or quietly loses, such a cut wherever two outlines
lie on each other, and drawn art is full of that: a beak that ends exactly on a
circle's rim, a border drawn twice with coordinates rounded to a hundredth.
Two more things in drawn art are no solid at all: a colour that touches itself
at a single point, and a tip whose two edges leave the corner the same way.

Since 2026-12-20 `app/src/svg-regions.ts` makes the drawing one map first, and
each colour is extruded from its own regions, with no cut between colours:
- every curve is split where it meets another; corners, crossings and the ends
  of shared runs within 0.01 mm of each other become one place, and two pieces
  between the same places become one border. Neighbours take the very same
  curve, so they touch and never interfere;
- the regions are walked over what is left, each asked once which shape is on
  top of it;
- a tip or a notch is squared off where it is 0.02 mm wide, a colour that comes
  to one place twice is parted there, and a seam under 0.05 mm wide is dropped;
- a run of straight edges that turns by less than 0.0003 rad is put on one
  line. The kernel welds faces that turn by less than 0.0001 and then reports
  the union as having lost one.

Moving a border for one colour and not its neighbour is the mistake to avoid:
half a micron of overlap reads as two bodies interfering. Every move is made on
the shared piece, before any colour takes it.

Looked at first: `path-bool` 1.0.5 (TypeScript) and `linesweeper` 0.5.0 (Rust)
both cut curved outlines, quickly and correctly, but keep outlines a few
microns apart as two, and leave points and tips as drawn. Through the same
kernel they built 7 and 3 of 17 bird drawings whole; this builds all 17.

### A control on a corner read as a crossing *(fixed 2026-12-20)*

Editors write a smooth corner as a cubic whose first control lies on the corner
itself. Such a curve sets off so slowly that, halved until its neighbour's
pieces are under the resolution, the piece after the corner's starts on the
corner to the last bit, and `section_crossing` took the two for a contact. Only
some coordinates do it. A contact within the resolution of a shared corner is
now that corner.
