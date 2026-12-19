# Multi-client architecture: plugins, viewer, and hosted contracts

This RFC sets out how ParCAD supports many AI clients (Claude, ChatGPT, Codex,
Antigravity, Cursor, and future hosts) from one core without duplicating skills,
drifting across manifests, or coupling geometry and session contracts to any
single vendor.

It sits beside [ARCHITECTURE.md](ARCHITECTURE.md), which describes the current
single-host and in-chat viewer design.

## Problems observed today

1. **Plugin drift across four directories.** `packaging/` holds `plugin/`,
   `claude-plugin/`, `chatgpt-plugin/`, and `antigravity-plugin/`, plus `mcpb/`.
   - `crates/parcad-cli/src/stdio.rs` checks release version parity and
     `field-instrument/SKILL.md` equality, but does **not** check hosted
     `parcad/SKILL.md` copies, companion MCP configs, marketplace files, or icon
     bytes.
   - `packaging/claude-plugin/skills/parcad/SKILL.md` has already diverged from
     the byte-identical pair in `chatgpt-plugin/` and `antigravity-plugin/`
     (different wording, no `shown_in_chat: true` note, inconsistent `parcad`
     vs `ParCAD` casing).
   - `packaging/chatgpt-plugin/assets/icon.png` is a symlink to
     `app/public/icon-512.png`, whereas `antigravity-plugin/` and
     `claude-plugin/` store regular copies (`tools/publish-claude-plugin.sh`
     uses `rsync -a`, which preserves symlinks, so `claude-plugin/` must keep a
     regular file).
   - Minor metadata drift: `packaging/docker/Dockerfile:45` labels the image
     `AGPL-3.0-only`, while every plugin manifest declares `AGPL-3.0-or-later`.
2. **Skills promise runtime-gated tools.** `Parcad::with_capability()` in
   `crates/parcad-host/src/mcp.rs` strips `photograph_part` when
   `!parcad_photo::available()`, `probe_step_export` on hosted servers
   (`ONLY_ON_YOUR_MACHINE`), and `send_feedback` without an edge
   (`ONLY_BEHIND_AN_EDGE`), and strips `open` from `export_part` on hosted
   servers. All three hosted `parcad/SKILL.md` files still tell models to hand
   over `photograph_part` links unconditionally. During live testing against
   `mcp.parcad.dev` on 2026-12-19, `photograph_part` was absent from
   `tools/list`.
3. **Hard-coded client names and tight instruction headroom.**
   - `open_project`'s description (`mcp.rs:1987`) names `claude.ai, the Claude apps, ChatGPT`,
     and `front_page()` (`http.rs:201`) names `Claude, ChatGPT, Cursor`.
   - Hosted `instructions()` is already only **15 characters under** Claude
     Code's 2048-character silent truncation limit (`INSTRUCTIONS_KEPT` in
     `mcp.rs`). Any text added without trimming falls off silently.
4. **No explicit inline payload budget for the in-chat viewer.**
   `VIEWER_MAX_TRIANGLES` caps tessellation at 300,000 triangles, not encoded
   bytes. `docs/ARCHITECTURE.md:1219` records `twisted-planter` at **0.53 MB**
   while `mcp.rs:3248` comments **0.35 MB** (neither states clearly whether
   measured pre- or post-base64; `0.53 MB × 4/3 ≈ 0.71 MB` before counting
   other JSON fields). Hosts enforce tight result caps (Antigravity caps a
   stored `CallToolResult` at **1 MiB**, dropping the result body above that).
5. **No shared side-pane / live-viewport model.** `open_project` currently
   serves both as a **snapshot command** (*show the finished part beside this
   reply*) and as the sole entrypoint to `ui://parcad/viewer`. Hosts are
   converging on persistent viewports beside chat:
   - **Claude** maps `fullscreen` to its native side panel on wide viewports.
   - **ChatGPT Apps SDK** supports `inline`, `fullscreen`, and `pip`.
   - **Antigravity** supports `aux_pane` and `global` via
     `com.google.antigravity/ui` `entrypoints`.
6. **Health reporting omits runtime photo/viewer state and build SHA.**
   `GET /api/health` (`http.rs:535-547`) already exists (unauthenticated, wired
   into `edge/src/signin.ts`, `Dockerfile`, `install.sh`, and `smoke.sh`), and
   MCP `initialize` already carries `service::Capability` at
   `capabilities.experimental.parcad` (`mcp.rs:2358-2369`). What is missing is
   reporting `parcad_photo::available()`, whether `viewer.html` is embedded, and
   a build/git SHA (since branch builds share `CARGO_PKG_VERSION`).

## Target layering

```text
parcad-core / parcad-occt   Geometry, checks, reports. Zero MCP or client knowledge.
          │
parcad-host                 Protocol-neutral MCP surface: tools, dynamic instructions
                            (within INSTRUCTIONS_KEPT), read_docs, viewer resource,
                            capability negotiation. No vendor names in tool prose.
          │
app/src/viewer              Viewport core (Three.js + Draco/zstd decode + state)
                            behind a thin host bridge (SEP-1865 ext-apps).
          │
packaging/                  Two skill profiles (local, hosted) + thin target
                            manifests, verified byte-equal by check_plugins.py.
```

## Design decisions

### 1. Keep canonical copies + strict CI checks (no checked-in codegen)

There are only **two skills** (`field-instrument`, identical everywhere;
`parcad` in `local` and `hosted` profiles) and **four thin manifests** (where
ChatGPT's `plugin.json` is mostly vendor-specific listing and review prose, and
intentionally decouples its listing `version` from `Cargo.toml`).

Following [ARCHITECTURE.md](ARCHITECTURE.md)'s rule against checked-in
generated artifacts, do **not** introduce a plugin code generator that checks
rendered copies into git:

- Treat one copy per profile as canonical and enforce **exact byte equality**
  (`read_bytes()`, not newline-normalizing text reads) via
  `packaging/check_plugins.py` (stdlib Python, matching `packaging/render.py`)
  and `crates/parcad-cli/src/stdio.rs`.
- Keep the manifests honest about ecosystem limits rather than forcing a fake
  strict schema:
  - `chatgpt-plugin/` follows [Agent Plugins 1.0](https://agent-plugins.org),
    with OpenAI's documented `extensions["com.openai"]` block on `mcp.json`
    (which the generic `agent-plugins.org` validator rejects).
  - `antigravity-plugin/` uses `mcp_config.json` with `serverUrl` (no
    `"type"` field), as Antigravity's loader expects.
- **Skill contract:** skills describe modeling *workflow and invariants*, never
  unconditionally promising runtime-gated tools that `with_capability()` may
  strip. `check_plugins.py` derives the gated tool list directly from
  `crates/parcad-host/src/mcp.rs`.
- **Single-check wiring:** run `packaging/check_plugins.py` in `tools/check.sh`
  (light lane / `--fast`) once existing hosted drift and `photograph_part`
  wording are cleaned up.

### 2. Measured inline budget first; defer out-of-band URLs until proven needed

Do **not** break the viewer's existing *"no network: every byte arrives through
the client"* guarantee (`app/src/viewer/main.ts`, `app/vite.viewer.config.ts`)
before measuring real payloads.

**Step 1 (PR C — small, safe, preserves no-network invariant):**
- Measure raw binary, base64, and full serialized `CallToolResult` byte lengths
  across the example corpus (`twisted-planter`, `wash-bottle`, `bracket`, and
  the heaviest examples).
- Reconcile the `0.35 MB` (`mcp.rs`) vs `0.53 MB` (`ARCHITECTURE.md`) numbers
  with exact units.
- Add an explicit serialized-size guard (`VIEWER_INLINE_MAX_BYTES`, sized on
  the **full serialized `CallToolResult` JSON** with headroom below 1 MiB) in
  `open_project`, avoiding wasted work when oversized:
  - Under budget → carry inline in `_meta["parcad/viewer"]` (works even where
    `serverTools` is blocked, such as Claude's Code tab).
  - Over budget → omit inline `_meta["parcad/viewer"]` and let `viewer/main.ts`
    fall back to `view_part` (already implemented) or show an honest message if
    the host blocks `serverTools`.
- Also profile plain-JS Draco decoding and the synchronous triangle sort in
  `app/src/viewer/main.ts` (main-thread CPU/memory, not only wire size, limits
  large assemblies when CSP blocks WebAssembly).

**Step 2 (only if corpus measurements show parts exceeding inline + `view_part`):**
If real parts need out-of-band HTTPS delivery, design it explicitly around
`http.rs`, `edge/`, `storage.rs`, and `signing.rs`:
- Pack header + Draco into **one** versioned binary blob (not two separate
  URLs).
- Key strictly by **`sha256(encoded_bytes)`**, never `script_sha256` (which
  hashes only the entry script, missing imported modules, fonts, variants, and
  mesher version).
- Store under a dedicated uncounted prefix (e.g. `.exports/viewer/`) with a
  short TTL so viewer cache does not burn account export quota.
- Keep zero CORS on `/mcp` and `/api`; add narrow `GET`/`HEAD`-only,
  no-credentials, `no-referrer` CORS strictly on that signed viewer-blob route
  (preserving `smoke.sh`'s `${url}x` → 403 signature test).
- Emit `_meta.ui.csp.connectDomains` **only** on hosted builds (never leak
  `mcp.parcad.dev` on local `127.0.0.1:4242` builds, and adjust `CacheScope`
  accordingly).
- Keep `view_part` as fallback when expired, revoked, or blocked by CSP.

### 3. Snapshot card vs. live Workspace, using valid SEP-1865 display modes

Do **not** make `name` optional on `open_project` just to satisfy a host's
empty-argument `{}` side-pane launch. Keep `open_project` strict as the model's
snapshot command.

**Separate viewer modes while reusing the single `ui://parcad/viewer` bundle:**
1. **Snapshot (`open_project`)**
   - Requires `name`.
   - Returns an immutable result bound to that build.
   - Ideal for inline cards in chat history.
2. **Workspace (`open_workspace`, reusing `ui://parcad/viewer` in workspace mode)**
   - Accepts `{}`: opens the active session part, or shows a project picker
     backed by `list_projects` when none is open.
   - Keeps `read_resource` serving one embedded HTML bundle (`viewer.html`)
     instead of duplicating assets and exceeding `read_resource`'s
     single-resource contract.
   - Must specify explicitly before implementation:
     - `visibility` (consider `["app"]` if entrypoint-only, to save model
       context and stay inside `TOOL_LIST_WIRE_BUDGET_CHARS`);
     - `limits::kind` and `reply_schema()` registration;
     - whether hosted `save_project` updates `session` when `session.name` is
       `None` (today `mcp.rs` only updates `session` if that project is already
       open);
     - refresh strategy: `mcp.rs` uses `config.json_response = true` (no server
       push) and `limits::admit()` checks `loops: true`, so prefer
       user-triggered refresh or polite backoff instead of tight polling;
     - export links routed through `service::Door` and host `openLink` (sandboxed
       iframes commonly block `<a download>`);
     - generalizing `app/src/viewer/main.ts`'s `updateModelContext` text (it
       currently hardcodes `"beside the open_project call"`).

**Valid SEP-1865 display modes:**
In `@modelcontextprotocol/ext-apps` (SEP-1865), `McpUiDisplayMode` defines only
**`"inline" | "fullscreen" | "pip"`** (there is no `"side"` value).
- Pass `availableDisplayModes: ["inline", "fullscreen", "pip"]` in
  `new App(info, { availableDisplayModes: ... })` inside `app/src/viewer/main.ts`.
- Gate every `requestDisplayMode` call on
  `app.getHostContext()?.availableDisplayModes?.includes(mode)`.
- Host mapping:
  - **Claude:** opens `fullscreen` in its side panel on wide viewports.
  - **ChatGPT:** supports `inline`, `fullscreen`, and floating `pip`.
  - **Antigravity:** attach `com.google.antigravity/ui`
    `entrypoints: [{ "type": "aux_pane", "title": "ParCAD", "hideFloatingComposer": true }]`
    on the Workspace tool via a thin host-scoped adapter (avoiding leaking
    vendor keys into `CacheScope::Public` `tools/list` replies seen by strict
    validators).

### 4. Protocol-neutral copy & instruction budget

- Replace vendor lists in `crates/parcad-host/src/mcp.rs` (`open_project`) and
  `crates/parcad-host/src/http.rs` (`front_page`) with capability terms (*"an
  MCP client that renders MCP Apps"*).
- Keep hosted `instructions()` comfortably below `INSTRUCTIONS_KEPT` (2048
  chars) whenever adding or renaming tools.

### 5. Extend existing `/api/health` and close post-deploy smoke testing

Do **not** add a duplicate `/healthz` endpoint. Extend what already exists:
- Add `photo` (`parcad_photo::available()`), `viewer` (whether `viewer.html`
  is embedded in `assets`), and a build/git SHA to **`GET /api/health`**
  (`crates/parcad-host/src/http.rs`) and `service::Capability` (update exact
  assertions in `http.rs`, `service.rs`, and `edge/test/edge.test.ts`).
- Note `packaging/docker/Dockerfile:62` already fails image builds if
  `parcad-photo` or `ospray/` is missing, so a missing `photograph_part` on
  prod indicates either an older deployed image or runtime `available() == false`.
- `packaging/docker/smoke.sh` already tests `photograph_part`, using a static
  `$TOKEN` and `PROTOCOL=2026-07-28`. Document how post-deploy verification
  obtains a scoped token (or checks `/api/health` publicly plus authenticated
  smoke via `REVIEW_CODE` / canary token) without leaking credentials.

## Rollout plan (small, independently verifiable PRs)

1. **PR A (landed):** This RFC + `packaging/check_plugins.py` audit script.
2. **PR B (landed):** Aligned all three hosted `skills/parcad/SKILL.md` files
   with conditional `photograph_part` wording, fixed `Dockerfile`'s
   `AGPL-3.0-or-later` label, and wired `packaging/check_plugins.py --strict`
   into `tools/check.sh`.
3. **PR C (step 1 landed; measurements pending):** Added the 768 KiB serialized
   inline budget guard + `view_part` fallback in `open_project` and
   protocol-neutral `open_project` description. Still open: measure corpus
   viewer payloads (raw, base64, full `CallToolResult`), reconcile the
   `0.35 MB` vs `0.53 MB` doc drift, and decide empirically whether Step 2
   (out-of-band binary blob URL) is warranted.
4. **PR D (display modes landed; workspace pending):** Added SEP-1865
   `availableDisplayModes: ["inline", "fullscreen"]` negotiation and fullscreen
   layout in `app/src/viewer/`. Still open: dedicated `open_workspace` tool
   (reusing `ui://parcad/viewer`) + scoped Antigravity `aux_pane` adapter.
5. **PR E (landed):** Extended `/api/health` and `service::Capability` with
   `photo`, `viewer`, and compile-time `PARCAD_BUILD_SHA`, and updated
   `packaging/docker/smoke.sh` and `edge/test/edge.test.ts`.
