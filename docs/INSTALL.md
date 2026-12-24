# Install and build ParCAD

The quickest start needs none of this: [ParCAD web](https://parcad.dev/app/) runs in a tab, and
[the README](../README.md#use-it-from-an-agent) connects your AI to the hosted server with one URL.

## Install it

With Homebrew, on macOS or Linux (Linux from 0.0.6), which installs the host
and no window:

```bash
brew tap ierehon1905/parcad
brew trust ierehon1905/parcad
brew install parcad
```

Then [add it to your agent](#on-your-own-machine), which starts parcad when it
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

## On your own machine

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
