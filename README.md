<h1 align="center">ParCAD</h1>

<p align="center">
  <strong>CAD you talk to.</strong><br />
  Say what you need in Claude, ChatGPT, Codex or Cursor and get a real part,<br />
  measured and checked before you print it. Free and open source,<br />
  an <a href="https://parcad.dev/claude-3d-builds-alternative/">alternative to Claude 3D Builds</a>.
</p>

<p align="center">
  <a href="https://claude.ai/customize/plugins/id/e19acf47-0fdd-4672-9187-24df2ddd174d%40anthropic-plugin-directory?via=directory"><img alt="Add to Claude" src="https://img.shields.io/badge/Add_to-Claude-d97757?style=for-the-badge"></a>
  <a href="https://chatgpt.com/plugins/plugin_asdk_app_6afa3e76a9a481919a4854e2446d5801"><img alt="Add to ChatGPT" src="https://img.shields.io/badge/Add_to-ChatGPT-10a37f?style=for-the-badge"></a>
  <a href="https://parcad.dev/app/"><img alt="Try it in your browser" src="https://img.shields.io/badge/Try_it-in_your_browser-2f81f7?style=for-the-badge"></a>
  <a href="#install-it"><img alt="Download for macOS, Windows and Linux" src="https://img.shields.io/badge/Download-Mac_Windows_Linux-57606a?style=for-the-badge"></a>
</p>

![A red vase beside its code. "Twist it" twists it, "make it taller" stretches it, and "will it print?" answers: print check passed, thinnest wall 1.995 mm](docs/images/hero.webp)

<p align="center">
  <a href="https://parcad.dev">Website</a> ·
  <a href="docs/GETTING_STARTED.md">Getting started</a> ·
  <a href="https://youtu.be/nlEJSS6Bhkw">Watch the film</a>
</p>

## Made in ParCAD

![Nine parts: a Saturn V F-1 engine, a Wright J-5 Whirlwind, the Block Island lighthouse lens, an armillary sphere, a ship's screw, a folding fan, a camera iris, a pleated lampshade and a pendant lamp](docs/images/gallery.webp)

Every one is a script you can open and change:
[F-1 engine](showcase/f1-engine.js) ·
[Wright J-5](showcase/wright-j5.js) ·
[lighthouse lens](examples/showpieces/lighthouse-lens.js) ·
[armillary sphere](showcase/armillary-sphere.js) ·
[ship's screw](examples/showpieces/ship-screw.js) ·
[folding fan](examples/showpieces/folding-fan.js) ·
[camera iris](examples/showpieces/camera-iris.js) ·
[lampshade](examples/pleated-shade.js) ·
[pendant lamp](examples/showpieces/pendant-lamp.js) ·
[the vase](examples/showpieces/twisted-vase.js)

*These are ParCAD's own photos of the parts. The two engines and the lens follow published
drawings and manuals, cited in their scripts.*

## It checks, so you print once

![Claude, in a chat, adds a snap latch to an SD card box whose lid prints in place, while ParCAD builds and checks it beside the chat](docs/images/demo.gif)

*Claude adds a snap latch to an SD card box with a lid that prints in place. ParCAD builds
it on an exact kernel, swings the lid shut and checks the latch actually catches.
[Full video](https://youtube.com/shorts/orbZTZztxEY).*

- **Sizes.** Every reply carries what was measured on the built part: size, volume, holes, walls.
- **Fit.** How far apart two bodies are, or how much they bite. A hinge is swung through its whole range.
- **Printing.** Thin walls, steep overhangs, what the printer's bed takes, and ways to fix each.

Then export 3MF for your slicer, or STEP and STL.

## Use it from an agent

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

No account? Open [ParCAD web](https://parcad.dev/app/), choose **Connect your AI** and give your
client the link it shows. The tab is the server, so keep it open ([how the relay works](relay/README.md)).

## A part is a short script

<p align="center"><img src="docs/images/bracket.webp" width="560" alt="The bracket the script below builds: a plate and a wall with a round between them, and four holes" /></p>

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

Edges are described by what they are, *the circular rims that open onto the top face*, so the
description still works after you move a hole. If it starts matching something else, the build
stops and says so.

![Fillet, chamfer, blended union, intersect, loft, sweep, helix, revolve, shell, draft, polar pattern and mirror, each built by the exact kernel](docs/images/features.png)

Underneath is [OpenCASCADE](https://dev.opencascade.org), with
[our own patches](vendor/occt-sys/PARCAD-CHANGES.md) for the cases our parts ran into. The preview,
the measurements and the STEP file all come off the same exact model. When the kernel cannot
build something faithfully, ParCAD refuses and names the fix.

An AI gets the numbers, and pictures made for reading: views at one scale, sections through the
inside, and every surface coloured by the feature that built it.

![What an agent is shown: four views at one scale, two sections, and faces coloured by tag](docs/images/agent-view.png)

## Install it

On macOS or Linux, with Homebrew:

```bash
brew tap ierehon1905/parcad && brew trust ierehon1905/parcad && brew install parcad
```

Run `parcad serve` and open <http://127.0.0.1:4242>: the whole app is there, and your AI can use it too.
Desktop apps for macOS, Windows and Linux are in
[Releases](https://github.com/ierehon1905/parcad/releases/latest).
[docs/INSTALL.md](docs/INSTALL.md) has the first-launch steps and how to connect each client to your own machine.

## Build it

You need Rust, [Bun](https://bun.sh/), CMake, a C++ compiler and Python 3.11+. [docs/INSTALL.md](docs/INSTALL.md#build-it) has the details.

```bash
cd app && bun install --frozen-lockfile && cd ..
cargo build --locked --release
tools/build-worker.sh --release
cd app && bun run tauri dev
```

## Status

**0.0.101, experimental.** Made by Leon Minasian and Maging Studio, and the DSL
still moves. Every operation is checked against measured geometry
([eval/cases/](eval/cases/)), but none of it has had the years of abuse that make a
CAD kernel trustworthy. Measure a part before you machine it.

- [examples/](examples/) and [showcase/](showcase/): the parts, from a bracket to a rocket engine
- [CONTRIBUTING.md](CONTRIBUTING.md): what a change has to satisfy
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the pieces fit, and why
- [docs/NEXT.md](docs/NEXT.md): what's missing, in order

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
parts in `examples/` and `showcase/` and the Cursor plugin are MIT. Releases through v0.0.9 stay MIT or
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
