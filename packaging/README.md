# Packaging

What installs ParCAD, and how each channel is fed. The channel list is kept
small on purpose: a channel is added when an issue asks for it, because each
one costs something every release.

| channel | source here | fed by | credential |
|---|---|---|---|
| GitHub Releases (app, CLI archives, `.mcpb`) | `.github/workflows/release.yml` | a `v*` tag, which publishes it with `notes/<version>.md` | none |
| Homebrew, macOS and Linux | `homebrew/parcad.rb.in` | `publish.yml` pushes the rendered formula to `ierehon1905/homebrew-parcad` | `HOMEBREW_TAP_KEY`: a deploy key that writes to the tap alone |
| winget | `winget/*.yaml.in` | `publish.yml`: the first version is submitted from these manifests; later ones are `komac update` | `WINGET_TOKEN`: classic token with `public_repo` (Komac cannot open the PR with a fine-grained one) |
| MCP Registry | `mcpb/server.json.in` | `publish.yml`, GitHub OIDC | none |
| Claude Code / Codex plugin | `plugin/` | the repository itself; see `plugin/README.md` | none |
| Antigravity plugin | `antigravity-plugin/` | the repository itself: `agy plugin install` takes its GitHub URL | none |
| Cursor plugin | `cursor-plugin/`, listed by `.cursor-plugin/marketplace.json` | the repository itself, once the marketplace application is accepted; each update is reviewed | none |
| Kimi plugin | `kimi-plugin/` | by hand: applied for from Kimi Work, on the plugin added there as a personal one | none |
| Pi package, `pi-parcad` on npm | `pi-plugin/` | by hand: `npm publish` in that folder, only when its files change. pi.dev/packages lists any npm package with the `pi-package` keyword | none: a person signs in to npm |
| Claude Desktop extension | `mcpb/manifest.json` | `release.yml` packs it per platform | none |
| the desktop app's updater | `updater-manifest.py` | `release.yml`'s `release` job signs each bundle and attaches `latest.json` | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |
| the hosted server's image, `ghcr.io/ierehon1905/parcad` | `docker/` | `release.yml` builds `<version>` from the tag's server archive and pushes it once the Linux build passes, with `hosted`, the tag a following server takes; `publish.yml` points `latest` at it once the release is out | none: the workflow's own token; the package is made public once, by hand |

## Templates

Every manifest that names a checksum is a template. `render.py` fills
`{{version}}` and `{{sha256:<asset>}}` from the published release's
`SHA256SUMS.txt`, so no hash in this repository was typed by hand, and a
template naming a file the release does not have fails the render rather than
writing a blank.

```bash
packaging/render.py --version v0.0.6 --sums SHA256SUMS.txt --out rendered/
```

## The updater

The app asks `releases/latest/download/latest.json` for a newer version, so
it only sees a release once that release is published. The manifest points at a
signed bundle per platform: the macOS `.app.tar.gz`, the AppImage, the `.deb`,
the NSIS installer and the `.msi`. An update is installed only if its
signature matches the public key in `app/src-tauri/tauri.conf.json`.

The private key and its password are the two secrets above. Only the `release`
job reads them, and it builds nothing: the build jobs, which run every build
script and bundler plugin, never see the key. The owner keeps a copy in
`~/.tauri/parcad-updater.key` and `~/.tauri/parcad-updater.password`.
**Losing the key ends updates for every installed copy.** A tag without the
secrets fails at signing.

To try an update before releasing, pack and sign the new build the way
`release.yml` does (`tar`, then `tauri signer sign`), and build an old one with
`"version"` lowered and the updater's `endpoints` pointed at a local
`latest.json` (`"dangerousInsecureTransportProtocol":true` for http).

## A signed Mac build

The Developer ID never leaves the owner's Mac: no repository secret holds it,
and CI's macOS bundle is ad-hoc signed, which is what a release carries today:
a tag now publishes without stopping at a draft, so signing by hand has no
moment of its own. Once there is a Developer ID, either the signing moves into
`release.yml` or its last step is taken out so that the draft waits. On a draft,
and on a Mac with the *Developer ID Application* certificate in its keychain
and a `parcad-notary` notarytool profile,

```bash
tools/sign-mac-release.sh v<version>
```

downloads the draft's Mac zip and CLI archive, signs every binary in them with
the hardened runtime (`tools/sign-mac.sh`), notarises them, staples the app and
uploads both back with their new lines in `SHA256SUMS.txt`. It then downloads
the zip again, quarantines it as a browser would and checks Gatekeeper accepts
it. With the updater key present it also replaces the updater archive and
`latest.json`; without it the update stays ad-hoc, which is harmless, since an
update is never quarantined. It refuses a published release, whose checksums
Homebrew and winget already carry; `--dry-run` does everything but upload.

The `parcad-mcp-*.mcpb` bundle still carries the ad-hoc CLI. Whether Gatekeeper
stops it once Claude Desktop has unpacked it has not been checked.

`tools/release-mac.sh` builds the app and a DMG from source instead, notarises
the DMG and staples both.

The files `sign-mac-release.sh` puts back no longer match what GitHub attested
("Where a file was built", below), and a new attestation would be untrue: they were last
changed on the owner's Mac. The script says so in the release's text. Signing inside
`release.yml`, before its attest step, would keep them covered.

## Where a file was built

Before it uploads, the `release` job has GitHub sign a statement of the workflow, the
ref and the commit for everything in `dist/`, `SHA256SUMS.txt` and the server's archive
included (`actions/attest`). GitHub stores it beside the repository, so a release has
no file more. Anyone with the GitHub CLI signed in can check a file:

```bash
gh attestation verify <file> --repo ierehon1905/parcad --source-ref refs/tags/v<version>
```

Without `--source-ref` a file attested by a rehearsal passes too.

- **What it claims:** SLSA v1.0 Build Level 2, by GitHub's documentation. Level 3 needs
  the building and the signing together in a reusable workflow. Until then the tools the
  `release` job runs could forge a statement. It is no word on whether a file is safe,
  and no substitute for Apple's or Microsoft's signature.
- **Which run it names:** the one that released the file. Where `main` had built the
  commit already, the compiling was in `main`'s run, which `release/plan.py` takes only
  from our own workflows at the same commit.
- **When it fails**, nothing is uploaded, though the server has the version by then.
  `gh run rerun <run> --failed` does the job again; a second attestation does no harm.
- **The container image is not covered.** A rehearsal pushes none, so the step would run
  for the first time on a real release.
- **It is public for good:** Sigstore's log keeps every statement, so a push to `main`
  makes none, and a rehearsal only with `-f attest=true`.

## A hosted server

Not a channel: the published Linux CLI archive, run as one host for many
accounts.

```bash
parcad token new acme --tokens /srv/parcad/tokens      # prints the token once
parcad serve --hosted --bind 0.0.0.0 --tokens /srv/parcad/tokens \
  --tenants-dir /srv/parcad/tenants --public-host cad.example.com
```

Every request past `/api/health` needs `Authorization: Bearer <token>`; an
account's parts live under `<tenants-dir>/<id>`, seeded on its first request;
`--public-host` is the name clients reach the server by through whatever
terminates TLS, and without it rmcp answers every request there with 403.
`--builds N` caps builds in flight across every account, the machine's cores
by default. `docker/` builds a container from the archive and its README says
how it is run; `hetzner/` puts it on one box behind a Cloudflare Tunnel;
docs/HOSTING.md says where, why one process rather than one per account, and
the steps. 0.0.14 is the first release that carries `--hosted`.

## On each release

1. On the branch that makes the release: bump the version everywhere
   (`packaging_manifests_carry_the_crate_version` fails until
   `mcpb/manifest.json` and the plugin manifests carry it) and write
   `notes/<version>.md`, what is new, in the words people will read.
   `check_plugins.py` fails until it is there.
2. Push `main` and the tag together, once those notes are the ones to publish:

   ```bash
   git tag v<version> && git push origin main v<version>
   ```

   Or `main` first and the tag when it suits you: `main` builds and measures
   everything and publishes nothing, and a tag on a commit it has been through
   puts the server's image live at once.

**The tag is the approval.** Nothing after it asks again, and the notes go out
word for word above `release/standing.md`, which every release carries. From
there `release.yml` runs by itself:

| job | waits for | does |
|---|---|---|
| `plan` | — | refuses a tag that is not the workspace's version or has no notes; finds what this commit has built already, on `main` or in a rehearsal, so nothing is built twice |
| `linux`, `macos`, `windows` | `plan` | build what is missing |
| `hosted` | `plan` | `hosted.yml`: the server's image, every piece of it built on a machine of its own, the corpus dealt over eight, put through every hosted path once and pushed under no name anyone follows |
| `live` | `hosted` | names that image `<version>` and `hosted`, which the server takes within seconds |
| `spare` | `live` | puts the image to sleep in the server's spare (docs/HOSTING.md, "A spare"); nothing waits for it |
| `server` | `live` | watches mcp.parcad.dev take that image by itself (`hetzner/README.md`, "Upgrading") and keep it; fails if it went back |
| `web` | `live` | builds the site if `main` has not |
| `release` | every platform and `server` | signs the updater bundles, attests every file, uploads to a draft, compares it with what was built, publishes |
| `channels` | `release` | `publish.yml`: Homebrew, winget, the MCP Registry, the image's `latest` |
| `site` | `web` and `server` | deploys parcad.dev, unless that would undo a commit deployed there by hand since: it names the commit, and the rest of the release goes on |

`hosted.yml` also runs the tests of the host, those that need the kernel included,
and of the relay and the edge. Nothing else does before the server takes a version:
the check before a push is `--fast`.

No desktop build stands between a tag and the hosted server. A version the
server refuses is published nowhere: fix it and release the next one.

`hosted.yml` also runs on every push to `main`, in a line of its own, and so does
`web.yml`, which is made the same way for the site. It leaves
what the next one goes on from: each job's `target/`, so cargo compiles only what
changed (`release/kept.py`), the examples' pictures, and the worker under a name
made from everything the corpus depends on (`release/geometry.py`). A push that
touches none of that takes the worker that passed, and measures nothing again.
Where a tag came with the push, the tag's run does the testing, and `main`'s waits
for it and keeps its pictures and worker: no other run can read a tag's own caches.

An OpenCASCADE patch recompiles only what it touches, from objects `main` keeps;
`occt-objects.yml` looks every night that they are there. GitHub keeps 10 GB for us and
drops first what was read longest ago, so `keep` removes what a newer build replaces.

**GitHub gives us twenty machines at once**, and the server's build has the use of
them first: the site's, the tag's and `main`'s both, begins once `live` is done. 0.0.85
queued for machines at both of its steps, and went live 8.5 minutes after its tag.

**GitHub sometimes has no Mac to give.** It drops the job after 15 minutes, and
`release-retry.yml` runs it again, five times at most, unless some other job
failed at its work. The server has its version by then; the release and its
channels wait for the Mac.

**To try all of it without releasing anything**, on any branch:

```bash
gh workflow run release.yml --ref <branch>
```

That is the same route with every push, publish and deploy left out. It attests
nothing unless `-f attest=true` asks, which writes to a permanent public log. A tag on
the same commit then takes what it built.

To check a published release's manifests without sending anything:

```bash
gh workflow run publish.yml -f tag=v0.0.6
```

### Tools from outside

Actions that are not GitHub's own are pinned to a commit: they run beside the signing key,
or beside code that ships. `mcp-publisher` and Komac are pinned to a version and its
SHA-256. Nothing moves a pin by itself. To move one:

1. Read what changed, and take the commit from the action's own repository:
   `gh api repos/<owner>/<name>/commits/<tag> --jq .sha`.
2. Change it in every workflow, with the exact version in the comment.
3. Rehearse the branch, as above. That runs all of them except `action-gh-release` and
   Komac, which first run in a real release.

`dtolnay/rust-toolchain` reads the toolchain from the ref's name, so a commit needs
`toolchain: stable` beside it. Take that commit from its `master`, where `v1` points: it
garbage-collects those of its `stable` branch.

### What it needs

| secret | for | made by |
|---|---|---|
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the updater's signature | the owner; "The updater" above |
| `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID` | deploying parcad.dev | the owner, in Cloudflare |
| `HOMEBREW_TAP_KEY` | pushing the formula | OpenTofu in the private infrastructure repository, as a deploy key of the tap |
| `WINGET_TOKEN` | later winget versions | nobody yet: the job skips |

The server needs none: it pulls a public image, and no key to it is on GitHub.
