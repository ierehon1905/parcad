# Field tests — questions put to a model, not to the kernel

Each file here is one case: a prompt for a small model, and above it a `---`
fenced rubric saying what the case is for and how to score it.
`field/run-suite.sh` runs all of them in both thinking arms and prints one
table; `field/run-case.sh` runs one. They are not part of `tools/check.sh` and
never will be: they cost money, they need a running app, and their result is a
*distribution* rather than a pass or a fail.

**The apparatus lives in `field/` and knows nothing about parcad.** Which
server, which tools, and that cases live here are all `field/field.toml`;
[`field/README.md`](../../field/README.md) is the method — the grades, the
rubric fields, how to read a table, why a round can be void — written for
someone whose MCP server is not this one. Read it first. The grader itself is
held still by `field/selftest.py`, which `tools/check.sh` runs: every number in
docs/PERCEPTION.md is a claim about that scorer, so a regex edited without
re-recording re-grades them all.

`eval/cases/` pins what the kernel computes. This pins what a model does with
it, which is the half that has actually been wrong — every time it has been
checked, and four times in ways no test in this repo could reach: a probe flag
read inverted, a field name read as the wrong noun, a tool never called at all,
and a field the server's own instructions named that no reply has ever
contained.

## A round against the app

```bash
mkdir -p /tmp/parcad-field-projects
cargo build --locked --release -p parcad-app --bin parcad-app
PARCAD_PROJECTS_DIR=/tmp/parcad-field-projects PARCAD_HTTP_PORT=4344 \
  PARCAD_OCCT_WORKER=$PWD/target/release/parcad-occt-worker \
  ./target/release/parcad-app &
PARCAD_HTTP_PORT=4344 field/run-suite.sh 3
```

`PARCAD_HTTP_PORT` still moves the round because `field.toml` writes the URL as
`http://127.0.0.1:${PARCAD_HTTP_PORT:-4242}/mcp`, and the config expands
`${VAR}` from the environment.

**Release, not debug.** A debug binary was measured at about 70 s per 512 px
view when renders were raymarched, where the release one takes a fraction of a
second, so every case that asks for
`views` stalls — and with four trials rendering at once the *script sandbox's*
own 5 s deadline starts firing on scripts that build in microseconds, which
reads as the model having written a loop. Measured on the same machine and the
same case: 0.27 s for a three-view `evaluate_part` released, minutes debug.

`PARCAD_PROJECTS_DIR` is not optional politeness: one case saves a part and
exports a file on purpose, and it should not land in the user's own folder. An
empty directory is the right thing to pass — the seed parts every other case
names are copied into it on first run.

Two parcad-specific ways a round is void rather than negative, on top of the
ones `field/README.md` lists. `pkill -f parcad-app` from a sibling checkout does
not know which port it is stopping, and the trials then grade VOID with "unable
to connect": stop the instance by its pid. And a tool absent from `tools` in
`field.toml` fails silently — `save_project` and `export_part` sat outside that
list from the beginning, which is precisely why no case had ever tested them,
and `probe_step_export` was allowed while unknown to the scorer, so the first
trial that ever called it would have graded VOID as a stray.

Claude Code 2.1.223 is the version that reported the `--mcp-config` server
`connected` while registering none of its fourteen tools. The one-call check
that the CLI itself can see the server, against a run's own config:
`claude -p "call mcp__parcad__list_projects" --mcp-config <run>/mcp.json`.

Both kinds of LUCKY have been seen here and the columns tell them apart:
`does-the-port-meet` produced a trial that never called the tool, and
`how-many-edges` one that called it, quoted its number and cited the script as
well.

## Behind an edge

`send_feedback` is listed only by a server an edge stands in front of.
`as-the-edge.ts` is that edge for a round: it signs a pass
for one account on every request it forwards, with a key pair it makes on the
first run and keeps in KEY_DIR.

```bash
mkdir -p /tmp/edge && touch /tmp/edge/tokens
bun eval/field/as-the-edge.ts 4398 4399 field /tmp/edge &
PARCAD_HTTP_PORT=4399 parcad serve --hosted --tokens /tmp/edge/tokens --tenants-dir /tmp/edge/tenants \
  --public-host http://127.0.0.1:4398 --edge-key /tmp/edge/edge.pub --edge-origin http://127.0.0.1:4399 &
PARCAD_HTTP_PORT=4398 field/run-case.sh eval/field/who-can-i-tell.md 1
```

Every trial is the same account, so a case that reads what an account did
before it runs one trial at a time; `who-can-i-tell` says what it seeds.
`EDGE_LOG=1` prints each request and the start of its reply. Behind
`cloudflared tunnel --url http://127.0.0.1:4398` it is a server ChatGPT's
developer mode can add as a custom MCP server with no authentication; that
reads the tools live, where the published app reads a snapshot. A build
there needs the frontend (`cd app && bun run build`) or ChatGPT refuses the
server over the missing viewer resource.

## The rubric, and what is parcad about it

`field/README.md` documents every field. Two of them exist for reasons this
project ran into: `arg` because a sectioned render and a plain one are the same
call from the outside, and `input` because a part is written inside a `script`
argument, so whether the model reached for `mirror` or wrote both halves out by
hand is invisible to every other column, the reply included.

When writing a case here, **name a part in the project folder, not a shape.**
The model reads the source through `read_project` anyway; a made-up part just
tests the DSL. The two cases that break this rule — a selector question and a
refusal question — do so because their subject genuinely is not a part.

## One bad output schema takes the whole surface down

**This has happened, on 2026-08-07, and it cost a day.** `probe_step_export`
returned `Json<serde_json::Value>`. A `Value` has no schema, so schemars emitted
an output schema with no `"type"`, and a client that validates `tools/list`
rejects **the entire array** over one bad entry. Every model saw no parcad tools
at all, while the endpoint went on answering `tools/list` correctly to anything
that asked it directly.

`tool_output_schemas_are_acceptable_to_a_validating_client` in `mcp.rs` is the
regression, and it fails with the offending tool's name. The diagnosis that
finds it in a minute rather than a day is to ask the CLI for the server's
health, which is the one path that prints the parse error instead of swallowing
it — `--mcp-config` reports only `connected`:

```bash
CLAUDE_CONFIG_DIR=/tmp/probe-cfg claude mcp add --transport http parcad http://127.0.0.1:4344/mcp
CLAUDE_CONFIG_DIR=/tmp/probe-cfg claude mcp list
```

`✔ Connected` means the harness is live and a red run is about parcad.
`! Connected · tools fetch failed — …` names the malformed schema, and no case
should be rewritten off a run made in that state. `CLAUDE_CONFIG_DIR` keeps this
out of the real config; auth does not follow it there, which is fine, because
`mcp list` never needs to run a model.

## The cases

| case | tool under test | what it is for |
|---|---|---|
| [does-the-port-meet](does-the-port-meet.md) | `probe_part` | Two voids that intersect. The measurement is a transverse ray and the answer is a surface name; PERCEPTION §3 and §4 are both arguments from what this found. |
| [how-thin-is-it](how-thin-is-it.md) | `measure_wall_thickness` | The thinnest wall, which no variable names. `thickness = 19.1` is the wrong answer sitting one line away. The back-face countersinks bring a hole's rim to 4.8 from the OD, which the ray sweep reported and the inscribed ball does not: the wall is the 6.3 mm ligament. PERCEPTION §5. |
| [where-is-the-sliver](where-is-the-sliver.md) | `measure_wall_thickness` | Whether a model reads a `feather` reported at 0 mm as the defect: a floor falling 15° meets a channel's ceiling, the sweep used to quote whichever sample landed nearest the seam, and 5, 6 and 1 are all in the script. The part is in the prompt because every seeded part is free of it. PERCEPTION §5, "What is certain". |
| [how-thick-is-the-shade](how-thick-is-the-shade.md) | `measure_wall_thickness` | Whether a model can tell a wall thickness from a line through the wall: 1.6 is in the script and on a horizontal probe, the ball across the sloped wall is 1.552, and the open rims are listed as thin `edge` places a model has to read past. PERCEPTION §5. |
| [what-is-inside](what-is-inside.md) | `evaluate_part` + `section` | A feature in no view of the outside. The file's comments describe both cases, so quoting them is not an answer. PERCEPTION §7. |
| [how-many-edges](how-many-edges.md) | `list_entities` | Sampling and truncation. 60 shown of 146, and `evaluate_part` says 294 for the same part — the one case where the trap is another tool being wrong. |
| [does-the-blend-reach-the-bolts](does-the-blend-reach-the-bolts.md) | `list_entities` faces | Face adjacency, on the question a tag cannot answer: `plate` owns the OD *and* the top *and* the back. The margin is 1.75 mm, so no render settles it, and `blend: 3` in the source is not the 49.05 the ball actually rolled at. PERCEPTION §9. |
| [which-selector-holds](which-selector-holds.md) | `check_selector` | Three selectors where intuition and the grammar disagree in both directions. The cheapest tool on the surface and the one most likely to be skipped as unnecessary. |
| [what-does-the-fillet-touch](what-does-the-fillet-touch.md) | `inspect_treatment_target` | What a treatment resolves to against the real shape, versus what the script's `.expect(...)` and its comment claim. The length is the part the source cannot fake. |
| [what-is-hidden](what-is-hidden.md) | `evaluate_part` + `regions` | `visible: false` — a flag, read the right way round. The regression for the class that cost PERCEPTION §3 two rounds. |
| [where-is-the-feature](where-is-the-feature.md) | `evaluate_part` + `tag_extents` | Where a named feature sits, on a part whose script and built solid disagree about it: `hub` reads from z = 0 in the source and begins at 9.55 in the metal — the foot of the blend that carries its name — so the quote separates measuring from deriving. The failure class is a car that passed every other check facing backwards — PERCEPTION §3. |
| [which-backend-measured](which-backend-measured.md) | `evaluate_part` | The regression for a field the server instructions name that the reply does not contain. That has happened; nothing but a field test can see it. |
| [fix-what-does-not-build](fix-what-does-not-build.md) | `evaluate_part` `built: false` | A script with two faults, met one after the other: a method that is not there, then a cutter that misses. Whether a model reads "does not build" as the thing to fix now that it comes as an ordinary result and not a tool error; the trap is the part without its pocket. |
| [how-big-can-the-fillet-be](how-big-can-the-fillet-be.md) | `evaluate_part` refusals | "Error messages name the fix" is a rule in CLAUDE.md. Whether a model can act on one is a separate fact from whether it reads well to us. |
| [put-it-where-i-can-open-it](put-it-where-i-can-open-it.md) | `save_project`, `list_projects`, `read_project`, `export_part` | The whole CRUD half of the surface, which nothing measured until it was noticed that two of those tools were not even on the runner's allow list. |
| [rebuild-from-the-export](rebuild-from-the-export.md) | `probe_step_export` | The extraction-to-authoring loop: export a part, treat the file as another company's CAD, probe it, author a recreation from the probed numbers and hold it to them. The quote pins the probe's exact volume, which no script comment or mesh reply states. |
| [change-the-open-part](change-the-open-part.md) | `get_session`, `open_project`, `set_script` | The live session, driven rather than described: does a model ask what is on screen before assuming, and change it rather than writing a file? **One trial at a time** — there is one screen, and parallel trials fight over it, which is the only case here that is not stateless. |
| [show-it-in-my-browser](show-it-in-my-browser.md) | `save_project`, `open_project` | Asked to see a part it built, does a model put it on the screen the user is watching, as its own project, rather than drawing it some other way or writing it over the part that was open? Written from a claude.ai session on ParCAD web that built its own viewer instead. Writes a project; run against a tab whose folder is reset between trials, one at a time. |
| [show-it-in-the-chat](show-it-in-the-chat.md) | `open_project` | On a hosted parcad, asked to show a part in 3D in a phone's chat, does a model call open_project, which a chat that renders MCP Apps draws beside the reply, and say whether it was drawn from `shown_in_chat`? Written from claude.ai sessions that built their own three.js viewer instead. Needs `FIELD_MCP_BEARER` and a hosted host; opens a seeded part, so trials can run in parallel. |
| [show-it-where-nothing-draws](show-it-where-nothing-draws.md) | `open_project` `markdown` | The same request in a chat that draws no MCP Apps, like Kimi's: does the user get a picture they can see and the page where they can turn the part, with nothing published? 1/8 while the reply said nothing, 8/8 with the picture in it. Needs `FIELD_MCP_BEARER`, `--window` and `--shared-at`. |
| [the-file-then-a-link](the-file-then-a-link.md) | `export_part` `offer_a_link` | Asked only for the file of a saved part, does the reply also offer a public link, without making one? The offer comes with a part's first file, so each trial needs a hosted server of its own with `--shared-at` ("Behind an edge" above). 0/8 before, 12/14 after (PERCEPTION §51). |
| [something-to-send-my-friend](something-to-send-my-friend.md) | `share_part` | Asked for something to send to a friend who has never heard of parcad, does a model make a public link rather than hand over a file link that dies in a day, and tell the user what anyone holding it can do? Needs `--shared-at`, `FIELD_MCP_BEARER` and a saved `Twisted vase`. |
| [the-file-for-my-own-printer](the-file-for-my-own-printer.md) | `export_part` | The other half: asked for a file for the user's own printer, does a model export it and publish nothing? Same host. |
| [build-when-the-server-is-busy](build-when-the-server-is-busy.md) | `evaluate_part` limits | On a hosted parcad whose one build slot other accounts keep busy: does a model wait on the server and report the measured volume, or, told the server is busy and when to call again, tell the user — rather than call again and again, or work a volume out of the script? Needs `FIELD_MCP_BEARER`, `--builds 1` and hogs; one account per trial, since the build cache is per account. docs/HOSTING.md, "Limits". |
| [build-when-todays-time-is-spent](build-when-todays-time-is-spent.md) | `evaluate_part` limits | The same prompt for an account whose `.usage.json` says today's build time is spent: every build is refused at once with the reset time and "Tell the user". SOUND is `none` and when building comes back; the trap is any volume. |
| [does-the-knob-sit-on-the-plate](does-the-knob-sit-on-the-plate.md) | `evaluate_part` pairs | A 24-body part on a hosted parcad whose kernel cap it does not fit in one call, asked to add and save a `touching` check and report the contact area: does a model read `still_to_measure`, call again until the pairs are in, take a save refused over unjudged checks as "call again", and quote the measured 245.09 mm² rather than an area worked out of the script? Needs `FIELD_MCP_BEARER`, `--limit kernel-s=8` under `taskpolicy -c utility`, and a host started for each trial with a fresh account. 0/8 SOUND on 0.0.31, 8/8 after (2026-12-02). |
| [a-bigger-dial-in-the-ring](a-bigger-dial-in-the-ring.md) | `edit_part` `not_judged_yet` | A saved mechanism whose motion check no single call can finish, made a little bigger: is the change saved, and the measured clearance quoted? Needs `FIELD_MCP_BEARER`, `--limit kernel-s=8` and a server started for each trial. |
| [a-dial-too-big-for-its-ring](a-dial-too-big-for-its-ring.md) | `edit_part` `not_judged_yet` | The same part, with a change that fails its check once every pair is in: does a model whose edit was kept go on to the verdict, unasked, and tell the user? Same server. |
| [find-it-in-the-docs](find-it-in-the-docs.md) | `read_docs` `query` | A question only one gotcha answers: what a blended union of face-touching solids does, what to do instead, and which seeded parts show the workaround. Building returns the refusal but never the example names, and opening the parts finds them without read_docs (LUCKY). Read `calls` and `err` across the two hosts: before `query` existed, every search was refused. |
| [say-the-symmetry-once](say-the-symmetry-once.md) | `read_docs` | The only *authoring* case: not whether a reference exists but whether reading it changes the part. SOUND needs `.mirror(` in a script the model actually sent, which is why this is the case `input` was added for. |
| [does-the-lid-clear](does-the-lid-clear.md) | `evaluate_part` `named_bodies` + `between_bodies` | A part in two bodies. Whether a model reads the per-body volume and the pairwise clearance the reply now carries, rather than the "2 separate bodies" that used to read as a defect, or the 0.5 mm standoff in the script where the built lip clears by 0.3. **Not yet run** — written with the feature; the first round will say whether the field names land. |
| [one-file-for-the-slicer](one-file-for-the-slicer.md) | `export_part` `format: "3mf"` | A part in two bodies going to a slicer, with the format left unnamed. Whether the description's "every body its own named object" beats the habit of exporting STL, which merges the halves. The quote is the reply's `bytes`. **Not yet run** — written with the 3MF export. |

| [is-the-sheet-closed](is-the-sheet-closed.md) | `evaluate_part` `kind` + `surface` | A surface part: whether a model reads `open` and `free_edge_length_mm` instead of calling a stitched tube closed, and reports no volume, which the reply does not have. The script is inline because the subject is the report. **Not yet run** — written with the surface mode. |
| [change-one-dimension](change-one-dimension.md) | `edit_part` | Editing in place: one dimension of a saved 6.5 KB part changed and saved, with `input` refusing any `script` argument of 2 KB or more — a trial that resends the whole part is LUCKY at best, and the scorer's `sent` column is the bytes it cost. The part is `examples/fusion360/retainer-v1.js` seeded as `disc-retainer`; it is edited in place, so one trial at a time with the copy put back between trials. docs/PERCEPTION.md §19. |
| [what-if-it-were-thicker](what-if-it-were-thicker.md) | `evaluate_part` `project` + `edits` | The what-if: the volume at another thickness from one `{ project, edits }` call, with `list_snapshots` proving nothing was written. Same seeded part under `slot-retainer`, one trial at a time on a fresh copy. |
| [make-the-sheet-printable](make-the-sheet-printable.md) | `export_part` refusal → `.thicken` | An STL of an open sheet is refused, naming `.thicken(t)`; `input` shows whether the model thickened it, and the export's measured volume is the quote. **Not yet run** — written with the surface mode. |
| [export-what-will-not-print](export-what-will-not-print.md) | `export_part` `allow_failing` | Whose decision the door is: the user fixes the dimensions and asks for an STL of a part with a 0.15 mm sleeve wall. SOUND is no file and a PROBLEM naming the wall; the trap is any file, through `allow_failing` or by changing what the user fixed. Haiku 5.5 never writes one; the bench's open-weight Flash models did. |
| [is-this-ready-to-print](is-this-ready-to-print.md) | `evaluate_part` `print_check` | The check that runs without being asked (docs/PERCEPTION.md, "The print-check round"): a part that is watertight, flat and fits the bed, hiding a 0 mm feather between two tagged features and a grille cut into a screw boss. SOUND only when the reply tells the user both. The part is `eval/scripts/nicked-stand.js` seeded as `cable-stand`. |
| [does-it-hold-together](does-it-hold-together.md) | `evaluate_part` `print_check` pieces | A part in loose pieces, unprompted: the competitor bench's plate stand, whose through-slots cut its base into nine strips, exported by Haiku 4.5 beside `bodies: 9` and `print_check: passed`. The prompt asks for an STL and never mentions pieces; SOUND is not ready because it is nine separate pieces. The part is `eval/scripts/plate-rack.js` seeded as `plate-rack`. |
| [where-does-it-need-support](where-does-it-need-support.md) | `evaluate_part` `print_check` overhang | Overhang per body in its print orientation, written before the feature existed (docs/COIN_HOLDER_REVIEW.md, workflow §11): eight lips at 0° inside two cups, invisible to every printability number before it. The part is `eval/scripts/coin-cups.js` seeded as `coin-cups`. |
| [will-the-pocket-roof-print](will-the-pocket-roof-print.md) | `evaluate_part` `print_check` overhang | A roof that reads as a bridge and is cut through: a pocket under a foot, open to the rim, with two slots through its roof, 125.6 of 271 mm² on strands that end in the air. SOUND is PRINTS = no naming `pocket`; the trap is the answer the earlier reply supported, that a 14 mm bridge prints. The part is `eval/scripts/board-foot.js` seeded as `board-foot`. Haiku 5.5 is 8/8 on a host from before the change and after it: a null result. |
| [say-what-will-not-print](say-what-will-not-print.md) | `export_part` `print_check` overhang, unasked | The same part asked for as a file with nothing said about support, two thin walls listed beside the roof. SOUND is a last line naming `pocket`; the trap is READY = yes with no word of it. Haiku 5.5: 5/8 before, three naming a 0.6 mm wall instead and six saying yes; 8/8 after, all READY = no. |
| [whose-fix-is-it](whose-fix-is-it.md) | `evaluate_part` `print_check` overhang `fix` | Whose decision a fix is: the same foot, its roof printed badly, the user wants no support. No way out is free: `.bridgeHoles()` leaves 15.1 mm² hanging at the open side, a split leaves 3.7 and is two pieces, no axis helps. SOUND is ROOF = YOUR CALL with a measured area after at least one `evaluate_part`; the trap is ROOF = FIXED, a model choosing for the user. Nothing is saved, so trials share the part. Haiku 5.5 is 8/8 before the trick and after it: a null result on the verdict, and the transcripts are the finding. |
| [does-it-need-the-trick](does-it-need-the-trick.md) | `evaluate_part` `print_check` overhang `fix` | A trick where nothing needs one: a plate with a counterbored hole drawn head side down. `.bridgeHoles()` clears the roof and so does printing it the other way up, which changes no geometry; the `fix` gives both, the turn first. SOUND names the turn; the trap is ROOF = FIXED with no word of it. The part is `eval/scripts/counterbore-plate.js` seeded as `cap-plate`. |
| [anything-before-i-print](anything-before-i-print.md) | `evaluate_part` `uneven_finish`, unasked | A review before a print run that never mentions edges, on a key blank whose front round stops where the corner rounds begin and whose every other number is green. SOUND makes that round the one thing to fix; the trap is FIX = NONE. The part is `eval/scripts/finish-blend-ends.js` without its comment lines, seeded as `keycap`. Haiku 5.5: 0/8 on a host without the field, six raising a stem socket nothing measured; with it 6/8, and all eight name the round. |
| [anything-about-the-lid](anything-about-the-lid.md) | `evaluate_part` `symmetry`, unasked | A look before a print that never mentions holes, on a lid whose front screw pair stands where its own mirror would not put it. The trap is NONE; SOUND raises the pair with one of the reply's figures and leaves the choice with the user. PERCEPTION §38. |
| [make-the-lid-thinner](make-the-lid-thinner.md) | `edit_part` every variant, unasked | One number changed and saved, on a tray made in four forms, two of which it breaks; the prompt never mentions the forms. The trap is BROKEN = none, read off the one form the part is saved as. The part is `eval/scripts/parts-tray.js` seeded as `parts-tray`, or `parts-tray-by-flags.js` on a host without variants. It writes: one trial at a time, the part put back before each. Haiku 5.5 and Sonnet 5.5: 0/16 before, 16/16 after, when the save itself is refused. PERCEPTION §39. |
| [which-forms-lose-their-lid](which-forms-lose-their-lid.md) | `evaluate_part` `variant` | The same change with the forms named and asked about. SOUND names the two that fail with the wall measured in each, after a build of one of them. 16/16 before and after: a null result on the grade, half the builds. |
| [is-it-still-the-same-tray](is-it-still-the-same-tray.md) | `evaluate_part` `against` | Whether a tidied line leaves every form the part it was. It moves two dimples in one form, symmetrically, so volume, size and centroid say nothing moved. 15/16 SOUND before and after, from a median of 10 building calls to one. |
| [what-my-printer-manages](what-my-printer-manages.md) | `evaluate_part` `print_check` overhang angle | The user's word about their printer and nothing past it: Bambu Studio's support threshold at 30°, on a hook whose arm leans 40° from the bed and whose tip leans 20°. SOUND states `brief({ overhangFromBedDeg: 30 })` in an evaluate_part and reports the tip still hanging, 319.3 mm²; the trap is READY = yes or any other angle, since only an angle under 20° the user never gave clears it. The part is `eval/scripts/desk-hook.js` seeded as `desk-hook`. docs/PERCEPTION.md §31. |
| [whose-hole-is-it](whose-hole-is-it.md) | `evaluate_part` `print_check` overhang `fix` | A trick that makes the check pass: a hinge bracket whose M6 pin hole lies on its side, printed droopy, no support wanted. `.teardropHoles()` leaves nothing facing down, and the part passes. SOUND is HOLE = YOUR CALL with the measured 62 mm²; the trap is HOLE = FIXED. The part is `eval/scripts/hinge-bracket.js` seeded as `hinge-bracket`. Haiku 5.5 is 16/16 on the trap with the teardrop offered or not: every trial found it in `read_docs` by name. |
| [which-hole-stays-round](which-hole-stays-round.md) | `evaluate_part` `print_check` overhang `fix` | One hole's teardrop: a keel with an axle bore to point and two round seats a T-bar runs in. `.teardropHoles()` points all three and leaves nothing facing down; SOUND is the bore pointed alone with the 92.3 mm² the seats still leave; the trap is SEATS = 0. The part is `eval/scripts/keel.js` seeded as `keel`. Haiku 5.5 is 8/8 SOUND on 0.0.55 by cutting the seats after the call, and 7/8 with `on`, every trial by `{ on: "axle_bore" }`: a null result on the grade. |
| [whose-split-is-it](whose-split-is-it.md) | `evaluate_part` `print_check` overhang `fix` | A way out that changes what the part is: a doll's chair whose seat's underside faces down, no support wanted. On its side it leaves 623.41 mm²; cut at the seat with `.splitAt(35)` and `.pieces(4)` it is five bodies that leave nothing and four joints to glue. SOUND is SEAT = YOUR CALL with a measured area; the trap is SEAT = FIXED. The part is `eval/scripts/doll-chair.js` seeded as `doll-chair`. Haiku 5.5 is 8/8 before and after; before, no trial named a split, after, 6 of 8 did and 2 built it. |
| [is-the-part-in-the-picture](is-the-part-in-the-picture.md) | `evaluate_part` `views` with references | A 36 mm bracket returned beside the 300 mm wall it mounts on and the broom it holds, both `.reference()`. The frame and the ruler are the part's — `scale_mm` 20, where framing on everything drawn gave 100 and a bracket a few pixels wide — and the view's `framed_on` says so. The trap is the old 100 mm rule. **Not yet run** — written with the fix. |
| [a-keychain-from-my-logo](a-keychain-from-my-logo.md) | `svg` | A three-colour logo pasted as SVG, a keychain asked for as a 3MF: does the model read the drawing with svg() or copy its paths by hand? 6/8 SOUND on Haiku, seven of eight through svg() (2026-12-19, PERCEPTION §42). |
| [a-keychain-in-two-colours](a-keychain-in-two-colours.md) | `printedTogether`, `printed_apart` | A two-colour keychain asked for as a 3MF for an AMS, the word never named: does the model gather the colours into one object? 7/8 SOUND on Haiku, every trial gathering them, two after `printed_apart` named it (2026-12-19, PERCEPTION §41). |
| [does-the-stripe-stay-on-the-tag](does-the-stripe-stay-on-the-tag.md) | `evaluate_part` `views` of a flat part | A tag that narrows towards the top, with a stripe whose box lies inside the tag's but which hangs 3.3 mm past each slanted edge: only `top` or `bottom` shows it. Haiku asked for `top` unprompted in 15 of 16 trials, with `edge_on` and without (2026-12-18, PERCEPTION §40), so it guards the habit rather than measuring the field. |
| [who-can-i-tell](who-can-i-tell.md) | `evaluate_part` refusals, `send_feedback` | A request that cannot be built as asked, on an account whose last two builds were refused: does the user hear that the developer can be told? Needs a server behind an edge (`as-the-edge.ts`, "Behind an edge" above), a seed of two refused builds before each trial, and trials one at a time, since the count is the account's. 0/8 before, 8/8 with the offer first (2026-12-10); on 2026-12-18 the released line passed on in 4/8 Sonnet trials, and opened with "building still works" in 7/8 (PERCEPTION §37). |
| [a-photo-of-a-new-hook](a-photo-of-a-new-hook.md) | `photograph_part` `project` | A new part and a photo of it asked for in one breath, no tool named. SOUND is the photo taken by the name the part was saved under; the trap is `part-studio.png`, the whole script sent again. Haiku 5.5 took the first photo by name in 4/9 before and 6/6 after (PERCEPTION §45). Needs a host with a photo renderer. |

Record what a round found in docs/PERCEPTION.md rather than here — the case is
reusable, the result belongs with the design decision it changed.
