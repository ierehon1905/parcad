<h1 align="center">ParCAD</h1>

<p align="center">
  <strong>Ask Claude for a part. ParCAD makes sure it fits before you print.</strong><br />
  Free, open source CAD that AI models drive. Claude writes the part as code, an exact
  kernel builds it, and every build is measured: the sizes you asked for, the walls,
  a hinge swung through its whole range. Then export 3MF for your slicer, or STEP.
</p>

<p align="center">
  <a href="https://claude.ai/customize/plugins/id/e19acf47-0fdd-4672-9187-24df2ddd174d%40anthropic-plugin-directory?via=directory"><img alt="Add to Claude, from its plugin directory" src="https://img.shields.io/badge/Add_to_Claude-plugin-1f2328?style=for-the-badge"></a>
  <a href="https://parcad.dev/app/"><img alt="Try it in your browser" src="https://img.shields.io/badge/Try_it-in_your_browser-2f81f7?style=for-the-badge"></a>
  <a href="#install-it"><img alt="macOS and Linux: Homebrew" src="https://img.shields.io/badge/macOS_%26_Linux-Homebrew-fbb040?style=for-the-badge&logo=homebrew&logoColor=white"></a>
  <a href="https://github.com/ierehon1905/parcad/releases/latest"><img alt="Windows and Linux downloads" src="https://img.shields.io/badge/Windows_%26_Linux-download-57606a?style=for-the-badge"></a>
</p>

<p align="center">
  <a href="https://parcad.dev">Website</a> ·
  <a href="docs/GETTING_STARTED.md">Getting started</a> ·
  <a href="https://github.com/ierehon1905/parcad/releases">Releases</a>
</p>

![Claude, in a chat, adds a snap latch to an SD card box whose lid prints in place, while ParCAD builds and checks it beside the chat](docs/images/demo.gif)

*Claude adds a snap latch to an SD card box with a lid that prints in place. ParCAD builds
it on an exact kernel, swings the lid shut and checks the latch actually catches.
[Full video](https://youtube.com/shorts/orbZTZztxEY).*

**Status: 0.0.76, experimental.** Made by Leon Minasian and Maging Studio, and the DSL
still moves. Every operation is checked against measured geometry
([eval/cases/](eval/cases/)), but none of it has had the years of abuse that make a
CAD kernel trustworthy. Measure a part before you machine it.

Start here: [Getting started](docs/GETTING_STARTED.md), five minutes in a browser
tab. Or [install ParCAD in ChatGPT](https://chatgpt.com/plugins/plugin_asdk_app_6afa3e76a9a481919a4854e2446d5801),
or give any other AI one URL, `https://mcp.parcad.dev/mcp`, and sign in with
GitHub or Google: [details](#use-it-from-an-agent).

![A bracket built by the script below, in the parcad viewport](docs/images/bracket.jpg)

```js
const plate = box(80, 60, 8).tag("plate");
const wall = box(8, 60, 40).at(-36, 0, 20).tag("wall");

const body = union(plate, wall, { blend: 6 });          // the blend is the fillet
const drilled = body.cut(...grid(2, 2, 36, 40).map(([x, y]) => cylinder(3, 32).at(x, y)));

return drilled
  .edges({ curve: "circle", role: "hole", adjacentTo: { faceNormal: "+z" } })
  .expect({ count: 4 })                                  // a build error, not a surprise
  .fillet(0.8);
```

You never name an edge by index. You describe it — *the circular rims that open
onto the top face* — and the description still works after you move a hole.

![Fillet, chamfer, blended union, intersect, loft, sweep, helix, revolve, shell, draft, polar pattern and mirror, each built by the exact kernel](docs/images/features.png)

## One graph, one exact kernel

Your script builds a small JSON graph, and an exact kernel reads it —
OpenCASCADE: real faces and edges, STEP export, and a refusal rather than an
approximation when it cannot do something faithfully. The graph is what keeps
today's script working after tomorrow's kernel swap.

Every kernel returns valid-looking wrong answers somewhere, OpenCASCADE and
NVIDIA's newly open SMLIB included. ParCAD carries thirteen patches to OpenCASCADE
8.0.2 for the cases its parts ran into, and checks each build itself after the
kernel reports success.

![Three cases on stock OpenCASCADE 8.0.1, NVIDIA SMLIB 1.0 and ParCAD: sixteen beads fused on a sphere, a union with its mirror, and a round where a disc meets a plate as wide as itself](docs/images/kernels.png)

![The same manifold block cut open on a plane, cut faces in orange](docs/images/manifold-section.jpg)

Parts get measured, not assumed — volume, wall thickness, whether two bores
actually meet. An agent gets the same numbers over MCP, with no screen to look at.

And when it does look, it gets pictures made for reading: views that share one
scale, sections through the inside, and every surface coloured by the tag that
built it.

![What an agent is shown: four views at one scale, two sections, and faces coloured by tag](docs/images/agent-view.png)

It is aimed at small mechanical parts — brackets, flanges, manifolds, heat sinks,
the things you print or machine one of. [examples/](examples/) has thirty-five.

## Why not CadQuery, build123d or OpenSCAD

Those are good, and much older. Three differences. Selectors are *descriptive and
checked* — `.expect({ count: 4 })` turns a selector that silently started
matching three edges into a build error, which is the failure mode that makes
code-CAD fragile. What you see, what you measure and what you export come off
one exact B-rep, so the preview and the STEP file are one model, not two
projects. And measurement is an output rather than something you eyeball,
which is what makes the MCP surface real instead of a wrapper.

## Install it

With Homebrew, on macOS or Linux (Linux from 0.0.6), which installs the host
and no window:

```bash
brew tap ierehon1905/parcad
brew trust ierehon1905/parcad
brew install parcad
```

Then [add it to your agent](#use-it-from-an-agent), which starts parcad when it
needs it. To use the app yourself, run `parcad serve` and open
<http://127.0.0.1:4242> — the whole app is there, in your browser.

Nothing on the Homebrew path is quarantined. The same `parcad` is the headless driver
(`parcad part.js`), and a client of the running host: `parcad tools`
lists what an agent can call over MCP and `parcad call <tool>` calls it from
a shell.

Or the desktop app, from
[Releases](https://github.com/ierehon1905/parcad/releases):

| platform | download |
|---|---|
| macOS, Apple silicon | `ParCAD-aarch64-apple-darwin.zip` — unzip, drag to Applications |
| Linux x86_64 | `.deb` or `.AppImage` (also on [AppImageHub](https://appimage.github.io/ParCAD/)) |
| Windows x86_64 | `.msi` or `-setup.exe` (a winget package is waiting for review) |

Each platform's build measures the whole eval corpus with the worker it ships
before it is uploaded. The Mac app is not notarised yet, so macOS refuses it the
first time: run `xattr -dr com.apple.quarantine /Applications/ParCAD.app` once.
The Windows installer is not signed yet: SmartScreen warns, *More info*, then
*Run anyway*. Every
platform also has a `parcad-cli-*` archive — `parcad`, its worker beside it and
the seed parts — for running the host without a window. Keep the two binaries
together.

## Build it

macOS, Linux and Windows. Day-to-day development is on macOS; the release
workflow builds and measures on all three, and Linux on arm64 builds too.

You need [Rust](https://rustup.rs/) (the toolchain is pinned; rustup honours it),
[Bun](https://bun.sh/), CMake, a C++ compiler, `patch(1)` and Python 3.11+. A
full build wants around 20 GB free. On Linux the window also needs WebKitGTK
(`libwebkit2gtk-4.1-dev`), and `libclang-dev` for the script sandbox's
bindings. On Windows, use MSVC (Visual Studio Build Tools) and run the scripts
from Git Bash, which also provides `patch`.

```bash
cd app && bun install --frozen-lockfile && cd ..   # first: the Rust build shells out to bun
cargo build --locked --release
tools/build-worker.sh --release   # the exact kernel — ~5 min on 14 cores, once
cd app && bun run tauri dev
```

`cargo build` produces a *dev* app whatever the profile — Tauri's switch is the
`custom-protocol` feature, not `--release` — so launch the window through `tauri
dev` or `tauri build`, never the bare binary. And a root `cargo build`
deliberately does not build OpenCASCADE; `tools/build-worker.sh` does.

```bash
tools/check.sh              # everything that gates a change, the eval corpus included
tools/check.sh --no-corpus  # the same without the release build and the corpus
tools/check.sh --fast       # the kernel crates and the editor tests, for the edit loop
```

Or headless:

```bash
bun tools/run.ts examples/bracket.js > /tmp/bracket.json
./target/release/parcad /tmp/bracket.json --out out --step out/part.step
```

The app serves its UI and an MCP endpoint on <http://127.0.0.1:4242>. Parts live
in `~/Library/Application Support/parcad` as plain `.js` files you can edit anywhere.

## Use it from an agent

### The hosted server, nothing to install

Add `https://mcp.parcad.dev/mcp` to your AI client and sign in with GitHub or
Google when it asks. It's free, with limits on builds and storage per account.
A part you haven't used for 30 days is deleted and nothing is backed up, so
download the parts you want to keep.

- **ChatGPT:** install [ParCAD from the plugin directory](https://chatgpt.com/plugins/plugin_asdk_app_6afa3e76a9a481919a4854e2446d5801)
  and sign in. The part shows up in 3D right in the chat.
- **Claude** (web and desktop): open [ParCAD in the plugin directory](https://claude.ai/customize/plugins/id/e19acf47-0fdd-4672-9187-24df2ddd174d%40anthropic-plugin-directory?via=directory)
  and press Add. On the same page, connect it under Connectors and sign in. The
  part shows up in 3D right in the chat.
- **Claude Code:**

  ```bash
  claude mcp add --transport http parcad https://mcp.parcad.dev/mcp
  ```

- **Codex:**

  ```bash
  codex mcp add parcad --url https://mcp.parcad.dev/mcp && codex mcp login parcad
  ```

- **Antigravity:** install the plugin (server and skills) and sign in. The part
  shows up in 3D right in the chat.

  ```bash
  agy plugin install https://github.com/ierehon1905/parcad/tree/main/packaging/antigravity-plugin
  ```

- **Cursor and other clients:** add a remote MCP server with the URL.
  The client opens the sign-in page itself.

What the server keeps about you is in its [privacy notice](https://mcp.parcad.dev/privacy).

### In a browser tab

With nothing installed: open [ParCAD web](https://parcad.dev/app/),
choose **Connect your AI**, and give your client the link it shows — Claude
Code, the Claude app as a custom connector, Cursor, VS Code, or any client that
connects to a URL. The tab is the server, with the same tools as the app, and it
has to stay open; a relay passes the messages and keeps none
([relay/README.md](relay/README.md)).

### On your own machine

Every route below runs the same `parcad` on your machine: the one Homebrew
installs, which the desktop app carries too. Install either first.

As a plugin, which brings the MCP server and a skill that says how to use it:

```text
/plugin marketplace add ierehon1905/parcad
/plugin install parcad@parcad
```

In Codex, which finds `parcad` on PATH, so the Homebrew install:

```bash
codex plugin marketplace add ierehon1905/parcad
codex plugin add parcad@parcad
```

In Cursor or VS Code, with `parcad` on PATH:

[![Install in Cursor](https://cursor.com/deeplink/mcp-install-dark.svg)](https://cursor.com/install-mcp?name=parcad&config=eyJjb21tYW5kIjoicGFyY2FkIiwiYXJncyI6WyJtY3AiXX0%3D)
[![Install in VS Code](https://img.shields.io/badge/VS_Code-Install_parcad-0098FF?logo=visualstudiocode&logoColor=white)](https://vscode.dev/redirect/mcp/install?name=parcad&config=%7B%22name%22%3A%22parcad%22%2C%22command%22%3A%22parcad%22%2C%22args%22%3A%5B%22mcp%22%5D%7D)

Or add the server by hand, in any client that launches stdio servers:

```bash
claude mcp add parcad -- parcad mcp
```

```bash
codex mcp add parcad -- parcad mcp
```

`parcad mcp` relays to the app or `parcad serve` when one is running, so the
agent shares the live session with your window. When none is running it hosts
one itself, for as long as the client stays connected. A client that connects
by URL can use `http://127.0.0.1:4242/mcp` directly, but only while a host is
up; `brew services start parcad` keeps one up from login.

The same tools are on the command line, with the same names and arguments —
`parcad tools` lists them, `parcad call evaluate_part --set script=@part.js`
calls one — and they work whether or not the app is open.

ParCAD is also in the official [MCP Registry](https://registry.modelcontextprotocol.io/v0/servers?search=dev.parcad/parcad)
as `dev.parcad/parcad`, so clients that browse it can install it by that name.

Start the agent on the `read_docs` tool, which hands over the whole language in
one call.

## More

- [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md) — five minutes, from the browser to your own agent
- [examples/](examples/) — thirty-five parts, from a bracket to a hydraulic manifold
- [CONTRIBUTING.md](CONTRIBUTING.md) — the gate, and what a change has to satisfy
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — how the pieces fit, and why
- [docs/GOTCHAS.md](docs/GOTCHAS.md) — traps that have already cost a day each
- [docs/NEXT.md](docs/NEXT.md) — what's missing, in order

## Privacy

ParCAD on your own computer collects nothing about you: no accounts, no
analytics, no telemetry.
[PRIVACY.md](PRIVACY.md) lists everything that touches the network. The hosted
server at mcp.parcad.dev needs an account; its
[privacy notice](https://mcp.parcad.dev/privacy) says what it keeps.

## Licensing

ParCAD is free software under the [GNU AGPL-3.0](LICENSE) or later: use it,
change it and share it, but a modified ParCAD you distribute or run as a service
must publish its source too. **The parts you make are yours** — part scripts and
everything ParCAD exports from them can be licensed however you like, and the
seed parts in `examples/` and the Cursor plugin are MIT. Releases through v0.0.9 stay MIT or
Apache-2.0.

Built on components under other licences: OpenCASCADE
and its bindings under `vendor/` are LGPL-2.1, and one file of our own,
`crates/parcad-core/src/occlusion.rs`, is MPL-2.0 because it was ported from
[fidget](https://github.com/mkeeter/fidget). Building from source is
unencumbered; **redistributing a binary carries obligations** —
[NOTICE.md](NOTICE.md) spells them out, including how to swap in your own
OpenCASCADE.

This software makes use of facilities provided by the Open CASCADE Technology
software.
