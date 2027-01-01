# The ParCAD plugin

One plugin directory, installable in Claude Code and in Codex. It carries the
MCP server and a skill, and no binaries: the server is `parcad mcp` from an
installed parcad, the Homebrew formula or the app, which both carry the same
`parcad`.

| file | read by |
|---|---|
| `.claude-plugin/plugin.json` | Claude Code; declares the server inline through `scripts/parcad-mcp` (not `bin/`, which Claude Code adds to the Bash PATH) |
| `.codex-plugin/plugin.json` | Codex; points at `codex.mcp.json` |
| `codex.mcp.json` | Codex only. Not `.mcp.json`: Claude Code loads that name on its own and would start the server twice. `env_vars` is required: Codex starts a server with PATH and little else, so without it `PARCAD_PROJECTS_DIR` is dropped and the agent reads the default folder. It runs `parcad` from PATH rather than the launcher: Codex 0.147 expands no plugin-root variable in an MCP command and resolves no relative path, so an app-only install is not found there |
| `scripts/parcad-mcp` | the one launcher, shared with the MCP bundle: `PARCAD_BIN`, PATH, Homebrew, then `ParCAD.app`, and a copy beside itself last — which only the bundle has. Names both installs when it finds none |
| `skills/parcad/SKILL.md` | both; tells the model to use these tools and what to do when they are absent |

The marketplaces that list it are at the repository root:
`.claude-plugin/marketplace.json` for Claude Code, and
`.agents/plugins/marketplace.json` for Codex.

## Releasing

- Both `plugin.json` files carry the workspace version, and
  `plugin_manifests_carry_the_crate_version` fails when they don't match. An
  installed copy updates only when that version changes.
- The plugin needs a release whose `parcad` has the `mcp` subcommand. An older
  binary reads `mcp` as a file name and fails.
- Validate the plugin with `claude plugin validate packaging/plugin --strict`
  and the marketplace with `claude plugin validate . --strict`.

## Official directories

- **Claude's directory** (claude.ai/directory/manage) takes a local MCP server
  or a script file only from a Verified organisation, so this plugin was
  refused there on 2026-11-11. The directory lists
  `packaging/claude-plugin/` instead: the `parcad` skill, with the server
  pointed at `https://mcp.parcad.dev/mcp`, beside the hosted server's own
  connector listing, as Anthropic's docs ask a product with a remote server
  to do. The skill differs from this one's because the hosted server has no
  install to fall back on. A skill there carries its own instructions: the
  directory's policy (2.F) refuses one that has Claude follow text fetched
  from a server.
  The directory reads it from `ierehon1905/parcad-claude-plugin`, because this
  repository is over its 10,000-file limit: run
  `tools/publish-claude-plugin.sh` after each release to copy the folder there.
- **ChatGPT and Codex**: OpenAI's directory takes a remote server only, from
  a verified developer, so it lists `packaging/chatgpt-plugin/`: the same
  skill, with the server pointed at `https://mcp.parcad.dev/mcp`. Its
  README says how to submit it. This plugin still installs in Codex from this
  repository: `codex plugin marketplace add ierehon1905/parcad` and
  `codex plugin add parcad@parcad`.
- **Antigravity**: `packaging/antigravity-plugin/`, the same skill as the
  ChatGPT plugin in Antigravity's own manifest, with the server pointed at
  `https://mcp.parcad.dev/mcp`. It installs straight from this repository
  with `agy plugin install`; its marketplace lists only Google's plugins and
  partners', through Google's partner form. Check it with
  `agy plugin validate packaging/antigravity-plugin`.
- **Cursor**: `packaging/cursor-plugin/`, the same skill in Cursor's manifest,
  with the server pointed at `https://mcp.parcad.dev/mcp`. The marketplace reads
  it from this repository through `.cursor-plugin/marketplace.json` at the root;
  ask marketplace-publishing@cursor.com to re-index after a release that changes
  it. The folder is MIT, because the publisher terms take no copyleft licence.
  Try it by copying the folder to `~/.cursor/plugins/local/parcad` and reloading
  Cursor.
- **Kimi**: `packaging/kimi-plugin/`, the same skill in Kimi's manifest, with the
  server pointed at `https://mcp.parcad.dev/mcp`. Its marketplace takes a plugin
  you have already added to Kimi Work as a personal one: open it there, press ✉
  and choose "Apply for official marketplace publication".
- **Pi**: `packaging/pi-plugin/`, the same skill and an extension that gives Pi
  the server at `https://mcp.parcad.dev/mcp`. On npm as `pi-parcad`. Try a change
  with `pi install ./packaging/pi-plugin`. `pi mcp add parcad --url <address>`
  puts another server in its place, without the extension's `timeout` and hidden
  tools.
- **MCP Registry**: listed from the release's `.mcpb` bundle, not from this
  plugin; `packaging/mcpb/README.md` says how.
