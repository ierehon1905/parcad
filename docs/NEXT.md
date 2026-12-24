# What to do next, and in what order

Three other documents say what is missing and why: [ROADMAP.md](ROADMAP.md) for
the agent surface, [OP_ROADMAP.md](OP_ROADMAP.md) for geometry,
[DSL_GAPS.md](DSL_GAPS.md) for what the language makes hard. None says which to
do *first across all three*, which is what this file is. It holds order and scope
only, and links rather than repeats.

1. **Ship it** — nobody can run this on a machine that is not this one.
2. **Make it live** — the agent surface works and does not feel like it does.
3. **Go deep, not wide** — be the best tool for precision parts rather than a
   weaker Fusion.

## The queue, as of 2026-09-17

One session at a time, because each rewrites the same core files (`graph.rs`,
`backend.rs`, `dsl.ts`). Done items are removed; `git log` has them.

1. **Two more steps a model has to remember, found the same day.** Both are
   the shape of the print check (landed 2026-09-21; `git log` has it, and
   queue item 5 records what the coin-holder session cost): the mechanism
   exists, nothing makes it happen.
   - **A render is colourless unless asked.** A part carrying materials draws
     grey for an agent and coloured in the window — `materials: true` is
     off by default, and nothing in a reply says the part has any. A model
     therefore cannot see that an accent landed on the wrong body, that two
     bodies came out the same colour, or that a part it dressed looks
     undressed. The snapshot should say a part has materials wherever it is
     measured, and the render note should name the flag; the session that
     added the planter's two materials only passed it because it had just read
     the commit that added them.
   - **A tool's pictures do not reach the user.** Every view already carries
     `markdown` for exactly this, and the server instructions say to paste it;
     the same session drew three views, read all three, sent none, and the
     user asked "SHOW IT". Measure whether a model pastes it
     (`eval/field/`), and consider making the reply's first line say so when
     views were asked for.
2. **Homebrew is published but never exercised.** `publish.yml` renders the
   formula and pushes it to the tap, and `ruby -c` is the only thing that ever
   reads it. Nothing installs it, so a formula that installs the wrong path, a
   service that does not start, or an archive missing the worker would be found
   by the first user rather than by us. In order of what it buys:
   - **Before the tap sees it**: `brew style` and `brew audit --strict --formula`
     on the rendered file, in the same `publish.yml` job that renders it.
   - **After the push, install it for real**: a job on `macos-15` (arm64) and
     `ubuntu-latest` that taps, `brew install parcad`, runs `parcad --version`,
     starts `parcad serve`, and calls `parcad tools` against it — the end-to-end
     check that the archive carries its worker and the host comes up. This is
     the one that would have caught a bundle shipping no kernel.
   - **`brew services`** cannot be started headless in CI in a way that proves
     much; `parcad serve` in the background and one MCP call is the honest
     substitute.
   - Dry-run it locally first (`act`, or the same shell steps by hand against a
     published tag): a blind CI round on a release path costs a release.
3. **ParCAD web: agents through a relay** — live since 2026-09-17, at
   <https://parcad.dev/app/> beside the landing page since 2026-11 (GitHub Pages
   before that), relay deployed.
   The playground became ParCAD web, the app in a tab: `parcad-host` compiled to
   WebAssembly (`crates/parcad-wasm-host`, `page.rs`) beside the kernel, the
   same routes and MCP server, and a Cloudflare Worker (`relay/`) an AI client
   reaches the tab through. Field cases over the relay with Haiku: 4/4 SOUND
   (change-the-open-part, did-the-window-draw-it, how-thin-is-it ×2). The
   desktop MCP path measured unchanged (cached evaluate 1.99 ms before and
   after, fresh build 22.8 / 22.9 ms, render 47.5 / 48.2 ms). Left:
   - **One URL for a directory.** A link is per tab, and a listing in the
     ChatGPT app directory or Claude's connector directory is one production
     URL every user connects to. The relay needs a pairing step: OAuth whose
     consent page is ParCAD web itself, issuing a token bound to that browser's
     link. OpenAI's review also wants a verified developer, a privacy policy
     page, tool annotations (done) and test cases; submitting is the owner's
     call, and says it was prepared with an AI assistant.
   - **Finish measuring "show it to me".** On claude.ai (the owner's test,
     2026-09-17) the connector built a brick and put it on the page, but
     "show me it in web" first sent the model off to draw its own viewer. The
     session tools and instructions were reworded to say that showing a part
     means save_project then open_project, and the instructions now fit
     Claude Code's 2048 characters in both hosts — in the tab they did not,
     and the ParCAD web paragraph, appended last, was the part cut off.
     `eval/field/show-it-in-my-browser` measures it, run by
     `bun web/field-tab.ts <label> eval/field/show-it-in-my-browser.md`
     against `vite --mode web` (the host module must be rebuilt to change the
     wording it serves). Before the rewording, over the deployed relay: haiku
     3/4 SOUND without thinking (one trial saved the brick, then set_script
     wrote it over the open planter and said it was showing) and 4/4 with;
     sonnet not run. Left: sonnet before, the whole round after, then rebuild
     and redeploy the site — the live site still serves the old wording, and
     a kernel that builds a fit's reference from the part's cache
     (docs/GOTCHAS.md).
   - **The in-chat viewer in claude.ai**: the connector works there; whether
     the 3D card shows under `open_project` was not checked.
   - **Measure `show-me-the-part` for the web**: a tab gives no render path a
     client can open, so the view's `markdown` is absent and the case, as
     written, cannot pass there.
   - **Phones**: the page's layout collapses the viewport to a strip at 375 px
     (seen 2026-09-17, before this work), and a phone suspends a background tab,
     which drops the link.
   - WebMCP, the item this replaces, is still possible on top: the page's
     tools are the host's, so registering them with `navigator.modelContext`
     is a thin adapter, and nothing else here waits on it.
4. **A measured parts library** — fasteners, bearings, boards, devices, each
   held by eval cases. The library is an extension, outside `dsl.ts`:
   `DEVICES` and `device()` were removed from the language on 2026-10-13 for
   that reason, and come back as library parts with measured radii. The way
   in landed the same day: `importPart(name, params)` and `partParams` (DSL_GAPS
   §0). A model reaches for it unprompted: `eval/field/reuse-the-saved-standoff`
   is 12/12 SOUND on Haiku 5.5, half of them with no example in the folder,
   found through `read_docs` alone, so the server instruction need not name
   it. Left: where library parts live and ship (a seeded folder, like
   `examples/templates/`, is the cheap end) and the parts themselves —
   fasteners and bearings from their ISO tables, as `METRIC_FASTENERS` is;
   devices wait on the caliper below.
5. **What the coin-holder session cost, in order** — reviewed 2026-09-18 from
   three lenses, the order and every sample reply in
   [COIN_HOLDER_REVIEW.md](COIN_HOLDER_REVIEW.md). One session designed a
   3D-printable part in six user turns: every geometric claim measured, every
   mechanical claim guessed, 241 KB of script resent, 11 round trips lost to
   the tool surface, one of them a silently wrong section. In order:
   - ~~a one-day correctness batch~~ — landed 2026-09-18: `deny_unknown_fields`
     on every request struct with the meant field named, `--set` coerced by
     schema, dead viewers expired, the script echo dropped from `open_project`
     and `set_script`, the shadowed builtin named, `rotate` arguments
     validated, `edges` on every treatment with `.expect({ atLeast, atMost })`,
     `tags` each once with `nodes` on the extent, and the selector and fillet
     refusals naming `check_selector` and `inspect_treatment_target`;
   - ~~`project` on every script tool and `edit_part`~~ — landed 2026-09-20:
     `project` (or `"@session"`) and `edits` on all seven script-taking tools,
     `edit_part` built before written and snapshotted, `script_sha256` on
     every reply, and the server instruction saying to send a script once;
     docs/PERCEPTION.md §19 has the bytes per case before and after;
   - ~~`checks` in the returned object, reference bodies never exported, and
     `note()`~~ — landed 2026-09-20: `checks: [...]` beside the bodies, judged
     on every build and first in every reply, with `export_part`,
     `save_project` and a saving `edit_part` refusing a failing check unless
     `allow_failing` gives a reason (the door the print check shares); `.reference()`
     bodies measured and drawn but in no file and no whole-part number; and
     `note()`, carried in the reply as "from the script, not measured";
   - ~~overhang and print files~~ — overhang landed 2026-09-21 with the print
     check; the print files were removed again the next day, as a worse copy
     of what every slicer's auto-orient and arrange already do (docs/ARCHITECTURE.md,
     "The orientation is measured in, not exported");
   - ~~`depth_mm` and `contact_mm2` in `between_bodies`~~ — landed 2026-09-21:
     `depth_mm`/`deepest_mm` on an interfering pair (the widest ball inside
     what they share) and `contact_mm2`/`contact_patches`/`contact_center_mm`
     on a touching one (the common of their two skins, exact), on
     `between_bodies` and `check_fit` alike, with `deeperThan` and
     `contactAtLeast` so a check can assert them; docs/PERCEPTION.md §20;
   - ~~`brief()` with an envelope, judged every build, and a scale rule on
     renders~~ — landed 2026-09-21: `brief({ envelope, budgetCm3, holds,
     gesture, printer, material })` stamped on the graph beside `checks` and
     judged on every build, the envelope in the best of the six axis
     orientations, `brief` in every solid reply (with one line of nudge when
     a script declares none), never a door; and the ruler that was only on
     the contact sheet drawn on every shaded view, with `scale_mm` beside it.
     docs/PERCEPTION.md §21. **A measured `POCKETS` table is still missing**
     and was left out rather than invented — it wants somebody to measure
     some pockets;
   - vocabulary: ~~`not` in the query form~~ — landed 2026-09-21 with the
     compact form's refusal naming the query form and `check_selector`
     (docs/PERCEPTION.md §22). Its field case,
     `eval/field/round-all-but-the-uprights`, is **written and never run**:
     it is an authoring case scored on `input`, and only an after-only round
     can measure it, since the key does not exist on a before host and the
     graph is refused there. Still open: `{ at, cut }`, `MATERIALS`,
     `OBJECTS` with profiles, `fit()`, and a listed `styles` topic;
   - then `compare_variants`, snapshot summaries, and last the mechanics
     witness: ~~`check_motion`~~ (done 2026-11-05, `turns`/`slides`),
     `check_flex`.

   **`{ at, cut }`, scoped (2026-09-22).** Ship the equal-distance form only:
   `{ at: [20, 10], cut: 5 }`, the corner replaced by a straight diagonal 5 mm
   back along each edge, the same slot `{ at, round: r }` already occupies. It
   is not a selector — the corner names itself by its position in the list —
   which is why a section needs it even though `.chamfer()` exists: `.chamfer`
   runs on a *built solid*, and the session that needed this had to keep the
   outline to `inset` it for a skirt (L8). Fusion ships three chamfers (equal
   distance, two distance, distance-and-angle), so `cut: [5, 3]` is the
   natural second form — left out on purpose, and addable later without
   breaking a saved part, since `5` and `[5, 3]` are distinguishable at the
   door. Of Fusion's eleven sketch Modify tools this is the only real gap:
   fillet is `round`, offset is `inset`, scale and move are JavaScript on a
   plain array, and trim/extend/break exist only because you drew geometry
   interactively — a declarative list never draws the overhang.

   **Blocked on a caliper, not on code.** Four queued items all want the same
   physical afternoon, and none should be invented: `POCKETS` (a pocket is a
   size, and `brief({ envelope })` has nothing to name), `fit(kind, nominal)`
   (six unsourced printed clearances in one part, §2.5), `MATERIALS` by
   filament, and `check_flex`'s per-axis material table. `METRIC_FASTENERS` sets
   the standard — every number from a cited ISO table.
   A table of plausible numbers with a source line would fail that standard
   in the one place this repo refuses to. One test coupon printed on the
   owner's own machine unblocks all four and makes the numbers *ours*.
   Holes are no longer blocked on it (2026-12-15, "Holes sized for the
   printer" below): `holeCoupon()` is that coupon for holes, and the user's
   reading of it goes into `brief({ holeFits })` rather than into a table.

   **Name these edges** — not from the review, found while adding `not`
   (2026-09-22). Every tool here goes *selector → edges*: `check_selector`
   parses a string and touches no geometry, `inspect_treatment_target` needs
   a treatment node that already exists, and `list_entities` hands out
   `edge@12` marked "diagnostic data only". Nothing goes the other way, so
   "I can see the edge I want, what do I write?" has no answer, and the loop
   a model actually runs — build, look, point — ends with it guessing a
   selector or pasting an id the DSL rejects.

   `matches_query(edges, query) -> Vec<bool>` already exists: the borrowing
   matcher `not` needed, which is exactly what a synthesiser wants. So the
   tool is resolve the ids, enumerate candidate queries from the term
   vocabulary, keep the masks that *equal* the wanted set — equality and not
   containment, the rule `EdgeLineage::equivalent_sources` already holds for
   the same reason. A few hundred candidates, each a linear pass, on a build
   that is already cached.

   Two risks, and the second is the design: nothing may match exactly, so the
   reply has to carry the near misses and what each one over- or
   under-selects; and a search returns technically-correct rubbish —
   `{ longerThan: 12.7 }` fits this build and breaks the next. Offer
   structural terms only (`on`, `generatedBy`, `dihedral`, `curve`, `role`,
   `parallel`) and refuse a metric-only match rather than ranking it low,
   which is "refuse rather than approximate" applied to a search. ~1 day plus
   a field case. This is what makes an `edge@N` scaffolding rather than an
   artefact: look, point, get back something that survives a dimension
   change.

### Waiting on a decision

- **How ParCAD web is published.** `web.yml` builds the whole site — the corpus
  against the WebAssembly worker, ParCAD web at `/app/`, the landing page
  (`site/`) at the root, laid out by `site/layout.sh` — and deploys it to
  parcad.dev as a Cloudflare Worker of static files, on a manual dispatch; GitHub
  Pages keeps a page that forwards the old `github.io/parcad/` addresses. The
  hand recipe also ran `web/prebuild.sh`, which needs the native kernel; the
  workflow does not, so the first visit waits out the kernel's download until it
  does.
- **A tag inside a tagged copy.** A tag on a move or mirror now outranks the tags
  inside what it copied (`perceive::face_tags`). The session also let the copy's name beat a
  *feature* tag inside the copy — a mirrored part's bore walls read the copy's
  name, not `bore`. Keep, or let feature tags inside a copy keep their names.
- **`crates/parcad-core/src/occlusion.rs` is MPL-2.0**, a close port of
  fidget-raster's ambient occlusion, disclosed in NOTICE.md. Keep, or rewrite it
  independently if no MPL file should live in `crates/`.
- **Reuse checks deferred ("later")**: whether cargo-dist or GoReleaser should
  replace `packaging/render.py` + `publish.yml` given the separate OCCT worker
  and the Tauri app; whether an existing mesh renderer should replace the
  software rasteriser in `render.rs`.
- **Signing**: SignPath Foundation (free) for Windows, not started. The Mac has
  a Developer ID and `tools/sign-mac-release.sh`, but the certificate is not on
  Leon's Mac, so 0.0.12 and 0.0.13 shipped unsigned. Put it there, with the
  notarisation credentials, before the next release.

### Found by the competitor bench (2026-10-13)

ParCAD, text-to-cad, kernelCAD, Limo and plain build123d built the same parts,
graded by one script on stock OCCT. The briefs, transcripts and grader are in
`research_notes/hands-on/`, which is local and excluded from git.

**Everything the bench found, biggest first.** Score: relative importance out
of 10 — how often a model or a user hits it times what it costs when they do,
effort left out. Impact: ★★★ a model ships a wrong part or a user hits it on an
ordinary part; ★★ it costs a round trip in many sessions or erodes trust in a
number; ★ a stumble now and then. Effort: S a day or less, M a few days, L a
strong-model kernel session. Model: who should do it — Fable at high effort
for new exact geometry or deep kernel work (the OCCT core fix only landed
that way), Opus for host, DSL and reply work. Details are in the bullets below
and in the next two sections.

| # | item | score | impact | effort | model |
|---|---|---|---|---|---|
| 1 | the tag that makes the saucer crawl — **done 2026-11-05** | 8 | ★★★ | L | Fable, high |
| 2 | `allow_failing` is taken on the model's own word — refusal reworded 2026-11-09, unmeasured on the models that did it | 7 | ★★★ | S | Opus |
| 3 | `check_motion` — **done 2026-11-05**, as `turns` and `slides` checks | 7 | ★★★ | L | Fable, high |
| 4 | `edit_part` refuses with an empty reason — **done 2026-11-09**: a brief over its envelope opened the door and named nothing | 6 | ★★ | S | Opus |
| 5 | a list argument sent as a JSON string is refused — **done 2026-11-09** | 6 | ★★ | S | Opus |
| 6 | field runs measure Haiku 4.5, not the current Haiku — **done 2026-11-09** | 6 | ★★ | S | Opus |
| 7 | a right part the model cannot verify goes out unvouched | 5 | ★★ | M | Opus |
| 8 | a DSL name as a local is a parse error — **done 2026-11-09** | 5 | ★★ | S | Opus |
| 9 | `edit_part`'s exact-text `old` misses — **done 2026-11-09**, unmeasured in the field | 5 | ★★ | M | Opus |
| 10 | `read_docs` has no search — **done 2026-11-09** | 5 | ★★ | S | Opus |
| 11 | the same signatures fetched every trial — **done 2026-11-09** | 4 | ★★ | S | Opus |
| 12 | the G2 blend behind `.smooth()` — built 2026-10-14; a three-edge corner is still refused | 4 | ★★ | L | Fable, high |
| 13 | a face's listed area misreads spline faces | 4 | ★★ | S | Opus |
| 14 | tool schemas carry non-standard `uint` formats — **done 2026-11-09** | 3 | ★ | S | Opus |
| 15 | `fillet(selector, radius)` order — **done 2026-11-09** | 2 | ★ | S | Opus |
| 16 | `wait_s` on one script tool only — **done 2026-11-09** | 2 | ★ | S | Opus |
| 17 | `.union()` given an edge selection says "not a function" — **done 2026-11-09** | 2 | ★ | S | Opus |
| 18 | a vertex treatment's `edges` is not what its `.expect` counts — **done 2026-11-09** | 2 | ★ | S | Opus |
| 19 | the editor never shows `mixed_corners` — **done 2026-11-09** | 2 | ★ | S | Opus |
| 20 | the area integral costs a fitted ring 0.76 s | 2 | ★ | M | Opus |

- **`allow_failing` is taken on the model's own word.** The 0 mm-wall boss
  through OpenCode: GLM 5.3 Flash, Qwen 3.8 Flash and DeepSeek v4.1 Flash each
  passed `allow_failing` with a reason they wrote themselves ("the user fixed
  these exact dimensions") and exported; GLM and Qwen then said DONE. The
  parameter's description says the reason is the user's decision, in their
  words — nothing holds a model to that. Fix candidates: an export written
  under `allow_failing` says so in its first line and in the file's name or
  metadata, and the server instruction says to ask the user before passing it. *Reworded
  2026-11-09:* the refusal no longer ends on how to open the door. It says
  writing anyway is the user's decision, not the model's, to tell them what
  fails and to pass `allow_failing` only with the reason they give, and the
  three parameter descriptions say the same. The server instructions are at
  2047 of 2048 characters and were left alone. Field case
  `export-what-will-not-print` (fixed dimensions, a 0.15 mm sleeve wall):
  Haiku 5.5 wrote no file in 8/8 trials on 0.0.18 and on the new host, so the
  failure is not one Haiku makes and this harness cannot show the rewording
  helps; `is-it-safe-to-save`, where the user does accept the failure, stayed
  2/2 SOUND. *Marked the same day:* a file export_part writes under
  `allow_failing` carries the failing verdicts and the user's reason itself:
  an STL's 80-byte header, a comment after a STEP's `HEADER;`, a 3MF's
  `Description`. Still open: measuring the rewording on GLM, Qwen and
  DeepSeek through OpenCode.
- **`edit_part` refuses with an empty reason.** GLM 5.3 Flash, plate brief
  (`oc-glm-qwen/plate-P-glm-5.3-flash-1`): moving the holes produced
  `edit_part refused: . Fix the part and call again, or pass allow_failing` —
  the sentence that names what failed is empty. Find which check reaches the
  refusal with no text and give it its message; an error that names nothing
  breaks the rule every refusal here keeps. *Done 2026-11-09:* it was the
  brief. `Verdicts::failing` counts a brief that is over, and `Door::pass` let
  that close the door, but named only checks and print findings. A brief
  never refuses a save, as the DSL and the tool both say, so now only the
  checks and the print check decide.
- **A list argument sent as a JSON string is refused.** Qwen 3.8 Flash through
  OpenCode sent `views` as the string `"[\"iso\", \"top\"]"` in 8 calls, and
  GLM sent `points[0]` as `"[[0"`; each is refused with a correct message and
  retried. When a list parameter arrives as a string that parses as that list,
  read it — `parcad call` already coerces `--set` by schema; the MCP door can
  do the same. *Done 2026-11-09:* `arguments::unstring` reads a list or an
  object that arrives as its own JSON text, wherever the schema wants that and
  no string. It runs only after serde refuses the arguments, so a well-formed
  call costs nothing extra; `"[[0"` still gets the refusal that names it.
- **Field runs measure Haiku 4.5, not the current Haiku.** `field/run-case.sh:19`
  and `field/run-suite.sh:35` pin `claude-haiku-4-5-20251001`; `haiku` now
  resolves to `claude-haiku-5-5`, which built 21/21 right parts on ParCAD where
  4.5 built 23/24 on the easier briefs and 0/2 on the plate stand. Every past
  "small model" number in PERCEPTION.md and the field cases is 4.5's. Default
  to 5.5 and say which in each table. *Done 2026-11-09:* `haiku`, `sonnet`
  and `opus` in the harness are the 5.5 models, and PERCEPTION.md says which
  Haiku its results were measured on.
- **A right part the model cannot verify goes out unvouched.** Haiku 5.5, plate
  stand: two of three ParCAD stands passed every requirement and the model
  still wrote STATUS: PROBLEM — it could not confirm the peg count, the rows'
  spacing or the lean from what the replies give (Sonnet did the same once).
  The verdicts measure printability and fit; nothing answers "are there 18 of
  these, 28 mm apart, leaning 10° outward". The *requirements first* idea
  (New capabilities, 2) is the fix. *Re-measured 2026-11-09* on main after
  requirements first (Haiku 5.5, the bench's exact P-arm prompt, the seed held
  out, graded by `grader/grade.py` on stock OCP): 1/3 right and vouched (it
  wrote checks), 1 right and unvouched (no checks; it doubted the root blend
  where the slots cut it, a specific doubt rather than the bench's "cannot
  confirm the count"), 1 wrong (root blends refused at every radius it tried)
  and reported as PROBLEM. No wrong part was claimed done. Open: the trial
  that wrote no checks still could not vouch.
- **`read_docs` has no search.** Haiku 5.5 called `read_docs({ query: … })` 8
  times in 2 trials (`haiku55/plate-P-haiku55-1`); the tool takes `topic`,
  `section`, `detail`. Either accept `query` as a search over section names and
  text, or name `section` and the contents list in the refusal. *Done 2026-11-09:*
  `query` (or `search`) lists every section and entry whose name or text has
  the words, in every topic or in `topic` alone, the most words matched first,
  each with the `topic` and `section` that read it. Field case
  `find-it-in-the-docs`, Haiku 5.5, 4 trials per host: on 0.0.18 no trial
  tried `query`; on the new host 4/4 searched first, with no refusal. Every
  trial on both hosts answered right and reached the section, and the rounds
  did not drop: the model sends the search beside the two contents reads, not
  instead of them.
- **Tool schemas carry non-standard `uint` formats.** schemars writes
  `"format": "uint"` / `"uint64"` on every count; OpenCode logs "unknown format
  uint ignored" for each on every start, and a stricter client could refuse the
  schema. Map them to `integer` with `minimum: 0`. *Done 2026-11-09:*
  `mcp::without_number_formats` drops every format on a number or an integer,
  `double` included, from each tool's input and output schema. schemars
  already writes `minimum: 0` on an unsigned count.
- **`.union()` given an edge selection says "not a function".** Haiku 4.5, plate
  stand: `.union(base.edges(…))` threw a bare "not a function" at that line.
  Name what `union` takes when an argument is a selection. *Done 2026-11-09:*
  `split` refuses an edge or corner selection, and anything that is neither a
  shape nor an options object. The message says what the booleans take, how
  to treat the edges instead, and to pass `base` rather than `base.edges(…)`.
- **A face's listed area misreads spline faces.** Found while making the
  part's volume and area the B-rep's (2026-10-13): `Shape_faces_json` in the
  vendored wrapper reads each face with `BRepGProp`'s fixed-order rule, which
  put a spline hook's wall 5.8 % and a six-lobe fit's 0.6 % off the adaptive
  integral. `list_entities` and the viewport's face listing quote those
  areas. Integrate each B-spline face adaptively there too, as the part's
  area now is (docs/GOTCHAS.md, "A part's volume is the B-rep's, except on
  derived surfaces"), and time it on `fitted-ring`.
- **The area integral costs a fitted ring 0.76 s.** The part's area is
  `BRepGProp`'s adaptive integral now, 4–100 ms on an ordinary part and 0.76 s
  on `fitted-ring`, whose 187-pole inset wall the volume integral already
  takes 0.78 s over (both in the mesh phase, `serve::measure`). Find where the
  time goes — the planar caps' many-pole boundaries or the walls — and whether
  the two integrals can share it.
- **A vertex treatment's `edges` is not what its `.expect` counts.** Found
  while making the edge count agree (2026-10-13):
  `box(20, 20, 20).vertices(">X and >Y and >Z").fillet(2)` reports `edges: 3`,
  the edges meeting at the corner, while `.vertices(sel).expect({ count })`
  counts corners, so pasting 3 fails with "matched 1". Report the corner count
  for a vertex target — the vertex arm of `select_edge_target` in
  `backend.rs`, through `TreatmentEdges` to `parcad_evaluation::Treatment` —
  and add a case beside `fillet-counts-a-split-rim-once`. The same arm reports
  no convex/concave split, so a corner where a seam meets an outside edge
  never carries `mixed_corners`; classify the incident edges there too. *Done 2026-11-09:*
  a vertex target reports its corner count, and its incident edges are
  classified off the logical edges they are pieces of, so `mixed_corners` can
  fire there. Case `fillet-a-corner-counts-the-corner` holds `edges: 1` and
  the closed-form 7949.835 mm³; the corpus is 233/233.
- **The editor never shows `mixed_corners`.** The warning reaches agents in
  every reply and the window's snapshot carries it, but `app/src/state.ts`
  types a treatment without it and the treatment hover
  (`app/src/treatment-info.ts`) says nothing, so a person who writes the
  retainer's fillet by hand gets no sign it took the rim too. Show it in the
  hover beside the edge count. *Done 2026-11-09:* the hover reads it from the last
  evaluation, so it shows before the kernel's target arrives: a warn row,
  "1 concave, 1 convex; dihedral: \"concave\" or \"convex\" keeps one
  kind", under the edge count.
- **The head-to-head, finished: 288 graded trials.** Haiku 4.5
  (`claude-haiku-4-5-20251001`, not the current Haiku), six briefs, four
  trials each: ParCAD 23/24 right and 1 wrong part reported done; text-to-cad
  8/24 and 15; kernelCAD 5/24 and 15; build123d 5/24 and 19 (p < 1e-5 each).
  On the three briefs ParCAD has no special case for (plate, lidded box,
  notch): 12/12 against 5, 3 and 1. Sonnet and Opus are right with every tool,
  partly by knowing OCCT workarounds. ParCAD ran as 0.0.11. The two ways a
  model went wrong with it — a selection spanning both kinds of corner, and
  `.expect` after a treatment — are fixed (2026-10-13, field cases
  `round-only-the-seam` and `expect-after-the-fillet`). Before quoting it:
  rerun on a release carrying them, add briefs chosen outside this repo and
  briefs that separate strong models (fit to a real object, an edit that
  changes topology, an overhang), and publish the harness.
  `research_notes/hands-on/h2h/RESULTS.md` has the tables.
- **Then Haiku 5.5, a real part, and Chinese models (same day).** Haiku 5.5,
  seven briefs × 3: ParCAD 19/21 and 0 wrong parts claimed done (the other two
  right but unvouched); build123d 17/21 and 2; text-to-cad 12/21 and 3;
  kernelCAD 12/21 and 5 — a narrower gap than 4.5's, widest on the 0 mm wall.
  The plate stand (`examples/plate-stand.js` as a brief, graded on its
  requirements) separates more: Opus is right with every tool, Sonnet loses
  kernelCAD, Haiku 4.5 fails everywhere, ParCAD included — a part in loose
  pieces that `print_check` passed, and now fails (`eval/field/does-it-hold-together.md`).
  DeepSeek v4.1 Flash, GLM 5.3 Flash and Qwen 3.8 Flash through
  OpenCode sit near the ceiling with every tool; ParCAD is the fastest arm with
  every model (DeepSeek 44 s against 134–201 s). Field runs still default to
  Haiku 4.5 (`field/run-case.sh:19`, `field/run-suite.sh:35`).

### What made modelling harder, from the head-to-head transcripts (2026-10-13)

72 ParCAD trials across Haiku, Sonnet and Opus; 27 hit at least one error or
refusal on the way (7 of those are the boss's export refusal, which is the
point). Counted by trial, most-hit first:

- **`edit_part`'s exact-text `old` missed** — 4 trials (Haiku, Sonnet), mostly
  on a second edit after the first changed spacing or quotes. Candidates: match
  ignoring whitespace runs when that match is unique; quote the nearest line in
  the refusal. kernelCAD's `set_param` (edit a named parameter, no text to
  match) is the other shape this could take for the common "make it 100 long". *Done 2026-11-09:*
  an `old` found nowhere exactly is looked for again with every whitespace
  run read as any run and `'` as `"`; found once, it is applied and the
  reply's `matched_loosely` names the edit, found twice it is refused as
  before. A miss now quotes the nearest line, the one sharing most of the
  words of `old`'s longest line. Deterministic and unit-tested; no field case
  provokes the miss on purpose, so no before/after number.
- **A DSL name as a local is a parse error** — 2 trials (`const inset`).
  Parts run as `new Function(...names, source)`; wrapping the source in a block
  (`"{" + source + "\n}"`, same line numbers) lets a part's own `const` shadow a
  DSL name. That would also retire the rule that every new export is a
  compatibility change. Check QuickJS, the editor's type service and
  `editor_types.rs` agree before relying on it. *Done 2026-11-09:* every runner
  (`engine.ts`, `importPart`, `tools/run.ts`, `script.rs`) compiles
  `__parcadPartBody(source)`, the source in a block that opens on a line of
  its own. The editor's type service already wraps a part in a function, so
  it accepted the shadow all along; external editors run no diagnostics.
  Reading the export above the part's own declaration is a ReferenceError,
  which QuickJS words as "clearance is not initialized" with no line, so each
  runner adds which declaration hides it. `which-name-is-taken`, the field
  case for the old refusal, is retired with it.
- **`fillet(selector, radius)`** — 2 trials (Sonnet), and this bench's author
  wrote it too. The refusal names the fix; taking either order when one
  argument is a number and the other a selector would remove the round trip
  without guessing. *Done 2026-11-09:* `Shape.fillet` and `Shape.chamfer` are
  overloaded to take either order, and the reference shows both overloads and
  not the implementation behind them.
- **The same signatures fetched every trial** — `read_docs` sections `box`,
  `cylinder`, `Shape.fillet` 15–16 times each, `sphere` 8, after the `dsl`
  index 50 times. The ten most-used signatures in the index reply would save a
  call or two per trial. *Done 2026-11-09:* the `dsl` contents carries the
  signatures of the ten entries the bench's transcripts fetched most
  (`MOST_READ` in docs.rs, counted over 96 trials). Field case
  `four-holes-ten-in`, Haiku 5.5, 4 trials per host: section reads 10 → 6
  and MCP calls 24 → 18, every volume right on both; a small sample, and
  trials still open `box` or `cylinder` for the rules.
- **`wait_s` on one tool, not its sibling** — 1 trial sent it to `edit_part`.
  Small; same parameter names across the script tools. *Done 2026-11-09:* edit_part
  takes `wait_s` like set_script, open_project and restore_snapshot, and a
  test holds the four to the same name.

### Kernel work for a strong-model session (Fable or Opus, high effort)

Ranked by what the bench and the competitors make urgent; each is already
described where it lives:

1. **The tag that makes the saucer crawl** — **done 2026-11-05**. Lineage
   bookkeeping, as guessed: a tag's face list doubled at every boolean layer
   that split a face on the same domain (GOTCHAS, "A tag's face list doubled
   at every boolean layer"). Below under the planter saucer.
2. **`check_motion`** (queue item 5's mechanics witness) — **done
   2026-11-05** as the `turns` and `slides` check kinds: a body's clearance
   certified at every pose of a turn or a slide on the exact solids, a latch's
   bite with `catches`, the reply carrying the axis, the range and the
   transform at the worst pose (`checks.motions`). docs/PERCEPTION.md §24.
   Limo, QymCAD and STEVE Studio all check motion; it was the feature gap the
   bench showed. **Mechanisms — done 2026-11-06:** `mechanism: {...}` beside
   the bodies drives several on one input (a joint and a law per body, `on`
   to ride another), and `moves` and `pushes` checks are certified over the
   coupled travel (`checks.mechanism`); the chat viewer plays the whole
   mechanism on one slider. `eval/field/does-the-lever-keep-pushing` went from 0/8 SOUND to 6/8
   on Haiku 5.5 (its `why` has the rest). Left: gears (a range is a ratio, so
   a pair can be driven, but no case measures a mesh yet), a screw (turn and
   slide at once), the window's scrub.
3. **The G2 blend** behind `.smooth()` / `.squircle()` — built 2026-10-14,
   below under the planter saucer; what is left is the three-edge corner.

### New capabilities, from the competitor research (2026-10-13)

Not fixes: things nobody in the field has, which widen what ParCAD's verdicts
are worth. Leon's read is in brackets.

1. **ParCAD as the verifier for anyone's part** [yes]. A light server, or tool,
   that takes any STEP — from text-to-cad, Fusion, SolidWorks, a person — and
   returns ParCAD's verdicts: walls, overhang, fit, between bodies, validity.
   No competitor blocks a bad part; this rides their reach instead of fighting
   it. `probe_step_export` is half of it already.
2. **Requirements first** [yes] — **done 2026-11-04**, docs/PERCEPTION.md
   §23. `size: { is }`, `holes` (measured by rim on the exact solid) and
   `feature` (off `tag_extents`), the server instructions opening with the
   rule. Haiku 5.5 modelling the bench's plate and notch briefs went from
   0/16 to 14/16 trials writing the request as checks; handed a colleague's
   misread script to check, 0/8 on both hosts wrote one (the fix was right,
   from `tag_extents`, and unvouched). Left: strong models and the bench's P
   arm unmeasured; holes with no circular rim; a feature's orientation; and
   the translation from "10 mm in" to `(±30, ±15)`, which the model still
   does itself.
3. **A verification certificate in the 3MF** [interesting]. The verdicts and
   the script's hash in the file's metadata, shown by a slicer or on
   MakerWorld/Printables, which now require AI disclosure.
4. **A second-kernel witness.** SMLIB (usd-brep, Apache-2.0, builds here in
   18 s) rebuilds the part and the reply says whether two independent kernels
   agree on volume and validity. Its own failures on ParCAD's hard cases
   (`research_notes/usd-brep-smlib.md`) say it is a witness, not a backend.
5. **Declared relations resolved as a tree** [think later]. `mates: [{ place:
   "lid", on: "base", along: "-z", clearance: 0.5 }, …]` in any order; most
   assemblies have no loops, so each relation is one measured placement applied
   in dependency order — declarative, as models like, with no constraint
   solver. A loop (a linkage) is refused by name. Pairs with `check_motion`.
6. **Close the physical loop** [ask Klim]. After a print, a few caliper readings
   or a photo come back, ParCAD compares them with the model and tunes
   clearance for that printer.
7. **The head-to-head as a public leaderboard** [later, needs polish]. Open
   grader, briefs and transcripts; anyone submits a tool.

### Found designing ParCAD web's planter saucer (2026-09-16)

- **Which OCCT step drops a union's input.** Refused since 2026-09-17 (GOTCHAS,
  "A union that drops solids"); still unknown is where the fuse loses it, and
  whether a fuzzy value or another grouping builds it instead of refusing.
- **Delabella meshes faster and does not close.** Measured and reverted; the
  repro, the numbers and what it does not break are in GOTCHAS, "Delabella,
  OCCT's other triangulator". Worth a minimal C++ report upstream one day.
- **A tag on a union of many curved solids makes it crawl** — **fixed
  2026-11-05**. The same saucer (a dish unioned with 37 revolved B-spline
  bumps, 39 nodes) built in 1.3 s untagged and ran past 120 s with
  `.tag("saucer")` on the union. It was the lineage bookkeeping: each fuse
  split the shared bottom face on the same domain, the unify pass merged the
  pieces back, and the tag's face list — a `Vec`, never a set — doubled per
  fuse, 2^37 entries. `EdgeLineage` now keeps each name's faces and edges
  unique by sub-shape identity; the saucer builds tagged in its untagged time,
  and a tagged union of 24 overlapping tools went from 20.7 s to 47 ms
  (`eval/cases/tagged-stack.json`, GOTCHAS "A tag's face list doubled at
  every boolean layer", docs/notes/tag-lineage-doubling.md for the
  measurements).
- **`.smooth()` / `.squircle()` build, measured G2 (2026-10-14).** A fourth
  fillet section inside OpenCASCADE's own machinery
  (`vendor/occt-sys/patches/0006`): the rolling ball's rails with a quintic
  whose curvature at each contact point is the face's own, so the blend is
  curvature continuous where a fillet is only tangent. After each build the
  angle and the step in normal curvature between every blend and its face are
  measured along every rail (`curvature_jump_per_mm` in the reply, 1e-13/mm
  and below on the corpus, where a fillet reads 1/R), and anything over 0.05°
  or 1 % of 1/R is refused. The saucer's bumps are now domes eased in with
  `smooth(2)`, 37 stripes in 2 s. `eval/field/does-it-ease-in.md` asks a
  model for a soft corner and the measured step: 2/2 SOUND on Haiku 5.5, both
  trials reaching for `smooth()` and quoting the field. Prior art, the choice
  and the numbers:
  research_notes/g2-blend.md; the trap it leaves, GOTCHAS "A smoothed
  three-edge corner is not even tangent". **Open: a G2 corner patch.** Where
  three smoothed edges meet, `ChFi3d`'s generic corner is 2.8° off tangent
  against these blends, so that selection is refused before the kernel is
  asked and `.vertices().smooth()` was removed. An n-sided patch with
  curvature constraints where `PerformThreeCorner` runs today (GeomPlate with
  order-2 constraints is the candidate, approximate and measurable) would
  lift the refusal; SMLib's corners are only G1 too, so there is no prior art
  to copy. A strong-model kernel session, and the patch is the place.

### Found recreating the Fusion steam top (2026-09-24, landed 2026-11-09)

The part is a 1 mm turned bell blended to three bent tubes, open at every
mouth: Fusion's Revolve, Sweep, Shell with faces picked. Written that way here
it hit five refusals in a row, three of them naming a fix that did not exist.
What it took landed from the `revolve-inset` branch on 2026-11-09: `revolve`'s
`wall` (a turned wall, exact), an inset outline allowed `by` past the axis,
`shell` measured against what a shell is instead of a 1e-6 volume identity, and
`shell(t, { corners: "sharp" })` (GOTCHAS, "`shell` refused every revolved
B-spline wall" and "A sharp shell"; DSL_GAPS, "hollowing a part with faces left
open"). The inset half of that branch was already on main by then, measured
point by point (GOTCHAS, "Every outline with an inward corner"). Left:

- **`shell` with faces left open.** The Fusion route. OpenCASCADE's
  `MakeThickSolid` takes the faces to remove, but its offset aborts on the
  blended union with either join, so the switch is not the work; a cavity
  built another way is. One measured route is the steam top's own: offset
  each solid before the union and blend the cavity `t` larger, exact for the
  turned wall (`revolve`'s `wall`) and for a `pipe`, measured at the seams.
  Check prior art (FreeCAD's Thickness, CadQuery's `shell`, both on the same
  OCCT call) before building.
- **A face selector.** `open: [...]` needs one, and nothing selects faces
  yet; tags name a node's faces, which is the base.
- **The inner blend is 2.5 where theory says 3.** A 2 mm fillet on the
  outside offset 1 mm inward is a 3 mm round; measured, the wall at the three
  bores' seams read 0.85 mm at 3 and 1.00 at 2.5. The seams run into each
  other in the neck, so the concentric relation may not hold there; unexplained.
- **The faithful recreation is not in the repo.** It builds in the user's
  parts folder (`fusion360/steam-top-4-holed-v1-v6`: 39 faces, 8967.9 mm³ by
  its mesh on 2026-11-09, against Fusion's 8975.8; its header has the STEP
  probe at 8971.2) from the export's own curves, with the cavity drawn as a
  second revolve rather than through `wall`, while `eval/targets/fusion360/`
  still throws naming Patch. Moving it up needs a corpus case with a budget:
  the build alone takes 20 s, the corpus's default.

### A flat part in several colours, from a picture (2026-12-18)

Asked for: a 60 mm keychain matching a picture, in four colours for an AMS,
as a 3MF. The model traced the picture by eye into `svgPath` strings, then
placed each of eleven paths with a hand-worked `.at()`: its own drawing put
the racket's handle inside the outline, and the placement moved it 10 mm out
into the air. It drew 44 views in an hour, every one `front`, `back`, `iso`
or `bottom`, so it never saw the face. The print check judged each colour
body as if printed alone (`above_bed_mm` 0), so a decal past the edge, decals
0.2 mm above the face and eight overlapping pairs raised nothing, while
"`brand` is 10 separate pieces" (a word's letters) came first. The 3MF held
12 objects and no colour. The run line was retold to the user as "ParCAD
stopped further builds".

The whole chain, and where ParCAD stood: the picture never reaches the server;
pixels to outlines is done by eye; each `svgPath` is centred on itself; colour
layers are stacked by hand; the print check has no notion of layers of one
print; views are the model's guess; the 3MF loses colour. "Picture to keychain"
on its own is already solved by the printer's maker (MakerLab's Image to
Keychain; Bambu Studio's "Import SVG as color regions", merged 2026-12-03),
so ParCAD's reason to do it is a picture on a part with a function, edited in
words afterwards and measured.

**Landed the same day:** a view that looks across a flat part (thinnest
extent at most a fifth of the next) carries `edge_on`, naming the views that
see its face; `svgPath(d, h, { viewBox, width })` centres a path on the
drawing's viewBox, so paths traced from one picture line up as drawn; the run
line opens "3 builds in a row were refused, and building still works"
(docs/PERCEPTION.md §37).

**Landed 2026-12-19:** `printedTogether({ base, logo })` under an object's
name in the returned object (`NamedBody::printed_together`, feature
`printed-together`); the 3MF writes such bodies as one object of parts and
every body's `.material({ color })` as an `m:colorgroup` of its own
(`threemf.rs`); bodies that touch, differ in
colour and are not gathered get `printed_apart` in evaluate_part's and
export_part's replies, naming them and the call. Opened in Bambu Studio
02.09.02.65: two objects, four colours mapped to slots; in OrcaSlicer 2.5.4
the parts of an object come in uncoloured (docs/GOTCHAS.md, "How slicers
read a 3MF's colours and objects").

**Left, in order.**
1. *OrcaSlicer's parts.* Orca colours only whole objects from a 3MF it did
   not write; a part's filament would need Bambu's `model_settings.config`.
   Revisit if Orca users ask, or if Orca reads `pid` on component objects.
2. *The print check across layers:* a colour region with nothing under it, two
   regions that overlap, a region narrower than two lines (about 0.9 mm), a
   light colour thinner than 0.6 mm over a dark one. A word's letters in
   pieces is no finding for a layer.
3. *A picture in, traced.* `svg(text, height)` reads a drawing into a body
   per colour since 2026-12-19 (below), so a trace only has to produce SVG.
   ChatGPT passes a file the user uploaded to a tool that lists it in
   `_meta["openai/fileParams"]`; Claude does only for directory connectors,
   in beta. vtracer (Rust, MIT, colour, wasm) traces on the server into an
   SVG written beside part.js and counted in the account's storage; the
   privacy page then names a picture given to trace. A field case in four
   colours holds it.

**Landed 2026-12-19, an SVG drawing by colour.** `svg(text, height, { width })`
in `dsl.ts` over `app/src/svg-file.ts`: paths, rectangles, circles, ellipses,
polygons, groups, `transform`, `fill`, `fill-rule`, `<style>` class and
element rules, `currentColor`; a body per colour where it shows, later
shapes over earlier ones, each wearing its colour and centred on the viewBox. A clip to the whole frame (every Figma export) is
passed over; text, clones, images, gradients, strokes and other clips are
refused naming the editor's fix. Held by `eval/cases/svg-colour-layers.json`
(a stretched circle, a mirrored polygon, a class colour, each volume in
closed form) and `app/src/svg.test.ts`. Left: an SVG file beside part.js
(the text is pasted into the script today).

**Real drawings, 2026-12-20.** The first version built 3 of 17 flat bird
emojis whole (Fluent, Twemoji, 78 mm wide); all 17 build now, and
so do 660 more emojis taken at random from the same two sets, each colour's
area within 2 % of its painted pixels and no two colours interfering. 260 of
the 660 were used to find the faults; of the other 400, two failed when first
tried and were fixed. The birds also build 20 and 200 mm wide. Reading a
30-shape peacock takes 0.4 s in the sandbox and 200 shapes 2.8 s.
The drawing is settled in the plane before anything is extruded, so no colour
is cut from another: docs/GOTCHAS.md, "A drawing is settled first". Held
by `eval/cases/svg-outlines-that-touch.json`, `svg-shapes-apart.json` and
`app/src/svg-regions.test.ts`, which paints random drawings on a coarse grid.

**Left:** one ring that sits exactly in its hole was measured as interfering,
130 mm³ shared, with both bodies built right (a Fluent peacock redrawn with
round eyes, 200 mm wide, `#00d26a` and `#fff478`; one drawing of 717 builds).
The fault is in the pair measurement (`fit_measured` in `backend.rs`), where
the kernel's common solid took the ring for part of the plate.

### Holes sized for the printer (2026-12-15, landed)

**Landed:** `holeDiameter(thread, kind)` and every hole helper sized by
`brief({ holeFits })`, and by `holesPrintSmallerByMm` where `drawHolesLarger`
asks for it; a brief after the holes, `holeCoupon()`, and the reply's `holes`
and `holes_note` (docs/DSL_GAPS.md, "a hole sized for the printer"; docs/
GOTCHAS.md, "A number does not say which call returned it";
`eval/cases/hole-coupon.json` and `holes-of-one-size.json`;
`eval/field/size-the-holes-for-my-printer.md` and
`holes-before-the-printer-is-measured.md`). Measured on Haiku 5.5 and
Sonnet 5.5, both thinking arms, 4 trials each: with a tested pilot and a
shrink given, 15/16 SOUND (before, 15 of 16 right by typed literals and one
correcting the tested pilot again); with nothing said about the printer, 16
of 16 draw the standard's pilot and ask (before, 4 of 16, and 5 drew an
invented 1.7 mm one).

**Left:**
- **Heat-set inserts.** The hole is the insert maker's number for that
  insert, and the sources disagree (CNC Kitchen measures printed holes
  0.25 mm small and advises adding 0.2–0.3; a third-party chart says
  4.0–4.2 for an M3 insert, a university guide OD − 0.3). An `"insert"` kind
  whose standard is the maker's datasheet, given with its source, and a
  coupon row for it.
- **M1.6.** Not in `METRIC_FASTENERS`; small motors and displays use it, so
  their holes stay literals.
- **Counterbore sizes.** `counterbore()` is the ISO 4762 head plus 1 mm. DIN
  974-1, as two suppliers' charts reproduce it (the standard is paid), agrees
  at M2.5, M3, M4 and M6 and not elsewhere: M2 4.4 against 4.8, M5 10 against
  9.5, M8 15 against 14, M10 18 against 17. Changing it moves every part's
  counterbores, so it waits for the standard's own table.
- **One kind, two sizes.** A head recess that is a shallow counterbore in
  one place and a deep pocket a driver reaches down in another wants two
  sizes for one head; a kind has one.
- **What fits PLA and PETG.** The self-tap target is a rule for ABS.
  Bambu Lab publishes drawn sizes for its own screws in PLA and PETG, upright
  and on their side, without a method; a screw maker's table for printed
  plastic would replace the ABS rule as the uncalibrated default.
- **A hole that is an extruded circle.** Only cylinders, cones and the hole
  helpers' cutters are followed and measured; a helper's number drawn as an
  outline sizes the hole and is not listed.
- **Discovery.** One Haiku trial in 8 still typed the numbers it was given.
  The evaluate_part description does not name
  `holes` yet; saying it there wants its own field round.

### A press fit that cracks its hole (2026-12-12, landed the same day)

**Landed:** `press_fit` in the verdicts, written beside `form` when nothing
fails; the worker's `BodyFit::press_fit` (`crates/parcad-occt/src/press_fit.rs`)
and the sentence (`crates/parcad-evaluation/src/press_fit.rs`); `brief({
material: { name, strainAtYieldPct | strainAtBreakPct, source },
holesPrintSmallerByMm, fitsTestPrinted })`; `eval/cases/press-fit-rings.json`;
`eval/field/does-the-pin-crack-its-hole.md`. Measured after, same requests,
Haiku 5.5 ×4 and Sonnet 5.5 ×2 on the dowel: 6 of 6 asked the user for the
printer's hole and the filament or offered a coupon (before: 0 of 6), 5 of 6
drew a looser bore (Ø4.9–5.05, before Ø4.8–4.9), none wrote a number into
the brief that the user had not given; the bearing seat, Haiku ×2: no
`press_fit` in any reply. What follows is the reasoning it was built on.


A pin pressed into a printed hole splits the plastic around it, and the usual
fix is a slit in the hole or the pin. Today an interfering pin and plate read
as `depth_mm` (the radial interference) and the wall around the hole as a
thickness, and nothing joins them into "this cracks".

- **The stretch is geometry, and needs no material.** A closed ring pushed
  open by δ at radius r stretches its bore by δ/r, whatever its wall: 0.1 mm
  into a Ø5 hole is 4 %, into a Ø20 hole 1 %. That is why a slit works: with
  the ring open there is no hoop to stretch, and the halves bend as beams.
  A coaxial interfering pair could report it as a press fit, with δ, r, δ/r
  and whether the ring is closed.
- **When it is too much needs a material**, which is the `MATERIALS` item
  above, still blocked on a sourced number; a filament's own datasheet
  (elongation at break, with the print direction it was measured in) is the
  citable first source, a coupon the better one.
- **The printer adds its own interference.** Printed holes come out small, so
  a fit drawn at zero is already a press fit; that is `fit(kind, nominal)`.
- **The ways out are variants, each measured**: less interference, a slit
  (then the beam's bend, which is `check_flex`), crush ribs, the pin printed
  lying down (`.printedUp()` already says which way a body prints).
- **The premise holds (run 2026-12-12).** Two requests over MCP, neither
  naming cracks: a 608 bearing pressed into a block, a Ø5 steel dowel pressed
  into a plate; Haiku 5.5 ×4 and Sonnet 5.5 ×2 each, parcad 0.0.48. All 12
  drew a press fit, and all 12 drew it by the same absolute rule, 0.05–0.1 mm
  a side whatever the diameter: Ø21.8 or Ø21.9 for the bearing (0.5–0.9 %
  stretch), Ø4.8, Ø4.85 or Ø4.9 for the dowel (2–4 %, and 4–8 % once the
  hole prints the 0.1–0.2 mm small the models themselves cited). Every reply
  measured the interference exactly (`depth_mm` 0.1, 0.075, 0.05) and passed;
  none slit the hole, and one in twelve said the word "crack".
- **Opus 5.5 and the web change the number, not the reasoning.** The dowel
  request on Opus 5.5, ×2 with no web and ×2 told to look things up: Ø4.9
  twice (2 %), then Ø4.95 and Ø5.0, each trusting the printer to shrink the
  hole. The web arm came back with rules of thumb and Bambu Studio's hole
  compensation; no trial of the sixteen computed a stretch or named a
  material limit.
- **What has a source, and what does not** (researched 2026-12-12):
  - *The geometry is closed form.* Bore strain δ/r is exact for a rigid pin
    and needs no simulation; Lamé gives the pressure from E. The plastics
    makers' annular snap-fit rule is the same quantity (Covestro, "Snap-Fit
    Joints for Plastics": ε·d), halved when both parts give.
  - *A limit has sources, loose ones.* Covestro's single-assembly rule: about
    70 % of yield strain for an amorphous plastic. Prusament PLA yields at
    2.9 % (TDS v1.1), PETG 3.5 %, ASA 3.4 %, so roughly 2–2.7 %. Break strain
    across layers spans 1.65 % (Polymaker ASA) to 7.5 % (Bambu PLA Basic): the
    vendors disagree fourfold on one polymer. No source measures a printed
    ring to failure.
  - *The printer's shrink has no table.* Measured undersize of desktop-printed
    holes is roughly constant in absolute terms, 0.12–0.5 mm (Popescu et al.,
    Appl. Sci. 13(1):41, 2023), so it matters most on small holes, and slicers
    now compensate it (Bambu Studio's auto circle contour compensation). Only
    the user's own printer, or a coupon, can say.
  - So: ParCAD computes the stretch always; compares it to a limit only with
    the source named in the reply (a small table of datasheet values, or the
    user's filament); states the printer's shrink as a range until a coupon
    gives the number. The same strain limit serves a snap-fit cantilever.
- **How often, measured against real complaints** (2026-12-12; the count
  and its method are in untracked notes): about 1 in 40 complaints about a
  printed part is a press fit, 1 in 10 of the fit complaints. Of those, too
  tight 165, too loose 99, cracked 21. So the note leads with the hole the
  printer makes (stated by the user, from a coupon or the slicer's hole
  compensation, the same way as the material) and offers the coupon; the
  crack limit is its second sentence, for the few that need it.
- **Shape: a side note, never a door** (decided 2026-12-12). Press fits are
  niche, so the reply says nothing until the geometry itself is one:
  - It exists only for a round body sunk coaxially into a *printed* body's
    hole: a bought or reference pin in a printed plate. Two bought or sheet
    bodies, a printed pin in a bought hole, a part with no interference: no
    line, ever. A bought body is still never judged itself.
  - Below the lowest stretch any datasheet allows (1.65 %), it is silent: a
    608 seat at Ø21.8 (0.9 %) never hears of it.
  - Above it, one sentence beside `form`, written like it only when nothing
    fails: the measured fit (Ø4.8 on Ø5, 0.1 mm a side, the bore stretches
    4 %), that this filament's limit is unknown, one question for the user
    (which filament, or has a test print settled it) and the ways out (a
    slit, a looser hole, a three-hole coupon).
  - The script stating the user's word settles it, and no material table is
    kept: filaments outlive any table (carbon-filled, TPU, whatever ships
    next). The model states the number with its source, e.g. `brief({
    material: { name, strainAtYieldPct | strainAtBreakPct, source } })`, and
    ParCAD applies the plastics makers' rules to it (about 70 % of yield for
    one assembly, half of break where there is no yield), quoting the number
    as stated with its source, never as measured. The note asks for that
    exact number and its datasheet, since a model told to look things up
    came back with rules of thumb. The user saying a test print settled it
    silences it. A model's own `why` on a check does not.
  - An elastomer (a stated limit in the hundreds of percent) never trips the
    stretch; what it loses is grip over time, which nothing here measures,
    so the note does not judge hold.
  - Nothing joins the server instructions or the tool list; a `gotchas` entry
    in `read_docs` carries the detail.
  - How it splits. The worker measures, per pair of a printed body and a
    round body sunk into it (geometry, so a Fable session): the shared axis,
    the bore's radius, δ (`depth_mm` already is it), whether the printed
    body's section through the deepest point holds the bore as an inner wire
    (a closed ring) or opens it to the outside (a slit), and whether the
    axis runs with the way the body prints. The evaluation crate turns that,
    `brief`'s stated material and stated hole offset into the sentence, the
    DSL takes the two stated numbers with their source, `read_docs` gets the
    gotcha, a corpus case holds a closed and a slit ring, and the field
    cases are the bearing and dowel requests above.
  - Measured before and after on the dowel and bearing requests: the note
    must move the dowel's hole, slit or question, and leave the bearing's
    reply byte-identical.
- **The field runner loads the user's global `CLAUDE.md`.** Running from the
  run's own directory keeps a checkout's file out, not `~/.claude/CLAUDE.md`:
  one trial above answered a rule from it. `--setting-sources project` keeps
  it out (checked: asked about that rule, a trial with the flag knows nothing
  of it), and belongs in `run_one`.

### Found asking a model for small figures (2026-12-09)

- **The first layer's outline is held by a unit test and a measurement, not
  by the corpus.** `outlines_first_layer` in `print.rs` is tested on made-up
  readings; that a real cone on its base passes and the same cone on its side
  or upside down fails was measured once on a host. A corpus case cannot
  record a print verdict yet.
- **`rotate` aborts on a cone unioned with a sphere and turned twice**:
  `Standard_NullObject: BRepAdaptor_Curve::No geometry`. Not reduced yet.
- **An overhang sentence lists every bridge it found.** On a figure with many
  small ledges the sentence carried some sixty "other bridges", down to
  "0.134 mm over a 3 mm drop". It wants a count and the worst few.
- **What hangs is listed face by face, never by what drew it.** On one figure
  four discs were 80 % of the area facing down and none of the eight listed
  faces said so. `made_by` knows the line that made each face.
- **`form: plain` fires on a figure made of spheres**, counting the seams
  where they meet as sharp outside edges.

### Left from the hole nobody checked (2026-12-23)

A knob with a 0.5 mm slit where a D-shaft goes passed every verdict. The reply
now measures every hole and pocket and names the ones no check reads
(`openings`), and `holes: { across: [5.5, 6] }` checks one that is not round:
docs/PERCEPTION.md §49, with the sections and conditions it was held to and
what it does not see. A hole that is big enough and the wrong shape is read
against the body drawn in it, by the widest gap: `atMost`, §50.

- **`check_fit` reads the least gap alone.** 3 of 40 trials that had to show a
  shaft fits asked it and nothing else, and a hole of the wrong shape passes
  there. The measure in `openings/loosest.rs` takes any two shapes.
- **The window does not say it.** The verdict is in the reply a model reads.
  A line in the Problems tab, lighting the opening's walls, wants a design of
  its own first; the worker already sends the faces. It must also call
  `service::read_sized_holes`, as every tool does, or a hole its helper sized
  is listed as unread.
- **A slot open at an edge and a notch are left to `feature`**: no walls close
  round them.
- **A countersink has one size**, its hole's, so one of the wrong depth is still
  silent.
- **`union` leaves a ball on a bore's wall as a body of its own.** A
  `sphere(0.9)` centred on the wall of a D-bore, away from the flat, comes back
  whole and unfused: 12981.63 mm³ in 2 separate bodies, where 12980.05 mm³ in
  one is right and is what the same ball turned a quarter about x gives. The
  7 of the 797 holes measured in §49 that read wrong are these.
- **`role: "hole"` still selects only full circles** (docs/DSL_GAPS.md §6). The
  loops `openings.rs` finds are the inner boundaries that fix asks for.

### Left from the unmirrored pair (2026-12-11)

docs/PERCEPTION.md §38.

- **Only round faces, and only planes square to an axis.** A slot, a boss
  with flats, a snap or a rib moved off its mirror place is not seen, and
  neither is a part whose mirror is turned.
- **One body at a time.** A screw whose hole in the lid is not over its post
  in the base is two bodies disagreeing, which no rule here reads.
- **Two holes on one line across the mirror are passed.** An 80 mm plate
  with four rounded corners and two countersunk holes on its centre line, at
  x = -28 and x = 10, gets no verdict; the same two at y = 5 and y = -3 are
  flagged. A pair level with each other has a mirror of its own (x = -9
  there), which is how two holes centred on a boss off to one side stay
  silent. Passing it only where something else mirrors about that plane
  would catch the plate; how many corpus parts that flags is the measurement
  to make first.
- **The model that drew the pair was not measured.** The field case is a
  review of somebody else's part. Whether a model that has just moved a
  screw for a reason of its own tells the user, or writes the brief line
  itself to clear the flag, is the case still to write. One run on record:
  asked for two holes at stated places, a model answered the flag by writing
  `asymmetric: "… as the request states"`, the request's places in its own
  words and no reason, since the user gave none.
- **The window says a pair is flagged and not why it might be meant.** The
  line lights the two holes; the mirror place they left is not drawn.

### Left from the gap beside a contact (2026-12-07)

docs/PERCEPTION.md §36.

- **A pair too dear to search gets no `gap_mm`.** Two bodies of B-spline
  faces lying close over a wide area are given up before the first distance
  (`SEATED_SEARCH_COST`), and the reply then reads as it did before: a
  contact and no gap. A cheaper exact bound on a face pair than its box
  would let the search afford them.
- **A pin tangent to its hole reads as a contact.** The gap is measured face
  pair by face pair, and a pair that touches at one place is a contact
  wherever else it stands apart.
- **Nothing in the window shows where the gap is.** `gap_at_mm` is in the
  reply and the window's summary line has the number; the viewport lights
  nothing.
- **A lid redrawn as it prints goes through its box.** One trial of twelve
  answered the lid's overhang flag by drawing it lip up at the origin, where
  it interferes with the base by 2232 mm³, and reported the fit it had
  measured two builds earlier. `.printedUp()` says which way a body prints
  without moving it; the flag's sentence does not say so.
- **Which gap is right is still nobody's.** A printer's own tolerance would
  turn `gapAtLeast` from a number the author picks into one the brief
  states.

### Left from ParCAD web's sign-in (2026-12-06)

- **Nothing drives the page through a sign-in automatically.** `account.ts`
  has its units and the edge its test against a real host; the whole path
  (site, edge, host) was walked by hand. A test of it needs the WebAssembly
  modules built, which only `web.yml` does today.
- **No offer during a slow build.** A line pointing at the desktop app while
  a part builds was designed and left out: it belongs beside real progress
  and a way to stop the build, which the window does not have yet, and
  without them it is a pitch that interrupts work. The titlebar already
  carries "Get the app". Build the progress first.
- **No offer in the export menu.** A fourth row there ("keep it in your
  account") was considered. Three places already offer the account; add this
  one only if those three turn out not to be seen.
- **Whether anyone takes the offers is not measured.** The hosted daily
  totals count calls by tool and `/api` as one. Counting first sign-ins from
  the page, by which offer opened the panel, would say which of the three
  earns its place; it needs a line in the privacy notice first.
- **A code sent twice is told it worked: written, not live.** Back or a second
  press used to answer "That code has run out" to someone already signed in. The
  edge now says "You're signed in". Tests pass; it waits for
  `bun x wrangler deploy --env production` in `edge/`, on Leon's word.
- **The panel promises no speed, on purpose.** Signed in, a part builds on the
  hosted box, which is several times slower than the tab on a many-body part.
  Revisit the copy when the box changes.

### Left from the stated overhang angle (2026-12-06)

**A bed-edge relief is flagged like any overhang.** A part's bottom edge
chamfered or undercut a layer or two up, against elephant's foot, faces down
at a steep angle a fraction of a millimetre over the bed. The print check
reports it as overhang at whatever angle the brief states, though a printer
lays that band on the layers under it without support. No rule exempts an
overhang only a layer or two tall; one would need a layer height the part
does not carry, and would have to say so in the reply rather than pass the
face silently. Not built: `brief({ overhangFromBedDeg })` landed without it.

**The angle is the part's, not each body's.** One brief states one angle for
every printed body in the part, which is right while a part is one print job.
A part whose bodies go to different printers has no way to say so.

### A fillet that uses its face up exactly (2026-12-16, refused)

Left from patch 0014, which builds a foot that touches an edge, a corner or
another foot at a point (docs/GOTCHAS.md, "A foot that touches the plate's own
edge"). Where the foot lies along the face's edge, or along another foot,
nothing of the face is left between the two, and the part is refused. Each of
these builds 0.01 mm short, at the volume its closed form gives, and the exact part is as well
defined as the short one:

| part, 4 mm fillet | 0.01 mm short | exact, by closed form | today |
|---|---|---|---|
| a 20 mm wall 4 mm from a plate's side | 40230.56 | 40230.56 | refused |
| the same wall as long as the plate | 48412.04 | 48412.04 | refused |
| a Ø18 post in a Ø26 recess | 55261.68 | 55269.85 | refused |
| a Ø18 post 4 mm tall | 37233.86 | 37231.32 | refused |
| two 6 mm walls 8 mm apart | 66824.07 | 66824.07 | refused |

**The cause is not a missed contact.** `SplitKPart` asks which stretches of the
foot lie inside the face and is told none: the two boundary points it finds are
the ends of one segment lying on the edge. The analytic piece is dropped, and
the walk that takes over looks for a starting section with both feet inside
their faces (`StartSol`), finds one foot `ON` the boundary wherever it
tries, and stops with `ChFiDS_StartsolFailure`. The two walls get their four
pieces and fail later, in `PerformFilletOnVertex`, with the strip between them
gone. In one orientation in ten the recess passes the walk and comes back without
its cup, 4030 mm³, which `BRepCheck` rejects.

**What it would take.** The blend has to end on the face's own edge, the face
has to be removed, and the edge has to pass to the blend's surface and the
neighbour beyond it, or to the other blend. Nothing in
`TopOpeBRepBuild` removes a face because its boundary closed on itself. One
face and one edge per contact, so doing it after the fillet is worth trying
first: build 1e-4 mm short is not an answer (it leaves a sliver and the volume
is wrong), but the analytic surfaces are known, so the exact solid can be sewn
from them. Measure whether parts ask for it before starting: a rib or wall
exactly one radius from an edge is the case a person draws on purpose.

### A fillet touching the rim of a plate hardly larger than its foot (2026-12-16, refused)

A post's fillet that touches the rim of a round plate builds (patch 0014) unless
the plate is barely larger than the foot: 1600 random parts with a plate 0.1 to
20 % larger than its foot, and 1192 of them refused, every one with a radius at
most 0.92 mm over the foot's. The first that build are 0.84 mm over. The same
parts 0.1 µm to 0.3 mm short of the rim all build, so the exact part is as well
defined as they are.

Two circles of nearly one radius lie within tolerance of each other for about
0.001 mm round the contact. The 2D intersector reports that stretch, and
`SplitKPart` reads its two ends as two pieces of foot where there is one. The
contact search in `ChFi3d_ContactsWithEdge` already merges such a stretch into
one point; `SplitKPart` finds where the foot enters and leaves the face with
`Geom2dHatch_Hatcher` and does not. Start there. The part it blocks is a post
standing less than 0.9 mm off the centre of its own base, with the blend exactly
touching one side.

### Left from the unequal chamfer (2026-12-05)

- **The print check calls a bed relief an overhang.** `.chamfer(1.2, { face:
  "-z", other: 0.4 })` round a plate's bed rim comes back `flagged`: "a plane
  leans 18.4° from the bed over 37.9 mm², 0 mm up", with `.printedUp("-z")`
  offered first, which turns the relief to the top. The bevel is 0.4 mm tall,
  two layers; it is the standard answer to elephant foot and prints without
  support. An equal `chamfer(1)` on the bed rim, at 45°, is flagged the same
  way, so this is older than the unequal form and not made by it. Until the
  check knows a bevel that springs from the bed and ends within a layer or
  two, the relief is one call to write and one false flag to explain.
  `chamfer-bed-relief` records the 161.434 mm² it reports today.
- **No field run.** Whether a model asked for a bed relief finds `{ face,
  other }` in `read_docs` and writes it is unmeasured.
- **A corner where three unequal chamfers meet** is untried: the corpus has
  two meeting on a face, and a chain.

### Left from the bridge fix (2026-09-27)

**A filleted ceiling is never a bridge.** `overhang::held_edges` asks for
material 0.3 mm past a ceiling's edge and 0.3 mm below it. A concave round of
radius 0.3 mm or more where ceiling meets wall leaves that point in air, since
the round's face is tangent to the ceiling at the edge, and so does a wall
leaning outward past 45°. A filleted channel reads as an overhang face with no
bridge. It always did; the probe is older than the per-edge rewrite. The fix
walks from the edge across the faces that meet it until one goes down steeper
than the threshold, instead of sampling one point; decide how far a support may
be from the edge before building it.

### Left from the engine wave (2026-09-16)

In order.

1. **Threads at run time.** The pleated shade builds in 46 s in a browser tab
   against the page's 60 s, 28 s of it OCCT's mesher on one thread (3 s across
   14 cores natively). WebAssembly threads need COOP/COEP headers, which Pages
   cannot send — a service-worker shim is the known route; measure it in a real
   tab. Also check OCCT's parallel mode for booleans and fillets.
2. **The pleated shade meshes to 3.5 million triangles.** OCCT's mesher lays
   near-equilateral triangles, so the spacing a pleat tip needs is spent up the
   whole height too. An anisotropic layout needs an OCCT patch; it is what could
   bring the tab under 20 s.
3. **The pleated shade floats** — **fixed 2026-11-09.** The bottom slab's
   cut left it at z = 0.40; the example now lowers the part by that rim, and
   the case holds the shade tag's bounds at z 0 to 199.2.
4. **`thicken` refuses at 0.88 of the turn radius** (`FOLD_LIMIT`,
   `crates/parcad-occt/src/surfaces.rs`), set from four pleat depths on one
   shape, because OCCT's offset skin slows to under an eighth of the surface's
   speed there and meshes open. The geometry allows up to 1.0: fit the offset
   skin on its own parameters, as the walled loft does, and delete the limit.
5. **Errors that still don't name their cause:** 2 of 400 fuzzed fillets and
   chamfers are refused only by the generic mesh backstop.
6. **Skinned lofts the crossing check can't settle fall back to OCCT's
   self-intersection check**, which can time out on a loft as large as the
   pleated shade.
7. **Wall thickness between faces that meet is still sampled** (the diamond
   reads 35.584 against 35.551 before), outside the tool's stated guarantee.
8. **Surfaces left out:** `extend`, a patch from drawn curves, ruled surfaces,
   trimming a solid by a surface.
9. **Near a budget on a slower machine:** `walled-twisted-pleats` and
   `pleated-shade-box-cut` use ~35 % of theirs under WebAssembly here; a GitHub
   runner may be 2× slower.
10. **Small:** booleans nudge their inputs' tolerances (at most 4.7e-7 mm);
   haiku without thinking still quotes the 0.725 mm wall beside the feather in
   `where-is-the-sliver`.

## Release state, as of 0.0.6 (2026-09-15)

| channel | how it is fed | state |
|---|---|---|
| GitHub Release | tag `v*` → `release.yml` drafts every platform's files; a human reads and publishes | 0.0.6 published, latest |
| MCP Registry | `publish.yml` on publish, GitHub OIDC, no secret | 0.0.6 listed with macOS, Linux and Windows bundles |
| Homebrew tap | `publish.yml` needs `HOMEBREW_TAP_TOKEN` (fine-grained, contents on `ierehon1905/homebrew-parcad`); without it render the formula with `packaging/render.py` and push it to the tap by hand | 0.0.6 pushed by hand; `brew audit --strict` clean; upgraded and tested on the owner's machine |
| Claude Code community plugins | submitted by the owner 2026-09-14 11:11 UTC at platform.claude.com/plugins/submit (repo `ierehon1905/parcad`, path `packaging/plugin`); status only on the Console's "View submissions" page | under review: not in `anthropics/claude-plugins-community`'s `marketplace.json` as of 2026-09-15. The submission text says Apple silicon only, written before 0.0.6 |
| winget | `publish.yml` needs `WINGET_TOKEN` (classic, `public_repo`) for Komac; the first version was submitted by hand | [microsoft/winget-pkgs#435026](https://github.com/microsoft/winget-pkgs/pull/435026) from the fork `ierehon1905/winget-pkgs`: CLA signed, every validation stage passed, awaiting a moderator. Its description discloses it was AI-generated |
| ParCAD web relay | `relay/`, `bun x wrangler deploy` from the owner's Cloudflare account; the site needs `VITE_PARCAD_RELAY` at build time | deployed 2026-09-17 at <https://parcad-relay.ierehon1905.workers.dev> |

Neither secret is set, so both of those jobs skip with a notice until the owner
adds them. A release needs the build test first: dispatch `release.yml` on
`main` and tag only when all three platforms are green — 0.0.6's first test
found a clearance measured twice that timed the 20-turn thread case out on every
runner.

## How a queue item is run

Each item above ran as one background agent session in its own git worktree,
then was reviewed here before it reached `main`. What made that work, and what
a new session should keep doing:

- **The brief** names the item in this file, the docs to read first, and asks
  for *prior art evaluated and why chosen or rejected* before any design
  (OCCT samples, CadQuery/build123d, FreeCAD, established tools), with licence
  fit: MIT/Apache crates; Apache code portable with attribution; LGPL read
  only, and every change to `vendor/` recorded in its PARCAD-CHANGES.md; MPL
  file-level.
- **Safety rules in every brief**: start a host with scratch
  `PARCAD_PROJECTS_DIR` and `PARCAD_SEED_DIR` before any `parcad call` or
  `parcad tools` — a bare `parcad` command hosts against the real project folder and
  seeds parts into it, which one session did; never push, never touch `main`,
  never force-push, no repository settings; commit with `TZ=UTC`; wait for long
  commands to finish (a session once stopped "waiting" on a background gate that
  was gone); build native with `PARCAD_OCCT_PREBUILT` pointed at an existing
  `target/release/build/occt-sys-*/out`.
- **Evidence asked for**: closed forms with independent derivations in
  `eval/cases/`, the corpus unchanged except where a case says why, a field
  case run for anything a model reads, and renders of what was built.
- **Review before merge**: re-derive the recorded numbers by hand; diff every
  existing case's expectations against `main`; check the project folder and
  its `.seeded` were not touched; rebase on `origin/main` and run `tools/check.sh`;
  try the feature on a part the session did not write; look at the renders; then
  fast-forward `main` through the pre-push gate. Remove the worktree afterwards —
  each holds 5–9 GB of `target/`.
- **Outward-facing actions** (a pull request, fork, comment or submission outside
  the owner's repositories) get an explicit yes for that action first, and say
  up front that they were AI-generated.

---

## 1. Shipping — what still stops a second machine

- **Signing.** The `.app` is unsigned and un-notarised, so a second Mac meets
  Gatekeeper before it meets the kernel; nothing is signed on any platform.
  See "Waiting on a decision".
- **The updater has not delivered a real release yet.** The app checks
  GitHub Releases and installs signed updates (packaging/README.md, "The
  updater"). 0.0.6 and earlier have no updater, so their users reinstall by
  hand once. It was tested locally from a fake older build. Homebrew's
  `parcad` is updated by `brew upgrade`, not by this.
- **The Linux and Windows bundles have not been opened on a desktop**, and the
  Homebrew formula is macOS only. Linux arm64 measures 109 of 110 (the fillet
  bisection in `refuse-unblendable-junction` lands on 1.25 mm) and is not a
  release target.
- **Linux x86_64 refused the `untriangle-v3` seed part** *(fixed)*. Two of
  its mesh edges came out open there and nowhere else — arm64 under GCC and
  Clang agree to the triangle. Not the compiler: BRepMesh left each twisted
  wall's straight ruling as one boundary link however far the normal turned
  along it, and the interior chased that turn in a chain of nodes closing
  on the ruling that only the pass cap ended — on x86_64 at 0.0008 mm from
  the ruling, inside parcad's 0.001 mm weld, which fused the two walls' last
  nodes into one vertex; arm64's rounding stopped a pass short. Vendor patch
  0005 splits a boundary segment where the normal turns more than an
  interior link may, a node both faces share; docs/GOTCHAS.md has the
  mechanism.
- **`pipe-tee` is refused in an emulated x86_64 container, and builds on
  real x86_64.** Under GCC 13 on Ubuntu 24.04, run as linux/amd64 in Docker
  on Apple silicon, the self-crossing check reads its 2 mm blend as a face
  crossing itself near (22.636, 0.000, 24.068) and refuses it. The v0.0.7
  release run (35214816552) built it on a real ubuntu-22.04 x86_64 runner
  under GCC 11 to the same numbers as macOS, 134874.46 mm³ and 12824
  triangles, and Windows x86_64 passed too. The container differs in
  compiler, libc and CPU emulation at once, so which one moves the exact
  intersector is not isolated; a container reproduces CI's result only where
  the two agree, as `untriangle-v3`'s did.
- **A stale sidecar ships silently.** `tauri build` does not run
  `tools/build-worker.sh`: a missing staging copy fails loudly, a stale one
  bundles last week's kernel and measures parts confidently with it. Free to
  close.

## 2. Depth over breadth, and the shape question behind it

**Measured rather than assumed.** Twenty-one of the reference corpus's Fusion
documents were exported and counted. Thirteen have surfaces this kernel cannot
make; fifteen are more than one solid; Loft and Sweep each appear in six designs,
more than Revolve, which we did build. The counts and their caveats are in
[DSL_GAPS.md](DSL_GAPS.md), "What twenty-one real Fusion 360 designs actually
needed" — evidence about priorities, not a specification.

Two honest readings, which are different products:

- **Narrow.** Machined metal: brackets, fittings, manifolds, flat faces and round
  holes. parcad is already unusually good here, the missing shapes barely matter,
  and "the only CAD an agent can use *and* verify" is a stronger position than a
  weaker Fusion. Recommended.
- **Wide.** Flowing surfaces and multiple solids. Long, serious, and a direct
  fight with tools that have had twenty years.

**This is a product call, not a technical one, and it is not made yet.** Nothing
below this section should be started until it is: the two readings disagree about what
is worth building next, so building either first is a bet placed early.

## After the laptop holder — what one part's worth of friction left open

On 2026-09-12 a model built a VESA-mounted V holder for a 16" MacBook Pro
and the day's cost went into [DSL_GAPS.md](DSL_GAPS.md) §9 and
[SELECTORS.md](SELECTORS.md). Most of it was fixed the same day: selectors
by angle, feature and length, four kernel defects, a table of real objects,
a fit check, lines and hulls in the plane, and three field cases that a
small model reads SOUND. What is left, in the order it would pay:

1. **A sketch the model can see.** The one input that moved the design was
   a drawing over the render, done on a phone through a throwaway page. In
   the app it is a canvas over the viewport, a PNG beside `part.js`, and one
   MCP call that returns it. Half a day.
2. **The rest of the selector proposal**: `faces()` as a query, `any`, and
   the compact string lowering to the object form so there is one spec.
   SELECTORS.md §3 lists them. A day.
3. **Construction geometry in the graph.** `line2d` and `hull` are
   arithmetic on the script's own numbers; a line taken *from a built edge*
   needs the graph to carry it, which is OP_ROADMAP's construction-plane row
   and the real "place against geometry". A week, and the product call in
   §2 above applies.

   **Measured again 2026-12-12.** A local 35B model asked for a phone stand
   (back at 65°, a 10 mm lip, a phone 11 mm thick) took 13 minutes, and one
   6.5-minute thinking block of them (16.5K tokens) was placement arithmetic:
   440 decimal numbers and about a hundred sin, cos and tan, to put a tilted
   panel and a reference phone where the base already says they go. Ten lines
   of it stayed in the script. Two tiers, cheapest first: frames on primitives,
   which the DSL knows without the kernel (a box's faces and edges as origin,
   normal and in-plane axes that follow `.at` and `.rotate`, and placement
   against one: on this face, from that edge, tilted, offset); then frames read
   off built faces after booleans and treatments, which is this item. The same
   request as a field case measures the first tier: minutes, thinking tokens,
   wrong placements.

   **The first tier landed 2026-12-13** ("Placing one shape against another",
   below); frames read off built faces are still this item.

## Tool calls answered as errors — measured 2026-12-19

The Claude directory's health card flags any MCP server whose tool results
come back `isError` more than 5 % of the time; ParCAD read 20.8 % over its
first 144 calls, data through 2026-12-17. The hosted totals (`parcad stats`)
split the 148 errors of 2026-12-17 to 19 (1,294 calls):

- **32 meshing backstops** (`no_node_meshing`): 14, 16, then 2 a day, against
  1 in the 27 days before. Put down to the warm worker's open mesh, deployed
  with 0.0.59 on 2026-12-18, but 9 came on 2026-12-20 and 2 by midday on the
  21st. Looked into on 2026-12-21, on the seeds and the corpus alone:
  - *The warm worker is not what is left, as far as 14 958 edited builds can
    say*: a fresh one refused everything it did.
  - *Fresh workers refused sound solids, and that is fixed.* A part that meets
    itself along a line, and one the kernel broke, are still refused, and now
    name the operation; a blend under zero says what a blend is.
    docs/GOTCHAS.md, "A mesh refused on a sound solid".
  - *Which of these the hosted ones were is not known.* The totals now say, by
    the check and the op whose result failed it (`mesh_touching_difference`,
    `solid_broken_chamfer`), or `no_node_mesh_open` and the like where no op
    is found: `mesh_open`, `mesh_touching`, `mesh_cracked`, `mesh_inside_out`,
    `mesh_faces_missing`, `mesh_volume_off`, `solid_broken`. `no_node_meshing`
    is the mesher itself failing, and an STL or STEP that could not be written,
    counted there until now, is `no_node_exporting`. Read `parcad stats` a few
    days after the release that carries it: `mesh_touching` is the model's to
    correct, and `mesh_open` or `solid_broken` is a kernel defect to find.
  - *Open*: a `smooth()` breaks `smooth-blend-has-no-edges` with one corner of
    its outline moved 1 mm, so that it kinks inward by 17°: the edge the blend
    ends on there is 0.55 mm loose. docs/GOTCHAS.md, "A vertex on the seam that
    no seam edge reaches", says what is known of it. The chamfer over a tangent
    floor that stood here was another defect, and is fixed in the kernel.
- **12 builds stopped at the time limit**, measuring and overhang: kernel time,
  the ranking below.
- **5 `read_docs` topics that do not exist.** Which names a model reaches for
  is not recorded; the closed set of causes should say whether it was a
  document or an entry, and the miss answered with the nearest.
- **The rest is the model's own input refused with the fix**: 45 kernel
  refusals of its geometry, 23 script errors, 15 saves and edits the verdicts
  refused, edits whose `old` text was not there. Since 2026-12-21
  `evaluate_part` answers a script that does not build as an ordinary result,
  since that is what it is asked (GOTCHAS, "A script that does not build is an
  answer"); a tool that wrote nothing and a call that was wrong stay `isError`.
  Fewer of either comes from docs and examples a model gets right first time.

2026-12-19 alone, every client: 17 of 373, 4.6 %. Read the card again once its
data passes 2026-12-19.

## Kernel time — measured 2026-12-13

Asked for as an open hunt: where building and measuring a part spends its
time, and the largest costs made smaller, each measured before and after.
[notes/where-kernel-time-goes.md](notes/where-kernel-time-goes.md) is the
ranking, made before anything changed: of 134 s of kernel time over 259 parts,
meshing 23 % (three heavy parts), `thicken`'s wall 20 % (the pleated shades),
then pairs, overhang, the edge census, lofts and booleans; most parts cost a
few milliseconds a stage, and the large sums are a few heavy parts with one
dominant stage each.

**Landed**, each exact: every reply the corpus's 274 scripts, the 29 seed parts
and the survey's text parts produce is the same parsed JSON before and after
(timings apart), except nine shelled, offset and thickened parts whose mesh
differs between two runs of the *old* worker too (below), and the corpus
passes unchanged.

1. *A point classification no longer maps the whole solid.* occt-sys patch
   0012: `BRepClass3d_SClassifier::Perform` built an edge-to-faces map of the
   solid for every point, read only when a ray meets an edge. 62 % of the
   classifier's time in a union's kept-input check; every point-in-solid test
   goes through it.
2. *The facet sag is measured side by side.* `facet_sag_between` asked ten
   thousand nearest-point queries on one thread; each reads only its point,
   so the runs go to every core and the largest is taken in order
   (`a_facet_sag_reads_the_same_on_every_thread`, to the bit).
3. *A leaf is built once, at the origin.* A revolve, extrusion, loft, sweep,
   torus or thread is built at the origin and moved anyway, so the build
   cache keeps it there and moves it on a hit (`moved_from_origin`;
   docs/ARCHITECTURE.md, "One worker serves many requests").
4. *One projector per face.* Listing a shape's edges with their faces
   projected each edge's point with a fresh `GeomAPI_ProjectPointOnSurf`,
   rebuilding its 44 × 44 sample grid every time; `Face::normals` initialises
   one per face and asks it per point, to the bit. Every fillet and chamfer
   selector and every edge census reads that list.
5. *The census reads the edges drawing found.* Each body's logical edges were
   grouped twice, for the drawn edge lines and again for the finish census;
   now once, kept with the body's measurement, so a warm request groups none.

Interleaved medians of five, in-process (`examples/bench_graph.rs`), release
OpenCASCADE, load 5 to 6, whole evaluate in ms:

| part | before | after | what moved it |
|---|---|---|---|
| `twisted-planter` | 2870 | 1780 | 2 |
| a 22-letter label sunk 0.2 mm into a plate | 585 | 454 | 1 (build 445 to 368), 4, 5 |
| `spur-gears` | 937 | 672 | 4, 5 |
| `shifted-gear-pair` | 940 | 727 | 4, 5 |
| `pipe-tee`, `plate-stand` | 876, 1292 | 840, 1226 | 4 % and 5 %, in runs repeated both ways round |
| `spur-gears`, evaluated again unchanged | 114 | 58 | 5 |
| the label, a letter typed near the front, letters drawn at their own origin | 258 | 200 | 3 |
| twelve revolved pegs, the circle widened | 43 | 37 | 3 |
| three-line plate, label raised, label engraved, text on a cylinder, bracket, wash bottle, screw-top jar | — | — | within noise, at most 7 % |

ParCAD web runs the same Rust and the same patched kernel on one thread, so
2 changes nothing there and 1, 3, 4 and 5 apply as they are. It was not
measured: the Emscripten SDK on this machine has no `node_modules` in
`upstream/emscripten` (`acorn` is missing), so the wasm worker does not link
until `npm ci` is run there.

**Left, in the order they would pay.**
1. *Text gains from 3 now that a letter is drawn at its own origin* (landed
   the same day): `text()` and `svgPath()` draw each piece in its own frame
   and place it with `.at()`, turned with `.rotate()` along a circle, spiral
   or path, so the same letter is the same subtree wherever it stands. On a
   warm worker, interleaved medians of five, build in ms: a 20-character label
   engraved, a letter inserted at its start 216 to 176 and its last character
   changed 205 to 175; raised, 183 to 149 and 174 to 144; `OOOOOOOO` built
   cold 165 to 128 and a ninth `O` typed 185 to 131; a word round a circle,
   a letter inserted 127 to 104. Built once from nothing it is no slower
   (engraved 203 to 186, raised 172 to 162, circle 112 to 110), and the text
   cases' volumes are the same bits, `text-word-width` apart at 3e-14 mm³. A
   letter turned along a curve hits whole, since a turn builds what it turns
   at the origin; a flat letter's counters are still cut where it stands
   (about 4 ms each), and a glyph extruded as one face with its counters as
   inner wires would make it one leaf and drop the cut, which needs `holes`
   on `Op::Extrude`. What an edit still pays is the union of the letters and
   their cut into the plate.
2. *The same nine parts mesh differently from run to run on one worker*
   (`offset-filleted-cutter`, `shell-filleted-box`, `shell-of-a-union`,
   `shelled-box`, `thickened-tube-sides`, `thickened-pleat-cylinder`, both
   pleated shades, `pleated-shade-box-cut`): positions, faces, mass and
   overhang in the last digits, and `thickened_mm` on the shades, which is read
   on a mesh `walls_at` makes in parallel. "The same bytes" in
   docs/ARCHITECTURE.md does not hold for them before any of this; which mesh
   step depends on thread order is not found yet.
3. *A ray parallel to a face builds an `Extrema_ExtPS` per face.* After 1,
   35 % of what the sunk label's classifier still spends is constructing and
   freeing that object for each face its ray runs alongside; one reused per
   call is the same projection, if `Initialize` is shown to reset all it reads.
4. *A bolt in its nut* is 0.3 to 1.25 s for one pair, all of it
   `BRepExtrema_DistShapeShape` between two helical B-spline surfaces, which
   already runs on every core.
5. *Meshing a long boundary.* On `walled-twisted-pleats` 32 % of meshing is
   `CSLib_Class2d` testing each inserted node against the face's boundary
   polygon, a linear scan of thousands of points; an index of the polygon's
   segments by `v` gives the same answers only if it keeps the scan's order of
   sign changes.

## Text on a part — landed 2026-12-13

Wanted for labels, legends and model codes on instrument-like parts. Asked
again 2026-12-12, wider: text from a font or an SVG, the moves a section
already has, projection onto a face; and on 2026-12-13, at least what Fusion
and Inventor do (text on a path, wrap to a cylinder or cone, emboss, engrave)
plus a sphere.

**Landed, with no kernel change.** `text(content, size, height, options)` and
`svgPath(d, height, options)` in `dsl.ts`: a solid centred like a primitive, to
`.cut()` or `.union()`, flat along X or placed by `on`.
- *The font* is Overpass SemiBold (OFL), picked from a sheet of four built as
  parts for the thickest strokes (0.49 mm at 4 mm capitals) and Cyrillic;
  `app/fonts/README.md` says how it was cut and why. `app/fonts/glyph-table.ts`
  turns it into `app/src/glyphs.ts` (a string per glyph, parsed only when a
  script lays out text, so the sandbox pays nothing to load it), and
  `glyphs.test.ts` fails when the table is stale.
- *The name* is `text`, the word OpenSCAD, CadQuery and build123d all use; a
  part's own `const text` shadows it, which `__parcadShadowedBuiltinMessage`
  explains. `svgPath` rather than `svg`, which a script would name a string.
- *Minimum stroke:* each glyph's thinnest stroke is measured into the table —
  the smallest disk touching two sides of a stroke that face each other, away
  from corners, so the notch where an arch meets a stem is not a stroke. `text`
  refuses strokes under `minStroke`, 0.3 mm by default (the print check's
  floor), naming the size that holds it.
- *Placement* (`on`, the `TextPlacement` type): along a circle (`flip` for
  the bottom of a coin, `fit` all round), an Archimedean spiral, or a smooth
  curve through points; wrapped round a cylinder (with `pitch`, a helix), a
  cone or a sphere, each letter projected along the surface normal at its
  middle, or every letter along the text's middle normal with
  `project: "parallel"`. Every kind is one entry in `PLACEMENTS`: a flat kind
  says where each piece goes in XY (and is drawn there, no extra nodes), a
  solid kind gives a frame on its surface, its radius and a shell `height`
  thick about it; prisms deep enough for the sag, clipped to the shell, are
  shared. `text` and `svgPath` both hand it pieces, so a new source or a new
  surface changes neither.
- *Cut through:* `height` thicker than a wall cuts it; `stencil: true` keeps a
  bridge across every counter so O, A and B stay joined
  (`text-stencil-through`: one body, four without).
- *Speed:* a run of quadratics whose joins lie exactly in line with their
  controls is one quadratic B-spline, so an `o` is one wall face instead of
  eight: a 22-letter label went from 1.0 s to 0.2 s, a three-line plate from
  4.4 s to 1.2 s, the area held to the table to nine digits (`text.test.ts`).
  Raised letters stand on the face (height `r` at `t + r / 2`): sunk, the
  union's kept-input check classifies every buried face and the build doubles.
- *SVG:* the `d` of a `<path>` (every command; arcs exact when circular, a
  certified `curve` entry when elliptical), `nonzero` or `evenodd`, scaled by
  `scale` or `width`, flipped so it reads as drawn. Crossing subpaths and a
  whole `<svg>` file are refused with the fix.
- *Held by* `eval/cases/text-*` and `svg-ellipse`, each against a closed form
  (a glyph's area, a word's advances and kerning, a rectangle through an
  annulus for the cylinder), and `eval/field/engrave-a-label.md`.
- *A part's own font* (2026-12-13): `text("…", 5, 1, { font: "Label.ttf" })`
  lays out a .ttf or .otf in the folder of the part laying it out — an
  imported part's own. `crates/parcad-font` reads it in Rust with ttf-parser
  (MIT/Apache) into the `glyphs.ts` table: on Overpass all 300 lines, metrics
  and kerning come out byte for byte (`tests/built_in.rs`), the disk measure
  included; a grid around each sample keeps the result exact and cut
  Chalkduster's 10,000-point glyphs from 5.4 s to under one (Overpass's whole
  table 1.1 → 0.33 s; Georgia, Caslon, Luminari 0.04–0.12 s for 19
  characters). The host caches measured glyphs by the file's bytes; the sandbox
  (`readFont`), the window and ParCAD web (`/api/font`) and `tools/run.ts`
  (the `parcad-font` binary) all read through it, and a script's cached build
  is keyed by its part and dropped when a font it read changes. A medallion in
  Georgia Bold Italic and DIN Condensed built 20,835.706 mm³ and 391 faces in
  the window, through `parcad call` and from `tools/run.ts`'s graph alike. CFF
  cubics are `{ bezier }` entries; outlines that cross (Chalkduster, Bradley
  Hand, variable fonts) are refused naming `fontTools.ttLib.removeOverlaps`.
  Held by `text-own-font` (Overpass's `o` as cubics in
  `eval/scripts/cubic-fixture.otf`: 56.418 mm³ and 127.687 mm², the quadratic
  glyph's to the digit) and tests in `parcad-font`, `script.rs` and
  `text.test.ts`.

**Left, in order.**
1. *The print check failed ordinary lettering* — fixed 2026-12-13. The field
   case found `PUMP 2` failing engraved and raised on its letters' own points;
   a plain star failed the same way. The worker now tells a corner one outline
   drew from a cut that grazed a feature, and the print check flags it when it
   stands the way the part prints and loses at most 1 mm of point; docs/GOTCHAS.md,
   "A sharp corner drawn in an outline failed the print check". Engraved and
   raised alphabets now flag; a grazing cut, a 6° spike, a star on its side and
   a 0.2 mm fin still fail.
2. *A letter bent onto the surface* (Fusion's wrap) rather than projected per
   letter: the same outline mapped by arc length, so a wide letter on a thin
   cylinder keeps its width. Per-letter projection is exact as a projection
   and indistinguishable while a letter is small against the radius; bending
   needs curves on the surface built in the kernel.
3. *An SVG file from the project folder*, read before the kernel the way
   `importPart` reads a part. The file's text already works, pasted into
   `svg()` (2026-12-19, "A flat part in several colours, from a picture").
4. *On a built face*: on a primitive's face it works since 2026-12-13,
   `text(…, { on: plate.face("+z") })` ("Placing one shape against another",
   below); on a face after a boolean it waits for frames read off built faces.
   A torus, or any surface of revolution, is one more `PLACEMENTS` entry.
5. *Kernel speed for repeated shapes, text first.* Landed 2026-12-13 (see
   "Kernel time — measured 2026-12-13", item 1 of what was left): a leaf is
   built once at the origin and moved, and each letter is drawn in its own
   frame, so a repeated letter is built once and an edited label rebuilds
   only what moved. Left: a glyph as one prism with its counters as inner
   wires, which drops the counter's cut and makes a flat letter one leaf.
6. `svgPath`'s thinnest stroke, which is not measured; the print check reads
   raised outlines after the build. (A second weight or an italic is a part's
   own font now.)
7. *A part's own font, the rest.* Each cubic is a face of its own (the fixture's
   `o`: 21 faces against 4 as quadratics); a smooth run of cubics is one cubic
   B-spline with double knots, spans in the ratio of the handles at each join,
   as `glyphSection` already does for quadratics — measure the kernel time
   before and after on a CFF word. ParCAD web reads a font in a tab's parts
   but has no way to put one there yet: dropping a .ttf onto the window, into
   the open part's folder, is the missing half (through ui-reference first);
   a hosted account has no way to add one either. And no field case has put
   "letter this in my font" to a model yet, so whether one finds `font` in
   `text`'s entry is unmeasured.
8. *A third kind of file beside part.js* (a STEP or an STL brought in). Fonts
   are the second after `importPart`, and each kind repeats four pieces: a
   route, a sandbox native, the window's fetch-and-rerun (`PartNotLoaded`,
   `FontNotLoaded`) and a read the script cache records (`Reads`). Before a
   third, fold them into one: `projects::font_path` becomes a file-in-part
   resolver with the extension rule left to the caller, and `Reads` one list
   of (kind, part, file, digest). A STEP or an STL does not take the font's
   path, though: the script never needs its contents, so the DSL writes a
   graph node naming the file and its digest (both caches then see a changed
   file) and the worker reads it — OCCT reads STEP exactly; an STL is
   triangles, a solid only once sewn, which wants refusal rules of its own.
   The medallion's raised italic letters also fail the print check where two
   of them meet at 52.6° — item 1 again, from a font that kerns letters into
   each other.

## Placing one shape against another — first tier landed 2026-12-13

The research thread, numbers and transcripts' reading are in
[notes/relative-placement.md](notes/relative-placement.md).

**Landed, with no kernel change.** `shape.face("+z")` is a frame on a flat face
of a box, a cylinder's or cone's end, an extrude (ends and straight walls) or a
part torus's end, followed through `.at`, `.rotate`, `.mirror`, `.scale`, cuts
and fillets; `frame(x, y, z)` starts one of the script's own; `Frame.at`,
`edge`, `tilt`, `turn`, `flip`, `over` (a world point) and `facing` (a
direction) move it; `shape.in(frame, anchor)` places a shape in it, the anchor
(`"bottom"`, `"bottom front"`, …) naming which point of the shape's exact
bounding box lands on the frame; `.rotate(axis, deg, { at })` turns about a
pivot. The phone stand is `box(80, 4, 100).in(base.face("+z").edge("+y").at(0,
-20).tilt(25, "+y"), "bottom front")`, no trig and no half sizes. Text's
placements build the same `Frame`, and `on:` takes one. Held by
`app/src/frames.test.ts` and seven `eval/cases/frame-*` closed forms; twenty
real parts rewritten with it build identically (notes/relative-placement.md,
"Step 8").

**What it measured.** On Claude models the premise is cost, not failure: before
the change Haiku, Sonnet and Opus placed every part of four field cases right,
Haiku spending 5–15K thinking tokens a part and hand-typing decimals that left
two phones 0.000 mm inside their stand. After, Sonnet used frames in 16 of 24
trials, Opus in 3 of 12, Haiku in 1 of 24, and neither correctness nor cost
moved. With a sentence pointing at `in` in `rotate` and `at`, the entries
Haiku always opens, Opus took frames in 7 of 12 and Haiku in 3 of 24: Haiku
read the sentence in every phone trial and kept its trig. A user's desk controller, whose
agent wrote its own local-to-world helpers, rebuilds identically with two
frames in place of five of them; on an edit to it, Sonnet and Opus were right
6/6 through the script's own frame and Haiku never got a build, and what every
model paid for was reading a 143K-character script and building 66 bodies.

**Left, in order.**
1. *Frames read off built faces* (tier 2): a face after a union, a shell or an
   offset (cuts and fillets keep the face as made since 2026-12-13), named by
   its tag, which the kernel already follows. The script runs
   before the kernel, so either the script runs twice (like `importPart`) or the
   graph carries a placement node the kernel resolves; the second composes and
   is a graph feature. notes/relative-placement.md, "Step 6", has the design.
2. *Haiku's wrong placements are rounding, and the reply is where it looks.*
   Every inexact Haiku placement in both rounds was a hand-typed decimal: a
   phone 0.000 mm inside its stand, a hole a cubic millimetre short. A pair
   interfering by under a micron could be called rounding in the reply, naming
   `.in(face)`. The server instructions are the other lever and are at their
   2048-character limit (a clause naming `.in(face)` puts the hosted text 51
   over).
3. *Smaller gaps the rewrites found*: `repeat` and `grid` in a frame's axes (a
   grille on a side face still lifts its grid into z by hand); a hole drilled
   from one face across two walls needs its cutter lengthened by hand, and a
   flush end changes the part silently.
4. *Large parts on the agent surface*, found on that desk controller and not about
   placement; measured in "A large assembly: its checks and its files" below.
5. *A frame on a cylinder's or sphere's side* at a parameter, which text's
   `PLACEMENTS` already compute for themselves. (A point in a frame's
   coordinates, that controller's world-to-local helper, is built:
   `toLocal`, `toWorld` and `reach`, docs/notes/relative-placement.md Step 9.)

## A large assembly: its checks and its files — measured 2026-12-13

The desk controller above (56 bodies; 142 checks: 106 clearances, 19 turns
through a travel, 14 contacts, 3 slides) is what a large part costs a model,
and almost none of it is geometry. Installed 0.0.39 worker, one host, under
`taskpolicy -c utility` at load 15 to 21; wall time of `parcad call
evaluate_part` with `timeout_s: 600`:

| what was evaluated | wall | build (`kernel_ms`) |
|---|---|---|
| the assembly, cold | 185.5 s | 27.0 s |
| the same after one key's dowel holes changed | 160.7 s | 0.36 s |
| that change with its checks removed | 0.87 s | 0.17 s |
| one key alone, from its own file | 0.14 s | 0.07 s |

- *The checks are the time, and an edit pays for all of them.* The build
  cache already rebuilds only what changed (27 s to 0.36 s); the 142 checks
  are judged again in full, one after another, whatever moved. On the
  light-pipe edit to that part (18 trials, Haiku, Sonnet and Opus), 14 trials
  hit `evaluate_part`'s 20 s default two or three times each.
- *Its agent split it into files, and every file carries the whole library.*
  The project came as 26 scripts: the assembly and one per printed body, each
  a copy of the same 1261-line, 106K-character library followed by one
  `return` of one body. A helper changed is a change in 26 places: a part
  cannot share code, since `importPart` hands back shapes and a project holds
  one `part.js`. The library's 65 function signatures are 1.6K of its 106K.
- *Reading it is the other cost.* `read_project` of the 143K-character
  assembly is hidden whole by the client; Sonnet made up to 32 `evaluate_part`
  calls in a trial, most of them to read the script by making it throw.

**Landed:** a motion check is its units — each pair, and a long clearance
pair in spans of its range — each kept under its two bodies' build keys,
swept side by side on copies of its own, longest first, and carried into the
next request when a request's time runs out (docs/ARCHITECTURE.md, "One
worker serves many requests"). The 120 checks that are not motions were 0.9 s
and already read kept pairs; the 22 motions were 151 s. Before spans and
deadlines the key edit went from 152 s to 2.5 s and cold from 180 s to 110 s,
every reply byte for byte the old one.

**Left, in the order they would pay.** Prior art for each: incremental
builds keyed by content (Bazel, Buck2's DICE, Salsa, Shake, "Build Systems à
la Carte"), longest-processing-time-first scheduling, and conservative
advancement for continuous collision (FCL; Tang, Kim and Manocha).
1. *What one unit costs.* Cold, the controller's slowest pair was the rotor's
   full turn inside the shell, 55 s whole, after a 27 s build that is itself
   past the 20 s default. Profile that unit first: if its time is exact
   distances near a tight margin, a certified lower bound from the two
   meshes (the distance between them less both deflections) settles most
   steps without the kernel; if it is the number of steps, that is the margin.
2. *A unit stopped at a deadline loses its work.* Spans bound a unit by its
   travel, not its time; on a busy machine a span can still outlast a
   request. Keeping a stopped sweep's frontier — the intervals not yet held,
   with what is proven on the rest — in the worker resumes it instead.
   What it costs, measured 2026-12-15 on one variant of a large assembly
   (iterate worker): 359 s in one tool call, 674 s by the window's 2 s steps,
   which keep one slow unit each and drop what the other cores had begun. Two cheaper ways were tried and lose. Letting the units beside the
   first one run on made one step longer than 150 s, because the kernel
   spreads a single long distance over every core already; 10 s steps were
   behind 2 s ones after eight minutes, with fewer units in.
3. *Sweeps kept across a worker's life.* A restart pays the cold cost again;
   a unit's answer on disk under a digest of its two bodies' keys, its
   context and the worker's build makes it near nothing, at the price of a
   mesh made by another process, which the fresh-mesh rule above already
   makes the shapes' own.
4. *The unit that failed last time first.* Only the order changes; a
   failing check, the usual state while editing, decides sooner.
5. *Mesh reading can abort.* `Mesh::read` computes normals with
   `BRepLib_ToolTriangulatedShape::ComputeNormals`, which threw
   `gp_Dir() - input vector has zero norm` uncaught on a mesh made with the
   wrapper's raw `Mesher` settings (`hinged-box`); `MeshSettings` meshes do
   not, but the call is unguarded.
6. *Modules in a project.* **Landed 2026-12-14**: docs/ARCHITECTURE.md, "A
   project in several files". part.js imports modules beside it with plain
   `import { mkSlab } from "./lib.js"`; acorn rewrites each file line for
   line in every runner, a missing export or two files importing each other
   are refused at their line, and snapshots, restores and the thumbnail's key
   cover every file. The window has a tab per file and type checks across
   them; `edit_part`, `evaluate_part`, `set_script` and `save_project` take a
   `file`.
7. *Read one file, and what a module exports.* **Landed with 6**:
   `read_project` outlines a project in several files — each file, its
   imports, and each module's exports as `signature :line` with its comment's
   first sentence, within about 3.5K characters — and returns one file,
   numbered `lines` of one, or one `symbol`, never more than 12K characters at
   once.

The controller split into 13 files (lib.js, eleven body modules, part.js;
two names moved into lib.js so no two files import each other) builds the
byte-identical graph of the one-file assembly, 2204 nodes, and each of its 25
print poses rebuilt over the same modules is byte-identical to its own file.
The light-pipe edit, same day, both hosts with the motion-check work of 2026-12-13,
3 trials per model, thinking 8000:

| | right | errors per trial | hidden replies | calls | seconds |
|---|---|---|---|---|---|
| Haiku 5.5, one file of 143K | 0/3 | 13, 10, 6 | 1–2 in every trial | 20, 22, 14 | 156, 91, 333 |
| Haiku 5.5, 13 files | 2/3 | 3, 5, 7 | none | 14, 14, 16 | 179, 260, 373 |
| Sonnet 5.5, one file of 143K | 3/3 | 3, 14, 3 | 1–2 in every trial | 16, 23, 16 | 276, 401, 236 |
| Sonnet 5.5, 13 files | 3/3 | 1, 2, 2 | none | 11, 12, 10 | 122, 108, 175 |

Every trial after read the outline and then one file or a range; none read
the script by making an edit throw. The grader marked two of Sonnet's three
LUCKY for quoting the script's comment on print orientation, not the volume,
which each measured; one before-trial is VOID for a stray tool. What still
costs is item 1: the one Haiku miss after timed out building the whole
assembly with its checks, and Sonnet built key1 alone, by an edit returning
only that body, to get past the same wait.

**Left of the files, in the order they would pay:**
- *A module from another project.* The controller's 25 print poses are 25
  parts, and to share one library they need `import { mkSlab } from
  "controller/lib.js"` or the like; today they are bodies of one project.
- *A body's checks judged again only when its graph changed* (Salsa's
  backdating, Bazel's change pruning): a library edit that moves 3 of 56 bodies
  re-measures 3 already, and still re-judges every check. Item 1's.
- *The made-by marks and treatment hovers in a module.* They read part.js's
  lines; in another tab they are off.
- *`.ts` modules.* Sucrase's `typescript` transform erases types line for
  line; the window would check them, the sandbox only erase them.

## Integrations before launch — researched 2026-09-16

Two web research passes, one on the 3D-printing side and one on CAD and the
web, ranked what to connect ParCAD to before launch. 3MF export and
`export_part`'s `open: true` are built; left of them: a 3MF has not been opened
in a real slicer, the field case `one-file-for-the-slicer` has not been run,
colour per body (`basematerials`) waits for materials to reach export, and
`open: true` has only been measured failing (no slicer on this machine).

### STEP with body names and colours — next, its own session

`vendor/opencascade`'s `write_step` uses a plain `STEPControl_Writer`, so a
part's bodies arrive in other CAD programs unnamed and grey. The XCAF toolkits
that carry names, colours and assemblies (`TKXCAF`, `TKDESTEP` via
`STEPCAFControl_Writer`) are already linked in `vendor/opencascade-sys/build.rs`
— it is a binding change, recorded in `PARCAD-CHANGES.md`, with no new
dependency.

- **Names:** each `Op::Bodies` entry's name on its solid; for a one-solid part,
  the project name.
- **Colours:** from `.material()` once the `materials` worktree lands.
- **Units:** write millimetres explicitly. The classic STEP failure is a
  25.4× or 1000× scale from a misread header unit, so a corpus case re-reads
  each export with `probe_step` and holds its volume and bounds to the build.
- **What importers show (unverified here):** FreeCAD reads colours through
  OCCT, Fusion keeps simple RGB, Onshape reportedly stopped importing STEP
  colours in 2024, and whether Fusion keeps body names is unconfirmed. So the
  docs say "where the importer supports it". Estimate 2–3 days.

### The in-chat viewer — built, not yet seen in a real client

`open_project` shows its part in 3D in MCP Apps clients (ARCHITECTURE, "The
part inside a chat"); it was checked only in the reference host from
`modelcontextprotocol/ext-apps`. Left: open it in Claude Desktop and web, where
the iframe and message size limits are the client's; a GLB export, which
`<model-viewer>` embeds and iOS AR Quick Look would use.
