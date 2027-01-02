<!-- mac -->
**macOS will refuse to open this the first time.** This Mac build is
not signed with an Apple Developer ID or notarised. Clear the
quarantine flag once and it opens normally:

```
xattr -dr com.apple.quarantine /Applications/ParCAD.app
```
<!-- /mac -->

**Windows SmartScreen will warn the first time** — the installer is
unsigned. Choose *More info*, then *Run anyway*.

Once installed, the app offers each later release itself and
installs it in one click.

On a Mac, Homebrew installs the host instead of the app. An agent
starts it through `parcad mcp`; run `parcad serve` for the whole
app in your browser at http://127.0.0.1:4242:

```
brew tap ierehon1905/parcad
brew trust ierehon1905/parcad
brew install parcad
claude mcp add parcad -- parcad mcp
```

---

**Experimental.** Measure a part before you machine it.

| platform | app | headless host |
|---|---|---|
| macOS, Apple silicon | `ParCAD-aarch64-apple-darwin.zip` — unzip, drag to Applications | `parcad-cli-aarch64-apple-darwin.tar.gz` |
| Linux x86_64 | `.deb` or `.AppImage` | `parcad-cli-x86_64-unknown-linux-gnu.tar.gz` |
| Windows x86_64 | `.msi` or `-setup.exe` | `parcad-cli-x86_64-pc-windows-msvc.zip` |

A `parcad-cli-*` archive is `parcad serve`, its B-rep worker, its
photo renderers, the seed parts and the licence texts; keep them
beside `parcad`.
`parcad-mcp-*.mcpb` is the same host as an MCP bundle, for Claude
Desktop and the MCP Registry. `SHA256SUMS.txt` checksums all of it.
`gh attestation verify <file> --repo ierehon1905/parcad` (the GitHub
CLI, signed in) shows that our release workflow built a file, and from
which tag. It does not replace Apple's or Microsoft's signature.
`parcad-server-*` is one server for many accounts, as
`ghcr.io/ierehon1905/parcad:<version>` runs it (docs/HOSTING.md).

Contains LGPL-2.1 and MPL-2.0 components — see NOTICE.md. You may
replace the OpenCASCADE inside this program with your own build;
NOTICE.md, "How to use your own OpenCASCADE", says how.
