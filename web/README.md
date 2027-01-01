# ParCAD web: the app in a browser tab

A static site where a visitor edits a ParCAD part in the real editor, and an AI
client can build parts in the same tab. Two WebAssembly modules in two Web
Workers stand in for the desktop's two processes: the kernel — the same
OpenCASCADE, patched the same way, running the native worker's
`parcad_occt::serve::run` — and the host, `parcad-host` itself: the service, the
MCP server, the script sandbox and the project folder. No server of ours runs
geometry and no account is needed; an agent reaches the tab through a relay
that only passes messages (`relay/README.md`). docs/ARCHITECTURE.md, "A third
host: ParCAD web", is the design.

## Build it

Pinned, and everything installed outside the repository:

| tool | version | from |
|---|---|---|
| Emscripten SDK | 6.0.9 | <https://github.com/emscripten-core/emsdk> (`./emsdk install 6.0.9 && ./emsdk activate 6.0.9`) |
| Rust | 1.101.0 (`rust-toolchain.toml`) with the `wasm32-unknown-emscripten` target | `rustup target add wasm32-unknown-emscripten` |
| Node | 22 | only to run the corpus against the build |

```bash
EMSDK=/path/to/emsdk web/build-kernel.sh          # OpenCASCADE, both kernels, the host
PARCAD_OCCT_WORKER=$PWD/web/node-worker.sh \
  cargo run -q --release -p parcad-eval                  # the corpus, against the wasm build
```

`build-kernel.sh` stages `vendor/occt-sys/OCCT` with `vendor/occt-sys/patches`
applied, configures it with the switches `vendor/occt-sys/build.rs` passes and
the toolchain in `occt-emscripten.cmake`, compiles only the toolkits
`vendor/opencascade-sys/build.rs` links, and then builds three binaries into
`target/wasm`:

- `node/parcad-occt-worker.js` + `.wasm` — the worker proper, under Node with
  the real filesystem, speaking the stdin/stderr protocol `host.rs` drives. That
  is how the eval corpus measures the WebAssembly build without a line of
  harness changed.
- `web/parcad-wasm.js` + `parcad_wasm.wasm` — `crates/parcad-wasm`, the kernel a
  page loads: a request packet in, a reply packet out, as the worker process
  answers a frame.
- `web/parcad-wasm-host.js` + `parcad_wasm_host.wasm` — `crates/parcad-wasm-host`,
  the host a page loads, built in its own cargo invocation so the kernel's
  `kernel` feature never unifies into it. QuickJS's bindings are generated
  against Emscripten's headers (`BINDGEN_EXTRA_CLANG_ARGS_wasm32_unknown_emscripten`,
  set by the script).

Measured on an M-series Mac: OpenCASCADE for wasm, 4651 translation units, 306 s
cold (469 s on 2026-09-17); the kernel's Rust half, 48 s; the host, 76 s cold
and under a minute after an edit.

**Relinking with another OpenCASCADE**, which LGPL-2.1 section 6 asks us to make
possible: `OCCT_SOURCE=/your/occt EMSDK=… web/build-kernel.sh`, then the
site build below. The patches in `vendor/occt-sys/patches` are applied to
whatever tree `OCCT_SOURCE` names.

## The site

```bash
web/prebuild.sh                 # record the first part (optional, and worth it)
cd app && bun install --frozen-lockfile
export VITE_PARCAD_RELAY=https://parcad-relay.ierehon1905.workers.dev   # relay/README.md
bun x vite build --mode web     # app/dist-web, for https://parcad.dev/app/
bun x vite build --config vite.viewer.config.ts --outDir dist-web   # the in-chat viewer
bun x vite preview --mode web   # or any static server, with the files under /app/
bun x vite --mode web           # the same, live, while editing the frontend
```

`VITE_PARCAD_RELAY` is the relay the site opens links through; without it the
connect panel says the build has none. For a local relay, `cd relay && bun x
wrangler dev --port 8787` and `VITE_PARCAD_RELAY=http://127.0.0.1:8787`; its
`PAGE_ORIGINS` already allows `localhost:1420` and `127.0.0.1:4173`. The viewer
build puts `viewer.html` beside the site, which the tab hands its host so a chat
client that speaks MCP Apps shows the part in 3D; a site without it offers no
viewer. Restart the dev server after rebuilding either module (docs/DEV_GOTCHAS.md,
"New page script against an old host module reads nonsense").

`prebuild.sh` evaluates the part ParCAD web opens first and writes the
result to `target/web/`, which the build ships beside the kernel. A
visitor then has the part on screen about 3 s after navigating, instead of
waiting out the kernel's download *and* a build — the ruled star planter it
opened on until 2026-12-29 took 5 s in a tab. Its mesh travels as Draco (`web/encode-draco.ts`, three's decoder beside
it): 0.36 MB where the same triangles are 9.95 MB of JSON, so the whole
recording is 0.6 MB against the kernel's own 6.3 MB. Draco quantises positions
to 14 bits of the part's extent — 0.006 mm here, finer than the mesher's own
0.01 mm — and carries nothing that is reported: every number on screen comes
from the snapshot, which is JSON and exact.

Nothing about it is a claim: the page draws the shipped build, says
"built before this page was served, rebuilding it here" while it does, and
replaces it with what the kernel in the tab measures for the same script. It is
offered only for that part, only unedited, and only once. Skip the script and
the site still builds; the first visit is simply slower. Re-run it whenever the
part changes — a recording for a script that has moved on is ignored, not
shown.

`PARCAD_WEB_BASE` changes the base path; `PARCAD_KERNEL_DIR` points at
modules built somewhere other than `target/wasm/web`. The build copies both
modules under `kernel/<content hash>/`, one hash over the four files, so a
deploy never pairs one build's JavaScript with another's module, and ships
`licenses/` (NOTICE.md says why).
`.github/workflows/web.yml` does all of this for every push to `main`, puts the
corpus to the WebAssembly worker, and builds the landing page in `site/` beside
it. A release deploys what passed to parcad.dev, or a dispatch by hand between
releases: the landing page at the root, this app at `/app/` (`site/layout.sh` lays
them out, `site/wrangler.toml` deploys them). A push that changes nothing the
geometry depends on takes the kernel that passed and measures nothing again.

What a visitor gets: 25 MB of files, of which the page itself is 1.2 MB of
JavaScript (361 KB gzipped) and paints before the kernel starts downloading. The
kernel is 19.7 MB, 6.4 MB as GitHub Pages gzips it. On a local static server the
first part is on screen 650 ms after navigation; throttled to 40 Mbit/s with no
compression it took 5.6 s, and at that speed the gzipped file is about 1.3 s of
it. Checked in headless Chrome and headless Firefox against `python3 -m
http.server` serving the files under `/parcad/` (Firefox: 350 ms of kernel time
for the bracket, the same 6822 triangles); not yet in Safari or on a phone.

On 2026-09-17, with the host added: the host module is 6.4 MB, 2.1 MB gzipped
and 1.5 MB with brotli, downloaded and started beside the kernel; the site is
34 MB of files before the first-part recording. The twisted planter's evaluation
in the tab, timed at each hop: the kernel worker's run and reply packet 6252 ms
(3.96 MB), handing that packet to the host 9 ms, and the host measuring it and
packing the mesh for the window 117 ms — work the kernel-only page also did, in
its kernel worker — for 6415 ms in all. Over a local relay, with the page
drawing every change, `evaluate_part` on a small part answers in 20–40 ms and
`set_script`, through to the window reporting what it drew, in 0.14 s.

**A visitor can** open any of the seed parts, edit them with the real editor
and op palette, see every change built by the exact kernel with the report,
section view, edge and face inspection, and the gold treatment-target preview;
look at it as a photo, traced on their own graphics card where the browser has WebGPU;
read refusals that name the fix; save parts, make new ones and folders, rename
and delete them, with snapshots, in that browser's storage; export STEP, 3MF and
STL as downloads; and give an AI client a link, after which it has the app's
own MCP tools on this tab — reading and editing what is on screen, saving
parts, exporting files to the visitor's downloads, and, in a client that speaks
MCP Apps, showing the part in 3D.

**A visitor cannot** keep parts as files or, without signing in ("Signing in",
below), see them anywhere but that browser, give a heavy part more than 60 s unless an agent asks for up to 600, reach the
tab from an agent while the tab is closed, or run two shared windows on one
session: the session lives in the tab, and a reload starts it again (a client
re-initialises on the 404 it then gets). Scripts the visitor types run in the
page as they do in the desktop editor; scripts an agent sends run in the host's
QuickJS sandbox, never in the page. Signed in, every script runs in a frame of its
own that reaches neither the page nor the network, since a part copied from
somebody's public link is a stranger's script (`app/src/part-apart.ts`).

`?copy=<link>` is where "Make my own version" on a shared part's page leads: the
app signs the visitor in if they are not, copies the part into their account and
opens the copy.

Parts the kernel-only page kept in IndexedDB (`parcad-playground`) move into
the new folder on the first visit, with titles, thumbnails, and the seed parts
the visitor had deleted staying deleted.

## Signing in

A site built with `VITE_PARCAD_ACCOUNT` naming a hosted ParCAD
(`https://mcp.parcad.dev`) offers a sign-in, and a tab that has signed in is the
window of that account: it lists, opens, builds, saves and exports the parts an
agent builds through the hosted server, from any browser. Nothing changes for a
visitor who does not sign in, and the parts a tab keeps in its browser stay
there and come back when the visitor signs out.

- **The page is an OAuth public client of the server's edge** (`edge/`,
  `app/src/account.ts`): it reads the server's metadata, signs in by
  authorization code with PKCE for the resource `/mcp`, and keeps the access
  and refresh tokens in that browser's `localStorage`. Where the server reads
  client metadata documents the page names itself by `oauth-client.json`,
  which the build writes beside `index.html`; on a loopback server it
  registers once instead.
- **The token opens the routes behind the window at `/mcp/api/<route>`**,
  which the edge forwards to the host's `/api/<route>` as the account. Under
  `/mcp` because a token is bound to that resource and what is below it.
- **Signed in, the host is the server.** The tab downloads no kernel, opens no
  relay link, and builds on the hosted box under the account's limits
  (docs/HOSTING.md, "Limits"). The window therefore builds what the visitor
  opens or edits and draws no thumbnail it would have to build for
  (`backend.buildsAreCounted`).
- **The list says what the server will do.** Its foot names the account, the
  examples the server gives every account are a folder of their own, and a
  part of the account's own carries the day it is deleted unless used, in the
  week before it.
- **The visitor's parts come along.** The page that returns from a sign-in
  copies the browser's own parts into the account (`backend.broughtParts`):
  what the visitor made or changed, each once, under the names they had or
  the next free ones, read from the tab's own host. An example nobody
  touched stays behind, since the account has its own, and so does a part
  already brought, which its owner may have deleted there since
  (`projects.partsToBring`). The part that was on screen opens, and the
  sidebar says how many came. A sign-in that ended brings back what was
  typed and not saved, into the same part.
- **An account is offered where the visitor has just done something it
  answers, and nowhere on its own.** Under the part's name after a save
  ("Saved in this browser only"), until the next edit; in the agent panel,
  beside the link to the tab, as the place an agent builds with no tab kept
  open; and as one quiet line at the foot of the parts list. Each goes
  straight to the server's sign-in page, as "Sign in" in the titlebar does
  (`engine.signInToAccount`): one press, with what it does in the tooltip.
  Nothing pops up, and nothing is asked twice.
- **Signed in, the entry is the user's address**, which the edge tells the
  page that holds the token (`GET /mcp/account`), and its panel gives the
  server, the address an agent connects to with a button that copies it,
  and the way out.
- **Signing in and out load the page again**, so the panel offers to save the
  open part first. `app/src/backend.ts` reads the sign-in once, as the page
  loads, and every call of that page goes to one host.

- **A hosted server may have an assistant of its own**, and the window then
  has an Assistant tab ahead of Code and Problems (`app/src/ui/assistant.tsx`):
  a signed-in person types what they need, a model the server pays for builds
  it through the same MCP tools any agent uses, as their account, and the part
  appears in the view as each step saves it.
  - A window with an assistant opens on that tab, unless the person chose the
    code there before (`state.chooseEditorTab`); an address ending in
    `#assistant` opens on it whatever was chosen. A window not showing the tab
    has a strip that brings it in front (`ui/assistant-invite.tsx`) until the
    person has pressed it, closed it or built a part by asking.
  - In a window as narrow as a phone the part is above the pane and the
    button is beside the field. Under the keyboard the window is laid out in
    what stays visible (`state.watchVisibleHeight`, steadied while the person
    types by `visible-height.ts`): iOS would pan the page
    up instead, taking the part off the screen. The titlebar and the
    conversation wait until the keyboard goes, so the part keeps the room.
  - A page nobody is signed in to has the tab too, when the server its
    account would be on says it has an assistant (`GET <server>/assistant`,
    which answers anyone). The press that would build leaves for the sign-in
    with what was typed (`Carried.ask` in `account.ts`), and the page that
    returns builds it (`assistant.watch`).
  - The window asks its host (`GET assistant`, `backend.assistant`) and draws
    the tab only where a host answers. The edge sends that route to the
    assistant's service (`ASSISTANT`, edge/README.md); the desktop host, a
    local `parcad serve` and a tab's own host have no such route.
  - The window draws nothing of the part itself. A job saves the part and
    opens it in the live session, which the window follows as it follows any
    agent, and `engine.settleSaved` marks it saved once the editor holds what
    the server wrote.
  - An account has one session for all its windows, so a request first puts
    the session on the part it was typed over (`engine.holdOpenPart`), and
    `settleSaved` takes an edit from the saved file when the session did not
    bring it. A stream silent for 45 s is opened again (`account.eachEvent`):
    a phone that slept holds one that never ends.
  - Each part has its own conversation (`assistant-log.ofPart`): the requests
    typed over it and the ones that wrote it. It follows the part to a new
    name or folder and goes with it to the trash.
  - The assistant's service keeps no conversation, so each request takes the
    last six exchanges about its part along (`assistant-log.recent`). A job may
    end with one question and two or three answers: pressing one sends it as
    the next request, and only the newest question can be pressed.
  - The conversation is kept in the browser until the person signs out, with
    the job of a request still being built, which the page that loads again
    follows from its first event. With nothing to say who is signed in, it is
    left as it is and neither shown nor dropped.
  - What is left of the free allowance reads as parts, and on a phone only
    once three or fewer are left. When it is used up, or
    the assistant does not serve the person's region, the field is not drawn:
    the reason is, with the address their own AI connects to.

Deploy the edge before a site that signs in: an older edge answers
`/mcp/api/…` with the host's 404. The site's address is in two places that
must agree: `PARCAD_WEB_ORIGIN` and `PARCAD_WEB_BASE` when the site is built
(`https://parcad.dev` and `/app/` unless set), and the edge's
`BROWSER_CLIENTS` (`edge/wrangler.toml`).

To try it on one machine: a hosted host, the edge in front of it with the
test sign-in, and the site pointed at the edge. `$K` holds an Ed25519 pair as
`edge/README.md`, "To deploy", describes it (`edge.key`, `edge.pub`).

```bash
parcad token new operator --tokens $K/tokens
parcad serve --hosted --tokens $K/tokens --tenants-dir $K/tenants --port 4398 \
  --public-host http://127.0.0.1:8788 --edge-key $K/edge.pub --edge-origin http://127.0.0.1:4398
(cd edge && bun x wrangler dev --port 8788 --ip 127.0.0.1 --var TEST_SIGN_IN:1 \
  --var PUBLIC_HOST:http://127.0.0.1:8788 --var ORIGIN:http://127.0.0.1:4398 --var EDGE_KEY:$(cat $K/edge.key))
(cd app && VITE_PARCAD_ACCOUNT=http://127.0.0.1:8788 bun x vite --mode web)
```

## What had to change for WebAssembly

- **Exceptions are native Wasm EH** (`-fwasm-exceptions`), because Rust's
  `wasm32-unknown-emscripten` target unwinds with it and the two must agree for a
  `Standard_Failure` to reach the fillet boundary's catch. Every refusal case in
  the corpus refuses with the same words. JavaScript-based `-fexceptions` would
  mean a nightly compiler and a rebuilt standard library (`-Zemscripten-wasm-eh=false`),
  and it is the slower and larger of the two. The encoding is Emscripten's
  default legacy one rather than `exnref`, which browsers have run since
  Chrome 95, Firefox 100 and Safari 15.2.
- **`OCC_CONVERT_SIGNALS` is undefined**: its `setjmp` inside a Wasm-EH `try`
  made clang emit a function V8 refuses. Nothing in parcad installs the signal
  handler it serves, and wasm has no signals. docs/DEV_GOTCHAS.md has this and three
  other build traps found here.
- **Single-threaded.** OCCT is built without TBB, and the worker never asks
  BRepMesh for parallelism, so there is no `SharedArrayBuffer` and no
  cross-origin-isolation header to need — which GitHub Pages cannot send. It is
  also why the host cannot block on the kernel and pauses its calls instead
  (docs/ARCHITECTURE.md).
- **The host's QuickJS gets a 256 KB stack limit**, because under Emscripten the
  engine's own stack runs out first (docs/DEV_GOTCHAS.md).
- **Memory** grows from 64 MB up to the 4 GB wasm32 ceiling; the shadow stack is
  16 MB because OpenCASCADE recurses deeply.

## Why this and not a ready-made OpenCASCADE for the web

| option | what it is | why not |
|---|---|---|
| [opencascade.js](https://github.com/donalffons/opencascade.js) | Emscripten build of OCCT 7.x with Embind bindings for JavaScript | parcad's kernel is 4,600 lines of Rust against its own wrapper and two OCCT patches; using it means rewriting `backend.rs` in JavaScript, a second definition of every operation, on an older OCCT |
| [replicad](https://github.com/sgenoud/replicad) | a TypeScript CAD library shipping a trimmed OCCT wasm, now OCCT 8, in a no-exceptions build (19 MB) and a native-Wasm-EH build (22 MB) | the same rewrite; its with-exceptions build is the evidence that native Wasm EH is the affordable way to keep `Standard_Failure` catchable |
| [occt-wasm](https://github.com/andymai/occt-wasm) | OCCT 8.0.1, `-fwasm-exceptions`, `-flto`, `wasm-opt -O4`, ~4.5 MB brotli, structured errors | a TypeScript API over OCCT again; its size is what this build lands at too (4.3 MB brotli) without LTO |
| CascadeStudio, bitbybit | editors built on opencascade.js | products on the first row, not a kernel to reuse |
| CadQuery / build123d on Pyodide | OCP (pybind11 OCCT) under Pyodide | a Python runtime and its own OCCT build to carry, for none of parcad's code |
| **this** | OCCT and parcad's own Rust compiled together by Emscripten for `wasm32-unknown-emscripten` | one definition of an evaluation, the patched kernel, and the corpus runs against it unchanged |

`wasm32-unknown-emscripten` rather than a C++-only module with Rust on
`wasm32-unknown-unknown`: the cxx bridge, the `cc` crate and OCCT all compile
with emcc as they do natively, and Rust's standard library on this target
already unwinds with Wasm exceptions. Threads were left out rather than served
through a `coi-serviceworker` shim, because nothing in the worker is parallel.

## Is it the same kernel? The corpus says so

`PARCAD_OCCT_WORKER=web/node-worker.sh cargo run -q --release -p parcad-eval`:

```
113 passed, 0 failed, 0 skipped, 0 known defect(s)     # 67 s; native 27 s
```

Every numeric difference between the two builds was found by recording the whole
corpus with `--update` under each and diffing the files. Faces, edges, curves,
bodies, voids and watertightness are identical in every case; so is every
refusal. Only numbers read off the tessellation move:

| case | volume | area | triangles |
|---|---|---|---|
| bent-tube | +0.0001% | +0.0000% | 5002 → 5006 (+0.1%) |
| blend-runs-off-the-edge | -0.0000% |  | 4218 → 4208 (-0.2%) |
| cast-foot | -0.0002% | +0.0000% | 3582 → 3756 (+4.9%) |
| circle-section-ring | +0.0024% | +0.0011% | 21066 → 21106 (+0.2%) |
| curve-edges-by-kind | +0.0001% |  | 6676 → 6830 (+2.3%) |
| device-body | +0.0000% | +0.0000% | 12244 → 12380 (+1.1%) |
| domed-revolve | +0.0000% |  | 5470 → 5472 (+0.0%) |
| drafted-boss |  |  | 340 → 356 (+4.7%) |
| ellipsoid | +0.0019% | +0.0025% | 26884 → 27926 (+3.9%) |
| enclosure | +0.0000% | +0.0000% | 3976 → 3984 (+0.2%) |
| helical-groove | +0.0034% | -0.0004% | 8454 → 8526 (+0.9%) |
| helical-spring | -0.0058% | -0.0026% | 61408 → 62958 (+2.5%) |
| left-hand-hook | +0.0117% | +0.0018% | 13456 → 13516 (+0.4%) |
| loft-frustum |  |  | 3764 → 3868 (+2.8%) |
| loft-smooth | +0.0009% | +0.0000% | 7174 → 7124 (-0.7%) |
| offset-box | +0.0000% | +0.0001% | 3468 → 3484 (+0.5%) |
| parabola-bezier | -0.0043% |  | 450 → 440 (-2.2%) |
| pipe-tee | -0.0000% | +0.0000% | 12376 → 12684 (+2.5%) |
| plate-stand | -0.0001% | +0.0000% | 155700 → 156600 (+0.6%) |
| re-entrant-loft |  |  | 634 → 2240 (+253.3%) |
| revolved-fillet-shoulder | +0.0003% | +0.0004% | 4170 → 4204 (+0.8%) |
| screw-top-jar | +0.0001% | +0.0000% | 13858 → 13754 (-0.8%) |
| section-m10-bolt-and-nut | +0.0003% | +0.0000% | 21872 → 21736 (-0.6%) |
| spiral-horn | +0.0016% | +0.0007% | 61130 → 61666 (+0.9%) |
| square-coil | +0.0001% |  | 6348 → 6972 (+9.8%) |
| swept-stadium-bend | +0.0022% | +0.0008% | 3662 → 3692 (+0.8%) |
| tapered-strand | +0.0037% | +0.0007% | 29856 → 30072 (+0.7%) |
| thread-bolt-and-nut |  |  | 17622 → 17378 (-1.4%) |
| thread-m8-20-turns | -0.0000% | -0.0001% | 31368 → 30988 (-1.2%) |
| thread-m8-3-turns |  |  | 5064 → 5008 (-1.1%) |
| thread-m8-8-turns | -0.0001% | -0.0003% | 12854 → 12648 (-1.6%) |
| torus | +0.0100% | +0.0027% | 21574 → 21798 (+1.0%) |
| twisted-loft | -0.0030% | -0.0164% | 3988 → 4132 (+3.6%) |
| untitled2-v1 | -0.0000% | +0.0005% | 284564 → 285100 (+0.2%) |
| untriangle-v3 | +0.0100% | -0.0146% | 12688 → 13200 (+4.0%) |
| wash-bottle | +0.0004% | +0.0001% | 148748 → 149566 (+0.5%) |

Plus bed contact on `ellipsoid` (−0.22%) and `untriangle-v3` (+0.54%), both
inside the tolerances their cases already carried for GCC on x86_64, and 0.001 mm
of size on `helical-groove` and `left-hand-hook`. The 77 other cases record
identical numbers.

These numbers predate vendor patch 0003, which changed where the mesher
samples a B-spline face and so every triangle count above that it touches;
the WebAssembly corpus has not been recorded since.

One case needed a tolerance: `re-entrant-loft`'s triangle count, whose planar
walls mesh to two triangles natively and a few hundred here, with volume, area
and topology exact in both. Its `why` says why, and docs/DEV_GOTCHAS.md, "A planar
wall meshed two ways", has the instrumented trace behind it.

## How big, how fast

| | raw | gzip -9 | brotli -11 |
|---|---|---|---|
| `parcad_wasm.wasm` (what a browser downloads) | 19.67 MB | 6.33 MB | 4.30 MB |
| `parcad-wasm.js` (Emscripten glue) | 69 KB | 20 KB | 18 KB |
| native worker, arm64, for scale | 29.9 MB | 11.2 MB | 7.6 MB |

`wasm-opt -Oz` over Emscripten's `-O3` link saves 5.6% raw and 2% gzipped and
makes the brotli file larger; not used.

One cold build per process, median of five, the same request to each build:

| part | native build / mesh / wall | wasm build / mesh / wall |
|---|---|---|
| `examples/bracket.js` | 57 / 8 / 85 ms | 184 / 32 / 309 ms |
| `examples/plate-stand.js` | 2800 / 342 / 3302 ms | 3960 / 750 / 4995 ms |
| `examples/screw-top-jar.js` (threads, two bodies) | 326 / 125 / 2066 ms | 1247 / 234 / 5739 ms |

Under Node, wall time includes starting the runtime and compiling the module.
In headless Chrome, the bracket's first build in a fresh worker reports 263 ms
of kernel time against the native host's 133 ms, and its snapshot is equal to
the native host's in every field but that one.

A refusal whose number comes from a wrong solid can differ: `box(10,10,10)
.edges(">Z").fillet(8)` returns a shape reaching 4.86 mm outside its box natively
and 4.70 mm in wasm. Both refuse with the same fix — the largest radius measured
to build, 4.75 mm, is the same.
