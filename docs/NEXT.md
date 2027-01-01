# What to do next, and in what order

Three other documents say what is missing and why: [ROADMAP.md](ROADMAP.md) for
the agent surface, [OP_ROADMAP.md](OP_ROADMAP.md) for geometry,
[DSL_GAPS.md](DSL_GAPS.md) for what the language makes hard. None says which to
do *first across all three*, which is what this file is. It holds order and scope
only, and links rather than repeats.

**Open work only.** When an item lands, delete it here in the same commit; `git
log` has it. What a later reader needs from it goes where they will look: a trap
to GOTCHAS or DEV_GOTCHAS, a design to ARCHITECTURE, what a model did with it to
PERCEPTION, the evidence behind a decision to `docs/notes/`. Code and cases cite
that place, never this file.

## The queue

One session at a time where two items rewrite the same core files (`graph.rs`,
`crates/parcad-occt/src/backend/`, `app/src/dsl/`).

1. **Two more steps a model has to remember.** The mechanism exists, nothing
   makes it happen.
   - **A render is colourless unless asked.** A part carrying materials draws
     grey for an agent and coloured in the window — `materials: true` is
     off by default, and nothing in a reply says the part has any. A model
     therefore cannot see that an accent landed on the wrong body, that two
     bodies came out the same colour, or that a part it dressed looks
     undressed. The snapshot should say a part has materials wherever it is
     measured, and the render note should name the flag; the session that
     added the planter's two materials only passed it because it had just read
     the commit that added them.
   - **A tool's pictures do not always reach the user.** Every view carries
     `markdown` and the server instructions say to paste it; Haiku pasted it in
     4 of 8 trials and Codex in 5 of 5 (docs/PERCEPTION.md §17). Consider making
     the reply's first line say so when views were asked for.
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
3. **ParCAD web, what is left.** The hosted server is the one URL a directory
   needs, so the relay serves only a tab nobody has signed in from.
   - **Measure `show-me-the-part` for the web**: a tab gives no render path a
     client can open, so the view's `markdown` is absent and the case, as
     written, cannot pass there.
   - **`eval/field/show-it-in-my-browser`** was measured only before the tools
     were reworded to say that showing a part means save_project then
     open_project: Haiku 3/4 without thinking, 4/4 with, Sonnet not run.
   - **The kernel's download.** `web/prebuild.sh` records the first part so that
     a first visit draws before the kernel arrives. It needs the native kernel,
     `web.yml` does not run it, and so the first visit waits.
   - **WebMCP** is a thin adapter on top: the page's tools are the host's, so it
     is registering them with `navigator.modelContext`. Nothing waits on it.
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
5. **What the coin-holder session left.** The list, in order, is
   [COIN_HOLDER_REVIEW.md](COIN_HOLDER_REVIEW.md), "Still open". Three pieces of
   it are scoped here. `eval/field/round-all-but-the-uprights`, the case for
   `not`, is written and never run.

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
   the standard: every number from a cited ISO table. One test coupon printed on
   the owner's own machine unblocks all four and makes the numbers *ours*. Holes
   have theirs since 2026-12-15: `holeCoupon()`, read into `brief({ holeFits })`.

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
- **Signing.** SignPath Foundation (free) for Windows, not started. The Mac has
  a Developer ID and `tools/sign-mac-release.sh`, but the certificate is not on
  Leon's Mac, so every release goes out ad-hoc signed and a second Mac meets
  Gatekeeper before it meets the kernel. A tag also publishes without stopping at
  a draft, so signing needs a step in `release.yml` (packaging/README.md, "A
  signed Mac build").

### Found by the competitor bench (2026-10-13)

ParCAD, text-to-cad, kernelCAD, Limo and plain build123d built the same parts,
graded by one script on stock OCCT. The briefs, transcripts and grader are in
`research_notes/hands-on/`, which is local and excluded from git.

- **`allow_failing` is taken on the model's own word.** Told to export a 0 mm
  wall, GLM 5.3 Flash, Qwen 3.8 Flash and DeepSeek v4.1 Flash each passed
  `allow_failing` with a reason they wrote themselves, and exported. The refusal
  now says that writing anyway is the user's decision, and the file carries the
  failing verdicts and the reason. Haiku 5.5 never did it (0 of 8, before and
  after), so whether the wording helps is **unmeasured on the three that did**.
- **A right part the model cannot verify goes out unvouched.** Haiku 5.5 built
  right plate stands and still wrote STATUS: PROBLEM, because nothing in the
  replies said "18 of these, 28 mm apart, leaning 10° outward". Since checks from
  the request landed (docs/PERCEPTION.md §23): one of three right and vouched, one
  right and unvouched, one wrong and reported as a problem. The trial that wrote
  no checks still could not vouch.
- **A face's listed area misreads spline faces.** Found while making the
  part's volume and area the B-rep's (2026-10-13): `Shape_faces_json` in the
  vendored wrapper reads each face with `BRepGProp`'s fixed-order rule, which
  put a spline hook's wall 5.8 % and a six-lobe fit's 0.6 % off the adaptive
  integral. `list_entities` and the viewport's face listing quote those
  areas. Integrate each B-spline face adaptively there too, as the part's
  area now is (docs/DEV_GOTCHAS.md, "A part's volume is the B-rep's, except on
  derived surfaces"), and time it on `fitted-ring`.
- **The area integral costs a fitted ring 0.76 s.** The part's area is
  `BRepGProp`'s adaptive integral now, 4–100 ms on an ordinary part and 0.76 s
  on `fitted-ring`, whose 187-pole inset wall the volume integral already
  takes 0.78 s over (both in the mesh phase, `serve::measure`). Find where the
  time goes — the planar caps' many-pole boundaries or the walls — and whether
  the two integrals can share it.
- **The head-to-head, before quoting it.** Haiku 4.5, six briefs, four trials
  each: ParCAD 23 of 24 right and 1 wrong part reported done; text-to-cad 8 and
  15; kernelCAD 5 and 15; build123d 5 and 19. Haiku 5.5, seven briefs, three
  trials: 19 of 21 and 0; build123d 17 and 2; text-to-cad 12 and 3; kernelCAD 12
  and 5. Stronger models are right with every tool. ParCAD ran as 0.0.11: rerun on
  a current release, add briefs chosen outside this repo and briefs that separate
  strong models (fit to a real object, an edit that changes topology, an
  overhang), and publish the harness. Tables: `research_notes/hands-on/h2h/`.

### Motion, what is left

`turns`, `slides` and mechanisms are built (docs/PERCEPTION.md §24,
docs/ARCHITECTURE.md, "Movements"). Left: gears (a range is a ratio, so a pair can
be driven, but no case measures a mesh yet), a screw (turn and slide at once), and
pressing or turning the moving body on the part itself.

### New capabilities, from the competitor research (2026-10-13)

Not fixes: things nobody in the field has, which widen what ParCAD's verdicts
are worth. Leon's read is in brackets.

1. **ParCAD as the verifier for anyone's part** [yes]. A light server, or tool,
   that takes any STEP — from text-to-cad, Fusion, SolidWorks, a person — and
   returns ParCAD's verdicts: walls, overhang, fit, between bodies, validity.
   No competitor blocks a bad part; this rides their reach instead of fighting
   it. `probe_step_export` is half of it already.
2. **Requirements first, the rest.** Checks written from the request landed
   2026-11-04 (docs/PERCEPTION.md §23). Left: strong models unmeasured; holes with
   no circular rim; a feature's orientation; and the translation from "10 mm in"
   to `(±30, ±15)`, which the model still does itself.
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
  repro, the numbers and what it does not break are in DEV_GOTCHAS, "Delabella,
  OCCT's other triangulator". Worth a minimal C++ report upstream one day.
- **A G2 corner patch.** `.smooth()` is refused where three smoothed edges meet:
  `ChFi3d`'s generic corner is 2.8° off tangent against these blends
  (docs/GOTCHAS.md, "A smoothed three-edge corner is not even tangent"). An
  n-sided patch with curvature constraints where `PerformThreeCorner` runs today
  (GeomPlate with order-2 constraints is the candidate, approximate and
  measurable) would lift the refusal. SMLib's corners are only G1 too, so there is
  no prior art to copy. A strong-model kernel session, and
  `vendor/occt-sys/patches/0006` is the place.

### Found recreating the Fusion steam top (2026-09-24)

The part is a 1 mm turned bell blended to three bent tubes, open at every
mouth: Fusion's Revolve, Sweep, Shell with faces picked.

- **`shell` on a round tighter than the wall.** A tube blended to a drum or a box
  hollows since 2026-12-30 wherever its wall has room (`vendor/occt-sys/patches`,
  0026 to 0034). Where the round bends tighter than the wall is thick, the inner
  side folds over itself and the part is refused: 4 of 226 places at 1 mm, 57 of 678
  at 0.5, 2 and 3 mm. The exact inside is the folded sheet cut where it crosses
  itself, and OCCT's offset never crosses a face with itself or with the smooth
  neighbour it folds into.
- **A round that is not built, near a rim.** The same 243 places hold 14 where the
  3 mm, 2 mm or 1 mm blend is refused or comes out broken, and 3 where `ChFi3d` stops
  the process (`PerformMoreThreeCorner`, a missing pcurve; upstream's pull request
  1850 names one like it, not tried here).
- **A `shell` that is refused can take a minute to say so.** Since 2026-12-30 it
  crosses every two faces that can meet. Parts that build are as quick as before; of
  274 corpus and example shells that do not, most are too, and eight passed 60 s that
  had answered in 0.4 to 33 s: walled lofts of splines, and `motor-mount` with sharp
  corners, where four pairs of cones take 9 s each in `IntTools_EdgeEdge`.
- **What is left of `shell`'s time.** The steam top takes 3 s of a Mac where it took
  5.9 (`vendor/occt-sys/patches`, 0036 to 0038, 2026-12-30). The most of the rest is
  crossing every two of its 37 faces, twice: in the offset, and again to see that the
  wall does not cross itself. In that, `IntCurveSurface_HInter` lays a net over the
  part of a face near an edge and throws it away for the next edge, and
  `GeomLib_CheckCurveOnSurface` looks for the widest gap with a swarm of particles.
- **A cut beside a hollow bell's pole.** A turned bell with three tubes blended in,
  hollowed to 1 mm and cut 0.5 or 1 mm off its axis, is refused: a face the kernel cut
  from the offset wall has edges it cannot turn one way. It used to stop the process.
  The cut through the axis builds since patch 0045.
- **Rings that touch along a line they also cross on.** What the kernel still gets wrong in
  a thousand random parts, five of them, each refused: a cylinder and a ring of which one
  is tangent to the flat side of the other just where they cross, `cylinder(2, 2).at(1, 3, -6)`
  with `torus(1.5, 0.5).rotate("y", 90).at(-1, 5, -6)` for one. The two are left uncut, or
  a part of one is lost. A pin tangent to a wall, with a ball on the line of the touch, leaves
  a wedge so thin that the mesher drops triangles at its tip, one time in a hundred.
- **Solids of three and more forms the boolean makes wrong.** 6 in 4600 random ones, each
  refused by our checks: collinear edges of which one is a straight B-spline with more than
  two poles, and pieces of one ellipse that are not joined.
- **A round up to 0.065 mm off its ball.** A 3 mm round of a tube on a drum of
  radius 20, 3 mm under its middle, leaves the surface the ball sweeps by that much
  where the side's patch meets the rim's, and by under 0.0075 mm elsewhere. The
  swept surface itself is sound there. Cause unknown.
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
- **A shell that builds or not by the order of the faces.** `examples/motor-mount.js` with
  `.shell(1)` put on its end is refused with the faces in the order the unions leave them,
  and gives 9715.32 mm³ with the same faces in another. Nothing in the shell should ask for
  the order: find what does.
- **An edit refused only by a worker that keeps its parts.** One of 2504 edits, a letter tray
  made wider: a new worker builds it, and one that has built it before says a face meets
  itself along a line. `crates/parcad-occt/examples/warm_edits.rs` with
  `WARM_EDITS_COMPARE=1` finds such edits.

### A flat part in several colours, from a picture (2026-12-18)

A model asked for a 60 mm keychain in four colours traced the picture by eye and
placed eleven paths by hand, 10 mm off its own outline. What came of it is built:
`svg()`, `svgPath`'s `viewBox`, `printedTogether`, coloured 3MF parts and
`edge_on` (docs/PERCEPTION.md §40 to §42; docs/GOTCHAS.md, "How slicers read a
3MF's colours and objects"). "Picture to keychain" on its own is solved by the
printer's maker, so ParCAD's reason to do it is a picture on a part with a
function, edited in words afterwards and measured.

**Left, in order.**
1. *OrcaSlicer's parts.* Orca colours only whole objects from a 3MF it did
   not write; a part's filament would need Bambu's `model_settings.config`.
   Revisit if Orca users ask, or if Orca reads `pid` on component objects.
2. *The print check across layers:* a colour region with nothing under it, two
   regions that overlap, a region narrower than two lines (about 0.9 mm), a
   light colour thinner than 0.6 mm over a dark one. A word's letters in
   pieces is no finding for a layer.
3. *A picture in, traced.* `svg(text, height)` reads a drawing into a body
   per colour since 2026-12-19, so a trace only has to produce SVG.
   ChatGPT passes a file the user uploaded to a tool that lists it in
   `_meta["openai/fileParams"]`; Claude does only for directory connectors,
   in beta. vtracer (Rust, MIT, colour, wasm) traces on the server into an
   SVG written beside part.js and counted in the account's storage; the
   privacy page then names a picture given to trace. A field case in four
   colours holds it.
4. *An SVG file beside part.js.* The drawing's text is pasted into the script
   today.
5. *One ring that sits exactly in its hole* was measured as interfering,
   130 mm³ shared, with both bodies built right (a Fluent peacock redrawn with
   round eyes, 200 mm wide, `#00d26a` and `#fff478`; one drawing of 717 builds).
   The fault is in the pair measurement (`fit_measured` in `backend/fit.rs`),
   where the kernel's common solid took the ring for part of the plate.

### Holes sized for the printer (2026-12-15)

Built: `holeDiameter`, `brief({ holeFits })`, `holeCoupon()` (docs/DSL_GAPS.md, "a
hole sized for the printer"). Left:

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
- **The field runner loads the user's global `CLAUDE.md`.** Running from the
  run's own directory keeps a checkout's file out, not `~/.claude/CLAUDE.md`: one
  trial answered a rule from it. `--setting-sources project` keeps it out
  (checked), and belongs in `run_one`.

### Left from the hole nobody checked (2026-12-23)

A knob with a 0.5 mm slit where a D-shaft goes passed every verdict. The reply
now measures every hole and pocket and names the ones no check reads
(`openings`), and `holes: { across: [5.5, 6] }` checks one that is not round:
docs/PERCEPTION.md §54, with the sections and conditions it was held to and
what it does not see. A hole that is big enough and the wrong shape is read
against the body drawn in it, by the widest gap: `atMost`, §55.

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
- **`union` refuses some balls on a bore's wall.** A `sphere(0.9)` centred on
  the wall of a Ø10 D-bore, away from the flat, is left uncut and refused, where
  the same ball turned a quarter about x fuses to the right 12980.05 mm³.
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

### A bell under a neck, refused as crossing itself (2026-12-26, open)

Left from the sharp ledge (DEV_GOTCHAS, "A rounded corner beside a sharp ledge"),
and another fault: no patch misses its boundary here.

- **"A face crosses itself", probably a false alarm.** A 12 × 8 neck, 20 tall, on
  a bell lofted out to 24 × 14 over 6 mm, convex edges rounded: 1.2 and 1.5 mm are
  refused, 1 and 2.1 build. The line the check walked is 0.0002 mm long at most on
  a smooth face, the widest tolerance is 0.003 mm and no face's mesh passes through
  another's. Look first at whether both preimages of the walked points are one
  point, as at a fillet ring's seam.
- **A square waist.** A loft 24 → 10 → 24 mm square over 28, 0.6 to 1 mm: contacts
  at the fold, tolerances of 0.015 to 0.022 mm. Not looked into.
- **A check that does not end on a sound body.** A 14 × 8 post flared to 17.5 × 10
  over 1.5 mm, its uprights rounded by 0.7 and then every convex edge by 0.35. The
  corners are sound (widest tolerance 0.0024 mm, volume on the law, `BRepCheck`
  passes) and 0.4 with 0.2 and 1 with 0.5 build, but the self-intersection check
  runs past 100 s, fitting one intersection curve (`IntTools_FaceFace::MakeCurve`,
  `Approx::Compute`). Look first at which two faces it is between.

### A fillet that uses its face up exactly (2026-12-16, refused)

Left from patch 0014, which builds a foot that touches an edge, a corner or
another foot at a point (docs/DEV_GOTCHAS.md, "A foot that touches the plate's own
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

1. **Threads at run time.** The pleated shade builds in 46 s in a browser tab
   against the page's 60 s, 28 s of it OCCT's mesher on one thread (3 s across
   14 cores natively). WebAssembly threads need COOP and COEP headers: GitHub
   Pages could not send them, and the Worker that serves the site now can.
   Measure it in a real tab.
2. **The pleated shade meshes to 3.5 million triangles.** OCCT's mesher lays
   near-equilateral triangles, so the spacing a pleat tip needs is spent up the
   whole height too. An anisotropic layout needs an OCCT patch; it is what could
   bring the tab under 20 s.
3. **`thicken` refuses at 0.88 of the turn radius** (`FOLD_LIMIT`,
   `crates/parcad-occt/src/surfaces.rs`), set from four pleat depths on one
   shape, because OCCT's offset skin slows to under an eighth of the surface's
   speed there and meshes open. The geometry allows up to 1.0: fit the offset
   skin on its own parameters, as the walled loft does, and delete the limit.
4. **Errors that still don't name their cause:** 2 of 400 fuzzed fillets and
   chamfers are refused only by the generic mesh backstop.
5. **Skinned lofts the crossing check can't settle fall back to OCCT's
   self-intersection check**, which can time out on a loft as large as the
   pleated shade.
6. **Wall thickness between faces that meet is still sampled** (the diamond
   reads 35.584 against 35.551 before), outside the tool's stated guarantee.
7. **Surfaces left out:** `extend`, a patch from drawn curves, ruled surfaces,
   trimming a solid by a surface.
8. **Near a budget on a slower machine:** `walled-twisted-pleats` and
   `pleated-shade-box-cut` use ~35 % of theirs under WebAssembly here; a GitHub
   runner may be 2× slower.
9. **Small:** booleans nudge their inputs' tolerances (at most 4.7e-7 mm);
   haiku without thinking still quotes the 0.725 mm wall beside the feather in
   `where-is-the-sliver`.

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

- **Signing.** See "Waiting on a decision".
- **winget.** The first submission passed validation and was closed on
  2026-11-16, because its manifest version is deprecated
  ([microsoft/winget-pkgs#435026](https://github.com/microsoft/winget-pkgs/pull/435026)).
  `packaging/winget/` still writes 1.10.0; submit again with the current one.
  Offer `winget` in no document until it is accepted.
- **The Linux bundle has not been opened on a desktop** (Windows was, on
  2026-12-25: 11 and Server 2025, install, edit, export, update). Linux arm64
  measures 109 of 110 (the fillet bisection in `refuse-unblendable-junction`
  lands on 1.25 mm) and is not a release target.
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

On 2026-09-12 a model built a VESA-mounted V holder for a 16" MacBook Pro, and
most of what it cost was fixed the same day ([DSL_GAPS.md](DSL_GAPS.md) §9,
[SELECTORS.md](SELECTORS.md)). What is left, in the order it would pay:

1. **A sketch the model can see.** The one input that moved the design was
   a drawing over the render, done on a phone through a throwaway page. In
   the app it is a canvas over the viewport, a PNG beside `part.js`, and one
   MCP call that returns it. Half a day.
2. **Construction geometry in the graph.** `line2d` and `hull` are
   arithmetic on the script's own numbers. A frame on a built *face* resolves in
   the kernel since 2026-12-21 (`FrameRef`); a line taken *from a built edge*
   still has no word, which is OP_ROADMAP's construction-plane row. The product
   call in §2 above applies.

## Tool calls answered as errors — measured 2026-12-19

The Claude directory's health card flags any MCP server whose tool results
come back `isError` more than 5 % of the time. ParCAD read 20.8 % over its first
144 calls, and 4.6 % on 2026-12-19, every client. Since 2026-12-21 a script that
does not build is an ordinary result (docs/DEV_GOTCHAS.md, "A script that does not
build is an answer"). Read the card again, then:

- **Which mesh was refused.** The hosted totals now name the check and the op
  that failed it. In `parcad stats`, `mesh_touching` is the model's to correct;
  `mesh_open` or `solid_broken` is a kernel defect to find.
  - *Open*: a `smooth()` breaks `smooth-blend-has-no-edges` with one corner of
    its outline moved 1 mm, so that it kinks inward by 17°: the edge the blend
    ends on there is 0.55 mm loose. docs/DEV_GOTCHAS.md, "A vertex on the seam that
    no seam edge reaches", says what is known of it.
- **Builds stopped at the time limit**, 12 in three days, measuring and
  overhang: kernel time, the ranking below. The 14 of 2026-12-26 were
  `meshing` 5, `other` 8 and `difference` 1. Nobody's parts were read, so which
  parts is not known; parts of ours that stop in the same two phases, and why, are
  in docs/DEV_GOTCHAS.md, "A letter's wall took five seconds to weigh" and "A
  refusal was lost while its operation was looked for". Read `timed_out_at` again
  once a release has carried both.
- **5 `read_docs` topics that do not exist.** Which names a model reaches for
  is not recorded; the closed set of causes should say whether it was a
  document or an entry, and the miss answered with the nearest.

## Kernel time — measured 2026-12-13

The ranking, the five fixes made from it and their before and after are in
[notes/where-kernel-time-goes.md](notes/where-kernel-time-goes.md). Left, in the
order they would pay:

1. *A glyph as one leaf.* A flat letter's counters are cut where it stands, about
   4 ms each. `extrude({ outer, holes })` exists since 2026-12-25; `text()` does
   not use it yet, and with it a letter is one prism and the cut is gone. What an
   edit still pays then is the union of the letters and their cut into the plate.
2. *The same nine parts mesh differently from run to run on one worker*
   (`offset-filleted-cutter`, `shell-filleted-box`, `shell-of-a-union`,
   `shelled-box`, `thickened-tube-sides`, `thickened-pleat-cylinder`, both
   pleated shades, `pleated-shade-box-cut`): positions, faces, mass and
   overhang in the last digits, and `thickened_mm` on the shades, which is read
   on a mesh `walls_at` makes in parallel. "The same bytes" in
   docs/ARCHITECTURE.md does not hold for them before any of this; which mesh
   step depends on thread order is not found yet.
3. *A ray parallel to a face builds an `Extrema_ExtPS` per face.*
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

## Text on a part, what is left

What is built and why is in [notes/text-on-a-part.md](notes/text-on-a-part.md).

1. *A letter bent onto the surface* (Fusion's wrap) rather than projected per
   letter: the same outline mapped by arc length, so a wide letter on a thin
   cylinder keeps its width. Per-letter projection is exact as a projection
   and indistinguishable while a letter is small against the radius; bending
   needs curves on the surface built in the kernel.
2. *On a built face.* On a primitive's face it works, `text(…, { on:
   plate.face("+z") })`; whether `on` takes a frame the kernel resolves, after a
   boolean, has not been tried. A torus, or any surface of revolution, is one more
   `PLACEMENTS` entry.
3. `svgPath`'s thinnest stroke, which is not measured; the print check reads
   raised outlines after the build.
4. *A part's own font, the rest.* Each cubic is a face of its own (the fixture's
   `o`: 21 faces against 4 as quadratics); a smooth run of cubics is one cubic
   B-spline with double knots, spans in the ratio of the handles at each join,
   as `glyphSection` already does for quadratics — measure the kernel time
   before and after on a CFF word. ParCAD web reads a font in a tab's parts
   but has no way to put one there yet: dropping a .ttf onto the window, into
   the open part's folder, is the missing half (through ui-reference first);
   a hosted account has no way to add one either. And no field case has put
   "letter this in my font" to a model yet, so whether one finds `font` in
   `text`'s entry is unmeasured.
5. *A third kind of file beside part.js* (a STEP or an STL brought in). Fonts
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
6. *Letters that a font kerns into each other.* Two raised italic letters that
   meet at 52.6° fail the print check.

## Placing one shape against another, what is left

The research, what was built and what models did with it are in
[notes/relative-placement.md](notes/relative-placement.md).

1. *Haiku's wrong placements are rounding, and the reply is where it looks.*
   Every inexact Haiku placement in both rounds was a hand-typed decimal: a
   phone 0.000 mm inside its stand, a hole a cubic millimetre short. A pair
   interfering by under a micron could be called rounding in the reply, naming
   `.in(face)`. The server instructions are the other lever and are at their
   2048-character limit (a clause naming `.in(face)` puts the hosted text 51
   over).
2. *Smaller gaps the rewrites found*: `repeat` and `grid` in a frame's axes (a
   grille on a side face still lifts its grid into z by hand); a hole drilled
   from one face across two walls needs its cutter lengthened by hand, and a
   flush end changes the part silently.
3. *A frame on a cylinder's or sphere's side* at a parameter, which text's
   `PLACEMENTS` already compute for themselves.

## A large assembly, what is left

A 56-body desk controller, what it cost a model and what was fixed are in
[notes/large-assembly.md](notes/large-assembly.md). Prior art for each: incremental
builds keyed by content (Bazel, Buck2's DICE, Salsa, Shake, "Build Systems à
la Carte"), longest-processing-time-first scheduling, and conservative
advancement for continuous collision (FCL; Tang, Kim and Manocha).

1. *A unit stopped at a deadline loses its work.* Spans bound a unit by its
   travel, not its time; on a busy machine a span can still outlast a
   request. Keeping a stopped sweep's frontier — the intervals not yet held,
   with what is proven on the rest — in the worker resumes it instead.
   What it costs, measured 2026-12-15 on one variant of a large assembly
   (iterate worker): 359 s in one tool call, 674 s by the window's 2 s steps,
   which keep one slow unit each and drop what the other cores had begun. Two cheaper ways were tried and lose. Letting the units beside the
   first one run on made one step longer than 150 s, because the kernel
   spreads a single long distance over every core already; 10 s steps were
   behind 2 s ones after eight minutes, with fewer units in.
2. *Sweeps kept across a worker's life.* A restart pays the cold cost again;
   a unit's answer on disk under a digest of its two bodies' keys, its
   context and the worker's build makes it near nothing, at the price of a
   mesh made by another process. The sweeps mesh each body afresh already
   (docs/ARCHITECTURE.md, "One worker serves many requests"), so it is the
   shapes' own.
3. *The unit that failed last time first.* Only the order changes; a
   failing check, the usual state while editing, decides sooner.
4. *Mesh reading can abort.* `Mesh::read` computes normals with
   `BRepLib_ToolTriangulatedShape::ComputeNormals`, which threw
   `gp_Dir() - input vector has zero norm` uncaught on a mesh made with the
   wrapper's raw `Mesher` settings (`hinged-box`); `MeshSettings` meshes do
   not, but the call is unguarded.
5. *A module from another project.* The controller's 25 print poses are 25
   parts, and to share one library they need `import { mkSlab } from
   "controller/lib.js"` or the like; today they are bodies of one project.
6. *A body's checks judged again only when its graph changed* (Salsa's
   backdating, Bazel's change pruning): a library edit that moves 3 of 56 bodies
   re-measures 3 already, and still re-judges every check.
7. *The made-by marks and treatment hovers in a module.* They read part.js's
   lines; in another tab they are off.
8. *`.ts` modules.* Sucrase's `typescript` transform erases types line for
   line; the window would check them, the sandbox only erase them.

## STEP with body names and colours — next, its own session

`vendor/opencascade`'s `write_step` uses a plain `STEPControl_Writer`, so a
part's bodies arrive in other CAD programs unnamed and grey. The XCAF toolkits
that carry names, colours and assemblies (`TKXCAF`, `TKDESTEP` via
`STEPCAFControl_Writer`) are already linked in `vendor/opencascade-sys/build.rs`
— it is a binding change, recorded in `PARCAD-CHANGES.md`, with no new
dependency.

- **Names:** each `Op::Bodies` entry's name on its solid; for a one-solid part,
  the project name.
- **Colours:** from `.material()`, as the 3MF has them.
- **Units:** write millimetres explicitly. The classic STEP failure is a
  25.4× or 1000× scale from a misread header unit, so a corpus case re-reads
  each export with `probe_step` and holds its volume and bounds to the build.
- **What importers show (unverified here):** FreeCAD reads colours through
  OCCT, Fusion keeps simple RGB, Onshape reportedly stopped importing STEP
  colours in 2024, and whether Fusion keeps body names is unconfirmed. So the
  docs say "where the importer supports it". Estimate 2–3 days.

Beside it: a GLB export, which `<model-viewer>` embeds and iOS AR Quick Look
would use; and `eval/field/one-file-for-the-slicer`, written and not yet run.
