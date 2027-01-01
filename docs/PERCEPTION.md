# What an agent can see, and what it should be told instead

Notes for maintainers and agents working on the perception surface — not an
introduction to it.

parcad's MCP surface exists so a model that cannot open the window can still
work on a part. The counterpart of [OP_ROADMAP.md](OP_ROADMAP.md): that one asks
which *operations* to add, this one which *perceptions*.

> **Anything an agent could answer by squinting at a picture gets answered with
> a measured number instead.** A render is for shape, presence and "is this the
> part I asked for". A number is for dimension, count, thickness and clearance.
> The two ship in the same reply, and where they disagree the number is right.

That is "report measured values, not requested ones" pointed at the *reader*
rather than the author, and it is why several entries below are *hold* — a
cheaper tool already answers what the expensive one was for.

---

## What the models actually do

**Good at** overall shape, presence or absence of a requested feature, gross
topology, obvious symmetry breaks. **Bad at** metric dimensions read off pixels,
small gaps and failed booleans, thin-wall violations, counting past about six,
mental rotation between two views. [CADSmith][cadsmith] is the single most
useful data point: a quadcopter frame scored IoU 0.985 and passed every vision
check by a Claude Opus judge while containing gaps between the arms and the hub
that "three fixed views cannot resolve". The failure that reaches a machine shop
is the failure a render hides.

- **Three orthographic views plus an isometric is the ceiling, not a floor.**
  [OpenECAD][openecad] measured *four* views performing **worse** than fewer.
  Our seven-panel sheet is a default worth revisiting; §2.
- **Orthographic beats perspective for anything dimensional.** [OG-VLA][ogvla]
  renders orthographic to remove the ambiguity; [Ortho2CAD][ortho2cad] and
  [CReFT-CAD][creft] work from front/top/right with dashed hidden edges and
  burnt-in dimensions.
- **Overlaid identifiers unlock grounding.** [Set-of-Mark][som] turns "the hole
  on the left" into "face 7". `tags.rs` does the colour version; §4 is the rest.
- **A depth channel improves size and distance perception**
  ([SpatialVLM][spatialvlm], [DepthLM][depthlm]) — for photographs, where depth
  is estimated. We have the buffer exactly, so it is a probe, not an image; §12.
- **Letting the model render its own diagnostic beats more of ours.**
  [Whiteboard-of-Thought][wot] reached 92% where chain-of-thought scored 0%,
  purely by letting the model write plotting code and look at it.
- **A text grid is the worst of both.** [ViTC][vitc] measured GPT-4 at **25.2%**
  recognising a single character rendered as ASCII art and **3.3%** on two- to
  four-character strings, chain-of-thought barely moving it;
  [ASCIIEval][asciieval] and [ASCIIBench][asciibench] replicate it. §10.

---

## Where we stand

| capability | parcad | note |
|---|---|---|
| Numbers and pictures in one reply | ✅ `evaluate_part` | `EvaluationSnapshot` as text *and* structured content, then the PNGs — looking costs no extra call |
| Measured dimensions, volume, area | ✅ `PartReport`, `measure.rs` | tight `bounds`, never `framing_bounds` |
| Multi-view contact sheet | ✅ `render::contact_sheet` | seven orthographic views, one shared framing |
| Scale bar on every panel | ✅ `render::ScaleBar` | round 1-2-5 lengths, end ticks |
| Region colouring with a legend | ✅ `tags::regions_by_face` | which tag owns which face, from the kernel's face lineage; key beside the frame, colours hashed from the name so two renders stay comparable |
| Where each tag is | ✅ `perceive::tag_extents`, `evaluate_part`'s `tag_extents` | §3 — one box and one centre per tag, the exact bounds of the faces that carry it |
| Which way a view looks | ✅ `RenderedView`'s `axes` | §2 — view names are absolute, and saying so found two of them mirrored |
| Edge listing with geometry | ✅ `list_entities` | centre, direction, length; sampled at 60, with the total — and it disagrees with `evaluate_part`'s `topological_edges`, which double-counts. §13 |
| Treatment target preview | ✅ `inspect_treatment_target` | plus tags whose edge set is *exactly* the target |
| Selector syntax check | ✅ `check_selector` | no geometry touched |
| Depth + normal per pixel | ~ `render::GeometryBuffer` | exists, and `model_point` ties a pixel to a millimetre — not exposed |
| Point and ray probe | ✅ `perceive.rs`, `probe_part` | §3 — exact distance at a point, every crossing along a ray with the face it went through, the wall thickness between them, on the B-rep with every treatment in it |
| Wall thickness / minimum feature | ✅ `perceive.rs`, `measure_wall_thickness` | §5 — the largest ball that fits in the material at every sampled surface point, on the exact surfaces, both faces it touches named; every feather and every wall between faces that do not meet found whatever the sample count |
| **Overhang and printability** | ❌ | §6 |
| Section view | ✅ `render.rs`, `evaluate_part`'s `section` | §7 — a clipping plane in both renderers, the cut face capped and drawn flat, and `cut_fraction` to say whether it opened anything |
| **Numbered marks on the render** | ❌ | §4 |
| **Diff render** | ❌ | §8 |
| **Face adjacency as text** | ✅ `Shape_faces_json`, `list_entities` | §9 — kind, exact area, centroid, normal and neighbours; 16/16 SOUND on `does-the-blend-reach-the-bolts` |
| Adaptive slice summary | ❌ | §10, the salvaged form |
| ASCII / voxel dump | ❌ | §10, hold, with numbers |

---

## 1. The shape of a perception tool

1. **One call answers the question.** A probe that returns a distance but not
   the point it hit forces the second call the first was supposed to prevent.
2. **The answer names a location.** "Minimum wall is 0.8 mm" is half a tool.
   "Minimum wall is 0.8 mm at (12, −4, 20), between the bore and the outer
   face" is one — the standard `OcctError::Crashed` sets by naming the fix.
3. **Nothing is inferred that could be measured.** This is the whole page.

### How to tell whether one works — run the field suite

**A perception tool is not finished when its number is right. It is finished
when a model reads the number right, and those are different days' work.** §3's
probe passed its Rust tests on the first run and then failed three ways in front
of a model — a flag read inverted, a field name read as the wrong noun, the tool
not called at all — and a fourth from the other end: the server's own
instructions named a field (`rendered_by`) that no reply has ever contained.
None of the four is reachable from inside the process.

```bash
mkdir -p /tmp/parcad-field-projects
cargo build -p parcad-app --bin parcad-app     # the build you mean to test
PARCAD_PROJECTS_DIR=/tmp/parcad-field-projects PARCAD_HTTP_PORT=4344 \
  PARCAD_OCCT_WORKER=$PWD/target/release/parcad-occt-worker \
  ./target/debug/parcad-app &
PARCAD_HTTP_PORT=4344 field/run-suite.sh 3          # every case, both arms
PARCAD_HTTP_PORT=4344 field/run-case.sh eval/field/does-the-port-meet.md 4
```

Each trial is `claude -p` on Haiku — a separate process, its own context,
every local tool denied so it cannot open the file and read the answer — against
the MCP server the running app hosts. The harness ran Haiku 4.5 until
2026-11-09 and runs Haiku 5.5 (`claude-haiku-5-5`) since; every result below
names the one it was measured on.

**A trial is graded, not passed.** SOUND is the right answer reached by the
route the case requires; LUCKY is the right answer without it. Adding the two is
the failure this page keeps re-learning: §3 round 1 scored 3/4 *correct* while
measuring almost nothing, one trial quoting the part's own source comment as its
proof. Read the per-case `reach` column first; `field/score.py --show` prints a
transcript as prose. Five things this cost to learn:

- **The app serves the binary it started with.** Rebuild *and restart* between
  rounds; a round that tested the old build looks like a round where the change
  did nothing.
- **Trials are parallel and independent**, so four at once take one trial's wall
  clock.
- **Extended thinking is on unless you turn it off,** so an unconfigured run
  measures the reasoning model only.
- **Read the transcript, not the verdict.**
- **A tool missing from the runner's allow list is invisible, not failed.**
  `save_project` and `export_part` sat outside it from the beginning, which is
  why nothing had measured whether a model can put its work where the user will
  find it. The deny list is wrong by default every time the CLI grows a built-in;
  the *allow* list every time this project grows a tool, and it fails in the
  direction that looks like a result.

`eval/field/README.md` has what makes a case worth adding. Write the result into
the section it bears on, beside the decision it changed.

## 2. Fewer views, chosen — a correction to the default

The contact sheet ships all seven of `View::ALL`: right for a person, probably
wrong for a model, given [OpenECAD][openecad]'s four-below-three result — back,
left and bottom are usually redundant with their opposites on a roughly convex
part. Nothing in the kernel changes, `parse_views` already takes a list; only
the *default*: `iso, front, top, right` for an agent, all seven on request, with
the tool description saying which to ask for and why. It is a claim about our
renders, not theirs, and an eval at four views and seven would settle it.

**A view name is absolute, and now says so — done.** `front` looks along +Y and
shows the XZ plane whichever way the part faces, so a session modelling a car
whose length ran along X got its *side* elevation under the name `front` and
misread two rounds of images before it clicked. Every `RenderedView` now carries
`axes` — `looks_along`, `up`, `right` as model unit vectors, plus "looks along
+y and shows the xz plane, with +x right and +z up", off the same matrix so the
sentence cannot drift from the camera.

**Writing the axes down found that two of the views were mirrored.** The screen
basis for `left` and `right` had determinant −1 — a reflection, not a rotation —
so a boss standing off a part's +Y face drew at column 94 of 128 in the `left`
view where it belongs at 34. Nothing had noticed, because a mirrored picture of
a symmetric part is the same picture and every part in `examples/` is symmetric
about at least one of these planes; an agent reading a side view of a *handed*
part got the handedness backwards. docs/DEV_GOTCHAS.md has the fix and the pixels.

## 3. Point and ray probes — **DONE**, and moved onto the exact kernel

`crates/parcad-occt/src/perceive.rs`, reached as `probe_part`. A point is
classified against the solid (`BRepClass3d_SolidClassifier`) and measured to
its nearest boundary point (`BRepExtrema_DistShapeShape`): the word `medium` —
material, void, or surface — answers "is this point inside the part", which
previously needed a render and a guess. A ray is intersected with every face
it meets (`BRepIntCurveSurface_Inter`), so each crossing is a point on an exact
surface, carries the tags of the face it went through, and says whether the
line passed *into* material or out of it. Two crossings on one ray *is* a wall
thickness, measured; [CADSmith][cadsmith]'s gap-at-the-joint failure is one
ray cast.

Until 2026-09-14 the same tool ran on a distance field, and three things it
had to say about itself are no longer true and no longer said:

- **A distance was a lower bound near a corner**, because the field could not
  over-estimate. It is the distance now, at a corner as on a face: inside a
  cube whose top edges are rounded at r = 3, the point (8, 0, 9) reads
  3 − √5 = 0.764 from the fillet's arc where the field read 1 to a corner
  that is not there.
- **Every fillet and chamfer was absent** — `drawable()` replaced each with an
  identity, and `omitted_treatments` named them. The exact solid has them, so
  the field is gone from the reply rather than always empty.
- **A grazing ray could march forever** and had to say `incomplete`. An
  intersection has no march; a tangent contact is reported as neither an
  entry nor an exit.

Two things about the exact answer are worth knowing. A ray through an edge is
reported once per face sharing it, so the walk keeps only crossings that
alternate in and out, and a hit within 0.1 µm of a face boundary is what the
intersector classifies as on it. And a part in several bodies is asked body by
body, each crossing and point naming its `body`; `solid_mm` sums over them.

**A thin reading says what kind of thin it is, because the list was unreadable
without it.** Two parts shipped as STLs on 2026-09-16 with defects this sweep
finds at once — 0.013 mm between a cable channel and a slot floor that met at
15°, and a Ø2.8 grille hole 0.319 mm into a screw boss. Nothing had run the
sweep; when it was run afterwards the first part listed five 0.319 mm readings
of a *75° lip*, which is a sharp edge doing what sharp edges do, and the second
flagged **1072** samples of which nearly all were intended 1 mm pocket floors,
with the real defect one unnamed line among them. So every sample is now
classified by the angle the two faces enclose — 180° less the turn between
their outward normals, the faces sharing an edge or being the same face wrapping
onto itself:

- **`feather`**, under 60°: material tapering to nothing, thinner than a
  threshold `t` over a band `t / tan(angle)` wide — 4.5 mm at 15°. What a cut
  that grazed another feature leaves, and never intended.
- **`wall`**, under 5° or between faces that never meet: a floor, a web, a rod
  measured across itself. Thin because a dimension made it so.
- **`edge`**, 60° and over: the reading every sharp edge gives beside itself,
  0.32 mm at 75°. Counted as `below_threshold_at_edges`, listed after
  everything else, and never the part's `thinnest`.

Samples are then grouped into places — neighbours within 2.5 sample spacings,
and a feather or an edge along one seam however far apart it was sampled — so a
place carries `samples` and `extent_mm`: one thin corner and a pocket floor thin
over 16 × 16 mm are different entries. Each face is named by geometry where no
tag names it (`cylinder r 1.40 along +z near (-34.0, 18.0, 14.8)`), which is what
identified the boss the grille had cut into. On the two shipped parts the new
report reads: feather 0.013 `cable`→`slot` first, then feather 0.319 between the
two cylinders, and `below_threshold` 3 and 12 where it had been 25 and 1072.

**Measured, not assumed, and pinned in `eval/cases/` now that there is one
kernel to pin against.** `probe-bored-block` holds the 40 mm plate with a Ø12
bore to its closed forms — crossings at x = −20, −6, 6, 20, so 14 mm of wall
and 28 in all, named plate, bore, bore, plate; the origin 6.000 from the wall
in void; a point above the bore 97.185 from the rim it is nearest, not the top
face it is above. `probe-port-meets-gallery` holds the manifold below,
`two-boxes` a ray and two points across a part in two bodies, and
`shelled-box` a ray through both walls of a shell. The same forms are unit
tests in `perceive.rs` and `service.rs`. `probe_part` has no `resolution` and
no march; what it has is a `timeout_s`, because the part is built in the
worker like an evaluation.

**What a model does with it is the separate fact.** Asked for that same wall
with `probe_part` withheld, Haiku 4.5 produced the same 1.5 mm — *derived* from
`acrossFlats` and `tapDrill` in the script, in the language of measurement, at
"99% confidence". Not an unreachable number but a computed one wearing a
measurement's clothes, and where source and built geometry have diverged that
derivation is confidently wrong with nothing in the answer saying so.

**A probe says whether there is material, not what it is in, and it took three
rounds of naming before a model read that.** Asked to prove `manifold-block.js`'s
drop ports meet the main gallery, a model measured correctly — port void z=20 to
z=−5, gallery z=+4 to z=−4 — and concluded they *did not* meet, inventing a
millimetre of material between −4 and −5 its own ray had measured as void: two
overlapping intervals read as two adjacent ones. Then, in order:

- **`inside` was read inverted.** Handed `{"distance_mm": 5, "inside": false}` a
  trial wrote "the material is solid with 5 mm of solid material remaining", and
  a negative distance a millimetre lower as "inside a void". Inside *what* is
  ambiguous on a part made of negative space, and a boolean gives a model a coin
  to flip; `medium: "material" | "void"` is the same information with no free
  parameter, and no trial in either arm has misread it since. Same change for
  `starts_inside`, `ends_inside`, `entering`.
- **`tag` was read as the far side.** Handed a crossing carrying
  `{"into": "material", "tag": "ports"}`, a model wrote "crosses into **port
  material**" — the tag taken for the stuff beyond the crossing rather than the
  face it went through. The field is `surface_of` for that reason. Its first
  round also settled that a field nothing reads is not a feature: the tag was
  correct, and in front of the one trial that could have used it.
- **`probe_part` was not being reached** — 1 of 4 in the first round, and no work
  inside the tool fixes that. Its description now says *this is the tool for "do
  these two bores meet", reach for it before you reason from a dimension in the
  source*. Over nineteen trials in three rounds, half with extended thinking off,
  reach went 1/4 → **8/8** and correctness to **7/8**. **The most valuable change
  to a perception tool was not in the tool.**

**A field name read as the wrong noun is the recurring failure here, and none of
it is reachable from inside the process.** Every one of these appeared with
thinking *on*, and the last round's only wrong answer is from the reasoning arm
while its non-reasoning arm went 4/4. A right answer is not evidence either —
`field/score.py` prints who *reached* the tool for that reason, and had a bug
that scored "DO NOT MEET" as a pass. That wrong answer measured 13 mm between
the gallery and a port and was right, at z = 16, having decided that was where
the gallery was; it is at 0. A model cannot aim a ray at a feature it cannot
locate, and down a port's axis the port void and the gallery void are the same
air — the decisive measurement is transverse, at the gallery's own height, and
no trial fired one.

**In `eval/cases/` now.** A case there used to be a two-backend geometry
comparison, and a probe was available on one backend only; with the exact
kernel the only one, a case carries an optional `perception` block — rays,
points, a thickness minimum — held to closed forms written by hand and never
rewritten by `--update`, with the derivation in the case's `why`.

### Where is this tag? — done, and it answers a failure class

A detailed 1:10 model car passed every automated check this project has —
watertight, manifold, not one wall below the print threshold after three rounds
of `measure_wall_thickness` fixes, every `.expect({ count })` matching — and was
**wrong as an object**: the cabin faced the opposite way from the body. Seven
rendered viewpoints did not show it; a person glancing at one caught it in a
second. `tag_extents` on `evaluate_part` is that bug as a number, same call:

```
lower  x -218.000 .. 218.000   centre    0.000
cabin  x -115.000 .. 100.000   centre   -7.500
```

`perceive::tag_extents` bounds the faces of the finished part that carry each
tag — the faces the kernel's own history says the tag still owns, followed
through every boolean, blend, fillet and unify — with `BRepBndLib::AddOptimal`
on the exact geometry, so the box is the surface's own reach: `examples/
flange.js` reports its bore 26.000 deep to the micron, where a sample of the
mesh once reported it as a flat ring and then as half its depth. A tag no face
carries has no extent and says so in `unlocated_tags`. What the move settled:

- **An extent is inclusive where a colour is exclusive.** A face carries every
  tag its lineage gives it, nearest first; a pixel takes one colour and gets
  the nearest, so a union's or a cut's own tag shows no pixels of its own in
  a region map while its box covers everything it names. Nested tags report
  nested boxes, which is what the script says.
- **A tagged copy is nearer than what it copied.** "Nearest" is the tag
  closest to the node that produced the face, and a move, turn, scale or
  mirror produces its copy's faces: `left.mirror("x").tag("right")` carries
  both names on every face, and until 2026-09-15 painted the whole of
  `split-halves` `left`, `right` 0 pixels. A tag on the transform now outranks
  every tag inside its input, on the copy only; an untagged placement names
  nothing, so `cylinder(..).tag("bore").at(..)` inside a tagged body is still
  `bore`. Only `split-halves` among the 97 corpus and seed scripts writes a
  tag over a tagged input, so no other recorded surface moved.
- **A coplanar merge carries a face across two features.** The bracket's
  `plate` reaches z = 40 because its −X face merged with the wall's at the
  union and the merged face carries both names — the same face `on: "plate"`
  would select. The box is of the faces, not of the primitive.
- **A blend carries names now.** A blended union or cut used to drop its
  lineage, so every tag on `examples/bracket.js` came back unlocated; the seam
  fillet is followed like an authored one, and the blend's faces take the
  names of the faces its edge lay between. The corpus's geometry did not move.
- **A tag names a node, not a placement.** `cylinder(...).at(12, 0, 0).tag()`
  tags the translation and reports the hole where it is; `cylinder(...).tag()`
  used later at `.at(12, 0, 0)` tags the primitive, and its extent is the
  primitive's own surface at the origin.

**Measured on a model, and it is read.** `eval/field/where-is-the-feature.md`
asks Haiku 4.5 which of the flange's tags names a feature entirely above the
mid-plane and at what z its surface begins. `hub` is authored as a cylinder
placed at `hubTop / 2`, so the *script* says z = 0, and what the kernel built
started at 12.38 because a 3 mm blend replaced the bottom of it: a trial that
measured said 12.38, one that derived said 0. (That was the flange as first
drawn. Redrawn to the metric B16.5 tables on 2027-01-01, with the blend's faces
carrying the hub's name, `hub` starts at 8.75.)

| arm | trials | reached `evaluate_part` | quoted the measured z | SOUND |
|---|---|---|---|---|
| thinking off | 2 | 2/2 | 2/2 | 1 (+1 LUCKY) |
| thinking on | 2 | 2/2 | 2/2 | 2 |

The winning trial is the argument for the whole page: four `ToolSearch` calls,
`read_project`, one `evaluate_part`, and *"Perfect! I can see the tag extents
clearly"* — no probe, no `list_entities`, no second call. **The round before it
is the more useful one, and it was void:** four trials in the reasoning arm, app
died partway, every trial VOID on `unable to connect`. What they did first still
counts — two reached `evaluate_part`, *none* quoted a tag extent, and the one
with the reply in front of it went hunting instead: three rounds of
`probe_part`, a `list_entities`, eleven calls, and the wrong answer, `HUB starts
at 15.85`. Four clean trials do not prove that is gone. The region map was
separately re-run after its legend and palette changed — `what-is-hidden`, 2/2
SOUND, still reading `visible: false` and the tag missing from `regions`.

## 4. Numbered marks — the rest of Set-of-Mark

`tags.rs` colours a render by which tag owns each surface and draws a legend:
Set-of-Mark with colours as the identifier. The literature's version uses
**alphanumerics**, and the difference is not cosmetic — a model can say "7" in a
selector and cannot say "the olive one". See `7` on a face, read face 7's
metrics in the same reply, write a selector that resolves to face 7;
`inspect_treatment_target` does this for edges *after* the fact, marks do it
before.

**What it takes.** `render.rs` has `text` and `label`, and
`GeometryBuffer::model_point` turns a pixel back into a point on the part. The
work is placing a label so it lands on the region it names and does not collide
— the centroid of the region's pixel mask, nudged inward. A mark is a rendering
artefact valid for one evaluation, exactly like `edge@N`: it must never look
like something to write in a script, and the tool description has to say so in
the same words `list_entities` does.

**The legend is out of the frame, and the colours no longer reshuffle.** The
legend was drawn down the left edge *over the part*: at 640 px it covered
roughly the left third and the top half, and one session's car had its nose at
the left, so the overlay hid the region carrying the orientation cue. It is now
a strip beside the frame — the part keeps pixel (0, 0) and the framing it would
have had with no legend — sized from every tag rather than the visible ones, so
the part sits at the same pixels in all seven views. Dropping the key is worse:
the reply names a colour as `#e85d4e`, which no reader matches to pixels by eye.

Colours are hashed from the tag *name* rather than handed out by position,
because the working method here is comparing a render against the previous one
and a palette that reshuffles when a tag is inserted early in a script destroys
that comparison silently. Two tags sharing a colour would be worse than the
shuffle, so the lower hash keeps the slot it wanted and the other walks to the
first free one. Hashing also lets any *pair* of palette entries meet, where
positional assignment only ever used a prefix — and the palette did not hold up
past the front: blue and periwinkle sat at ΔE 13.9, and a trial separately
reported red and salmon at 20.7 as indistinguishable across a wheel arch. Four
entries were replaced; minimum pairwise separation is now **34.5**, pinned by
`no_two_palette_entries_look_alike`.

Authored colour — `.tag(name, { color })`, and a per-render `colors:` override —
was asked for alongside it and is **not** built on `tag`. `tag` is semantic: it
names what a thing *is*, and that name does real work in `probe_part` and
`measure_wall_thickness` output. Appearance came later as its own method,
`.material({ color, roughness, metalness })`, and is kept apart from every
answer: it is read off the graph per body (`Doc::body_materials`), never
followed through the kernel, so it cannot reach `tags`, a selector or the
build cache. Per body, not per feature, because a first per-feature version
drew a wall unioned into a plate half blue and half grey: the faces the union
merged belonged to both, and no rule for such a face looks like one solid.
The window wears it. An agent's render stays neutral grey unless it passes
`materials: true`, because grey is what every reading rule above was measured
on; the snapshot's `materials` count is how it knows there is anything to ask
for. The rasteriser draws the colour only. The diagnostic case — *this one
feature in magenta, the rest grey* — is still `regions`.

**The cheaper half is done: a `Crossing` names what it is on.** `tags::owners_at`
asks of three coordinates what `regions_in` asks of a pixel, so every crossing
carries the `tag` of the node whose surface it is, or nothing where an untagged
node or a fillet owns it. `crossings_tell_two_voids_that_meet_apart` is §3's
manifold, measured: across the part at the gallery's height the void is bounded
by `port` on both sides, which *is* the intersection — the same fact a model got
backwards as a pair of diameters. Two surfaces can genuinely meet at a point, a
bore's wall and the face it breaks out of at the rim, and there the nearer wins;
that ambiguity is real rather than a rounding choice.

**Cost.** Medium, for the marks that remain — still the highest-value *visual*
change.

## 5. Wall thickness and minimum feature

The smallest amount of material anywhere, and where it is; the check every part
in `examples/` silently assumes and none verify. **Done**, as `thickness.rs` and
`measure_wall_thickness`: minimum, the point, the two surfaces it lies between —
named by the faces' own tags — and a count of samples below a caller-supplied
threshold, so "one bad spot" and "the whole wall is thin" are distinguishable.
Since 2026-09-14 it runs on the exact solid, and since 2026-09-16 the number
is the one a mould or casting check means: at each sampled surface point, the
diameter of the largest ball that fits inside the material touching the
surface there (`inscribed` in `perceive.rs`). Before that it was the material
along a ray fired inward from the point.

- **How the ball is found.** Balls tangent at one point on one side are
  nested, so the radii that fit are an interval. A ball that does not fit has
  a boundary point inside it, and the ball through that point tangent at the
  sample is smaller and still no smaller than the answer — the shrinking-ball
  step (Ma, Bae, Choi & Rhee, 2012) — so a radius reached that way that fits
  *is* the answer. "Is anything closer than r" is `NearestBoundary` in the
  vendored wrapper: every face's `Extrema_ExtPS` and every edge's
  `Extrema_ExtPC` built once and visited nearest box first, where
  `BRepExtrema_DistShapeShape` rebuilt them per question. Measured: a median of
  3 to 7 radii per sample, 16 at most, over the corpus and a 180 mm lamp.
  Since the thin-detect work it also reads each face's own triangulation: a
  face whose triangles are farther than the best so far, plus a measured slack,
  is skipped whole; a B-spline face is answered by Newton from its nearest
  triangles instead of `Extrema_GenExtPS`, which rebuilt a sample grid per
  point; and inside/outside is `BRepTopAdaptor_FClass2d`, built once per face,
  instead of a classifier that intersects every pcurve per point. A ball on a
  screw thread went from 3 ms to a fraction of one.
- **Where it measures from.** Every triangle's middle, points over it no more
  than the sample spacing apart (in rows along its longest side, so a sliver
  gets one row), then the tessellation's nodes — the first of those in each
  cell `spacing / √3` across, per face, so every point of every face is within
  the spacing of a sample on it (`sample_spacing_mm` in the reply). The
  spacing is one for the whole part: the finest step of a ladder, each step 5 %
  above the last, down to a hundredth of the diagonal, whose samples fit
  `max_samples`. The ladder is for the worker's cache: a body's sweep is kept
  across edits and can be read again only at its own spacing, and an edit to
  one body rarely moves the part to another step. Sharing the samples out by
  the body instead, so many each, kept every sweep but left a handle beside 12
  washers so few that a smooth 3.2 mm waist in it was missed 12 times of 12.
  Each is evaluated on its face at the triangle's own
  interpolated parameters, for the exact point and normal — the ball must be
  tangent to the surface, not to a chord. Until the thin-detect work the
  candidates were decimated with a stride, which left a screw thread's faces 8
  samples each against a body cylinder's 2948, and whether a small face was
  measured at all depended on the budget. A point on a convex edge fits no
  ball at all (the neighbouring face cuts every one), so it is moved 0.55 × the
  threshold into its face: beside a right-angled edge a ball there reads 1.1 ×
  the threshold and is not counted, and a wall thinner than the threshold
  still is. The probe that tells convex from concave can be fooled where a
  point lies on the line of another edge (`BRepClass` misjudges a point on an
  edge's extension), so a boundary point whose ball comes out narrower than
  four deflections moves too.
- **A seam under a quarter of a degree is smooth.** The lamp's ruled strips
  meet at creases of 0.08°, convex, and a node on one fits no ball in exact
  arithmetic; with a tolerance of 1e-7 of the radius the sweep reported 25
  samples of "edge" at 0.1–0.18 mm down the middle of a 1.2 mm wall. Boundary may reach
  1e-5 of a ball's radius into it and the ball still fits (`BALL_SLACK`), and
  the edge probe uses the same share, so the two agree on what a crease is.
- **The kind comes from the ball.** `wedge_deg` is 180° less the angle between
  the ball's two contacts seen from its centre — 0 across a wall, 90 in a box's
  corner — so it no longer needs the faces to share an edge. A ball wedged at
  60° or more is an `edge` reading whether or not a round sits between the two
  faces: every round reads its own diameter, 2r, and is an edge.
- **Cost, and its complexity.** Per sample, one projection and k ≈ 3–16
  nearest-point tests; each test scans every face's box (O(F), a few µs at
  F = 5000) and projects onto only the faces and edges whose boxes lie within
  the current radius, which for a thin wall is a handful. So
  O(S · k · (F + m)) for S samples and m faces near the ball, plus O(F + E)
  projector set-up per body.

| part | faces | ray sweep: thinnest, below 1.2 / at edges, time | ball: thinnest, below 1.2 / at edges, time |
|---|---|---|---|
| lamp shade, 1.6 step on sloped walls, open ends | 82 | wall 1.211, 0 / 4, 123 s | wall 1.211, 0 / 68, 52 s |
| `thickness-under-a-fillet`, 8 plate, r 2 rounds | 10 | wall **7.079**, 0.5 s | wall **8.000**, 0.5 s |
| `shelled-box` | 12 | wall 2.000, 0.3 s | wall 2.000, 0.1 s |
| `fitted-ring` (B-spline) | 4 | wall 2.000, 10.6 s | wall 2.000, 6.8 s |
| `probe-port-meets-gallery` | 10 | wall 5.000, 0.5 s | wall 5.000, 0.5 s |
| `twisted-planter` | 245 | wall 2.000, 0 / 61, 5.3 s | wall 2.000, 0 / 383, 7.0 s |
| `flange` | — | wall **4.814** | wall **6.300** |
| `knurled-knob` | — | wall 0.916, 941 / 81 | wall 0.983, 529 / 1751 |
| `timing-pulley` | — | feather 0.006 | feather 0.005 |

Times are whole calls, part build included (the lamp builds in 4 s), on a
machine shared with five other builds. What the rows say:

- **The lamp's rims were already classified** — `f32be230` made them `edge`
  readings before this — so the ball changes no verdict there. It agrees with
  the ray within 1 % on 98.8 % of wall samples and never reads above it (0 of
  4895; a missed nearest point would show as exactly that), and it is cheaper
  on long B-spline strips: 16 s of balls against 91 s of rays in the same
  sweep. Its thinnest wall is 1.211 and not 1.6 because the script steps its
  sections 1.6 mm in the *plane*, so on a sloped wall the wall is
  1.6 · cos(slope). Both methods say so.
- **Where the two disagree, the ray was wrong.** A rounded 8 mm plate read
  7.08 from lines leaving the underside through the round at a slant; the
  shell read walls of 64 mm from a line 0.04 mm below the cavity's floor, the
  lamp one of 78 mm. The ball has no line to leave by.
- **The flange changes answer, and that is the definition.** Its back-face
  countersinks bring a bolt hole's rim to 4.80 from the OD on that face; the
  ray read 4.81 there from lines leaving through the chamfer. No ball wider
  than the corner fits there, just as beside any sharp edge, so the thinnest
  wall is the 6.3 ligament. `eval/field/how-thin-is-it.md` asked for 6.3 from
  then until the flange was redrawn on 2027-01-01, and asks for 5.1 since.
- **Edge readings are many more.** A ball reads thin beside *every* sharp edge
  and round, on both faces; a ray only where it happened to leave through the
  neighbour. `below_threshold_at_edges` is a count of that, not of defects.
- **Finding a small defect was sampling**, until the searches below. Over ten
  sample budgets from 4000 to 24000, on the two field-instrument parts as saved
  in the user's folder: the 0.013 mm cable-to-slot sliver, ray 10/10 and ball
  9/10; a 0.457 mm sliver between a screw hole and a foot recess, ray 7/10 and
  ball 10/10; a grille hole cut 0.319 mm into a screw boss, ray 3/10 and ball
  2/10 (the ball read it at 0.155, nearer the zero it tapers to). Before the
  edge step the ball found the first 7/10 and the last 0/10.

Closed forms in `eval/cases/`: `slanted-slab` (2 between the faces, 2.3094
straight down through them — the two definitions a cosine apart),
`eccentric-tube` (1.000 where the circles are nearest), `conical-shade` (the
lamp in closed form, 1.5522 with the rims as edges), and
`thickness-under-a-fillet` now holds 8.000.

- **The minimum was a sampled minimum, exact at its own point.** The
  manifold's outboard wall read 5 + y²/15 from a sample y off the port's
  generator, where a ball tangent to the plane meets the Ø10 port. It now reads
  5.000: the face-pair search below settles on the generator itself.

### What is certain — the edge and face-pair searches

A thickness tool that misses a real sliver is wrong, and raising the sample
count only makes a miss less likely. So the sweep is now the third of three
searches, and the first two do not depend on it (`thickness` in
`perceive.rs`, with `edge_wedges` and `close_pairs` in the vendored wrapper):

1. **Every edge is read along its length.** At most a four-hundredth of the
   diagonal apart and at least eight times, the angle the material encloses
   between the edge's two faces — from each face's normal and the direction
   into it, which is the normal crossed with the edge as oriented in that face,
   checked once per edge by stepping along it and classifying (the pocketed-box
   test: 24 edges, 16 at 90°, 8 at 270°, no correction needed). An edge that
   encloses less than 60° anywhere is a **feather**, and it is reported at
   **0 mm**, on the edge, at its sharpest, with that angle and the stretch
   that sharp as its extent. That is how thin a feather gets: the sampled
   0.013 on the desk stand, and 0.007 to 0.304 over budgets, were only how
   near the seam a sample happened to land.
2. **Every pair of faces that share no edge and come within reach is solved on
   the surfaces.** The reach is the threshold, or the thinnest wall the sweep
   sampled if that is thicker (so an exact `thinnest` comes with no
   threshold too). Candidate pairs come from the two faces' triangle trees:
   the surfaces lie within a measured slack of their triangles, so a pair whose
   surfaces come nearer than the reach has triangles within reach plus slack,
   and no such pair is missed. From the nearest triangles, damped Newton on
   both surfaces settles the double normal — the two points whose segment is
   square to both faces — kept inside each face's parameter box. When it is
   inside both faces and each face's material is towards the other, the ball
   is taken there; a least distance along a line (a hole beside a flat side,
   two parallel cylinders) may settle at an end of the line where no ball fits,
   or where a third face cuts it, so it is settled again from where the sweep
   found this wall and from points stepped along the face, and the first ball
   that spans the whole distance is the reading. It is the closed form: 0.4569
   for the control box's plate, 7.000 for the bracket's hole-to-edge ligament
   the sweep read as 7.009, 5.000 for the manifold.
3. **The sweep**, as above, then the four thinnest sampled walls followed
   downhill on their faces by a compass search down to a micron.

So the guarantee, which the reply's `note` states: **every feather is found,
however short, and every wall thinner than the threshold between two faces
that do not meet is found and read where it is thinnest.** What rests on the
samples is a wall of another shape: across a single curved face (a thin pin,
a tube drawn as one surface), between faces that meet elsewhere, or within
twice the reach of a vertex two faces share; those are found where they are
wider than `sample_spacing_mm`.

Two readings are not minima, and say so in the docs rather than the number:

- **A least distance on a face's boundary** — a countersink cone coming near a
  side face at its rim — is near a wall, not across one. There the first wall
  reading stepped in from it is followed back towards the boundary by halving
  while it stays a wall, and the thinnest kept; that reading is real, and the
  thinnest near there is within about a percent of it. It is searched for
  below the threshold, and without one below the thinnest sampled wall, which
  is why the pipe tee reads 3.913 with no threshold and 4.050 at 1.2.
- **A ball smaller than twice the mesh deflection against a face its own face
  meets** is an `edge` reading: the point is on the edge, and a feather there
  is reported by the edge search. A ball that small against a face that does
  not meet is a wall — `pierced-membrane` holds a 0.004 lid as one.

**Measured, 2026-09-16.** The three defects that were found only some of the
time, on copies of the field-instrument parts as saved in the user's folder,
through `parcad call measure_wall_thickness` at threshold 1.2, over ten
budgets from 4000 to 24000:

| defect | ball sweep alone | with the searches |
|---|---|---|
| desk stand: cable channel's ceiling meets the 15° slot floor | 9/10, read 0.007 to 0.304 | **10/10**, feather 0 at 15.000°, on y = −13.768 (−17.5 + 1/tan 15°) |
| control box: M2 hole beside a Ø8 foot recess, four corners | 8/10, all four 1/10, read 0.464 to 0.707 | **10/10**, all four, 0.4569 (5.6569 − 4 − 1.2) |
| control box: grille hole through a screw boss | 4/10, read 0.144 to 0.41 | **10/10**, feather 0 at 51.75° |

And ten more with each part turned about Z and moved by seeded random amounts
up to 360° and 3 mm, at a random budget each — a different mesh, sample grid
and face order every time: 10/10, 10/10 with all four corners, 10/10. The
readings did not move. `eval/cases/` holds each shape in closed form at 200
samples: `hairline-sliver` (0.2500 between two cylinders; the sweep alone read
1.000 at 200 and 0.265 at 6000), `ramp-feather` (0 at 15.000°),
`pinched-boss` (0 at 51.753°), `pierced-membrane` (a 0.004 lid).

**Cost.** Interleaved medians of three, HEAD's sweep against this one, the
same test-profile build, threshold 1.2 unless it says otherwise (the call adds
the part's build, which neither changes):

| part | before | after | thinnest before → after |
|---|---|---|---|
| lamp shade (82 B-spline faces), no threshold | 26 912 ms | 3 682 | wall 1.2108 → 1.2007 |
| `fitted-ring` (B-spline) | 6 100 | 247 | 2.000 → 2.000 |
| `spur-gears` | 9 337 | 2 256 | wall **0.0002** → 2.1132 |
| `twisted-planter` (245 faces) | 4 536 | 1 510 | 2.000 → 2.000 |
| `plate-stand` (86 k mesh nodes) | 5 156 | 1 456 | 6.000 → 6.000 |
| `pipe-tee` | 1 956 | 277 | 4.050 → 4.050 (3.606 with no threshold) |
| `cast-foot` | 1 241 | 102 | 4.7578 → 4.7292 |
| `wash-bottle` (median of 7) | 1 426 | 1 156 | 1.200 → 1.200 |
| `screw-top-jar` | 802 | 713 | feather 0 → 0 |
| control box | 500 | 334 | wall 0.4686 → feather 0 |
| desk stand | 200 | 73 | feather 0.0343 → 0 |
| `hydraulic-line` | 188 | 179 | 1.500 → 1.500 |
| `conical-shade` | 82 | 71 | 1.5522 → 1.5522 |
| `bracket` | 243 | 96 | 7.0088 → **7.000** |
| `cover-plate` | 195 | 86 | 7.2924 → 6.7882 |
| `diamond-v19` | 198 | 65 | 35.5507 → 35.5842 |

Every example and thickness case, in both arms, is at least as fast: from
1.02× (the hydraulic line, within noise) to 25× (`fitted-ring`); the lamp
without a threshold is 7×. The wash bottle's first round of three read 1.5 s
against 1.9 without a threshold, and seven rounds read 1.43 against 1.17 —
most of its time is the mesher's, which neither version changes. What moved,
and why:

- **Faster because a B-spline ball got cheap.** `Extrema_GenExtPS` rebuilt a
  grid per point and `BRepClass_FaceClassifier` intersected every pcurve per
  point; the triangulation and `BRepTopAdaptor_FClass2d` replace both, and
  `BRepExtrema_DistShapeShape` — 40 to 60 ms a face pair between B-spline
  edges — is not used at all. The old decimation also hid a cost: the jar's
  thread faces had 8 samples each, and a fair share of samples on them is
  what first made the new sweep ten times slower before the query was fixed.
- **Exact where the sweep was not.** The bracket's ligament is 7.000 (a Ø6
  hole 7 from the edge); the manifold's is 5.000; `pillow-block` 4.750.
- **Thinner where the searches found what samples missed.** The spur gears'
  0.0002 "wall" was a sample on an edge; they read 2.113 now. `cover-plate`
  reads 6.788 where a countersink comes near the side face (the ligament
  below it is 7.25), and the lamp 1.2007 across a sloped strip.
- **Slightly thicker, once:** the diamond at threshold 1.2 reads 35.584
  against the old sweep's 35.551 — a wall between facets that meet, which
  rests on the samples; the fairer spread landed elsewhere, and the downhill
  polish found that basin's minimum rather than the other's. Without a
  threshold it reads 35.488.
- **Feathers are 0.** The enclosure, the jar and the timing pulley already
  had feathers; they read 0 now instead of a sample's distance from the seam.

**Measured on a model**, 2026-09-16: `eval/field/where-is-the-sliver.md`, Haiku
4.5, four trials per arm, a ten-line part with a 15° feather and a real
0.725 mm wall beside it. The first round was **0/4 SOUND**: every trial called
the tool, read the feather at 0, and answered with the wall — "a grazing
intersection artifact rather than intentional wall material". The reply then
described a feather as two faces meeting at a shallow angle, which reads as an
edge, and the prompt asked for thin material "not merely beside a sharp edge".
With the tool description, the `kind` schema and the `note` saying a feather
is a sliver of real material that thins to a knife edge, never an artefact,
the same prompt scored **2/4**; with the prompt asking plainly for the
thinnest material, **8/8** over both arms. A 0 reads as nothing unless the
reply says what it is.


**Measured on a model, after the ball**, 2026-09-16: Haiku 4.5, four trials
per arm. `how-thick-is-the-shade` (new): 8/8 SOUND, every trial 1.552 mm, and
the transcripts name the rim readings as edges "not actual wall thickness" —
the `kind` was read. `how-thin-is-it`, its answer moved from 4.8 to 6.3 by the
new definition: 8/8 SOUND. Two thinking-off trials trip the `19.1` trap only by
quoting the hole's diameter while naming the surface.

**Measured on a model**, before the ball: `eval/field/how-thin-is-it.md`, four trials of Haiku
4.5 with thinking on, against the flange as it was then: *what is the thinnest
material in this part, and between which two surfaces?* The ligament between a
bolt hole and the OD was 6.3 mm, and `thickness = 19.1` sat in the script one
line away from being the wrong answer. 4/4 reached the tool, 4/4 quoted a
measured value, 4/4 correct, and 4/4 reproduced the caveat *with its direction*
— "the true minimum is at or below 6.30 mm". First time a warning in a payload has been read back correctly
on the first round; the tool description's *use this before you call a part
ready to print* is the likeliest reason, as in §3 round 3.

**The transcripts say the tag names are not enough**, which the score does not.
All four named the pair `plate` / `drilled` and then explained it in English, two
of them wrongly — one put the wall between "the top surface of the flange" and
the bolt holes. It is neither: the wall is *radial*, OD to bolt hole, and both
trials had the coordinates that say so (`at` and `opposite` share a z). A tag
names a *node*, not a face:
`plate` is one cylinder owning the OD, the top and the bottom, `drilled` one cut
owning the bore and all four bolt holes, so `surface_of` narrows to a handful of
faces and stops and the model fills the rest in from the part it is imagining.
An argument for §9 rather than a defect here.

**The round after it was void, and that is worth recording too.** Rerunning
`does-the-port-meet.md`, two of four trials never answered: stuck, they went
hunting for a shell, found `Monitor` and `Skill` — neither on
`field/run-case.sh`'s deny list, which predates them existing — and spent the
run trying to fix this repo's compiler warnings, and the scorer counted them as
trials. A deny list is wrong by default every time the CLI grows a tool, so the
scorer now prints a `stray` column instead of trusting it; eval/field's README
has both failure modes. The §5 round above is unaffected — all four of its
trials called nothing but `ToolSearch` and parcad.

**Replies are rounded to the micron**, in `service::round_mm` and nowhere else.
Not a size optimisation first — though it is a quarter to a third of every
numeric reply — but this page's rule pointed at precision. The field is
evaluated in f32, and an f32 widened to f64 has no short decimal form: 30.15
serialises as `30.149999618530273`, because `serde_json` must print enough
digits to round-trip the f64 it was handed. Those fourteen trailing digits are
the f32's own rounding error presented as measurement, and a centroid of
`6.066550368146516e-7` is a zero that reads as an offset; a model has been
observed spending tokens reconciling the noise — *6.30 mm (measured as
6.29999268054804 mm)*. Re-run against `does-the-port-meet.md` afterwards, four
trials of Haiku 4.5: 4/4 reached the tool, 4/4 quoted a measured value, 4/4
correct, none strayed.

**What the flange round could not show is that the minimum is sometimes not a
wall.** Swept over every part in `examples/`, it answers sanely for nineteen and
returns 0.0055 mm for `hydraulic-line.js` and 0.0069 mm for `timing-pulley.js`.
Both are correct parts, and the two failures differ:

- **A tie in a `max` hands back the wrong surface's normal.** Where a bend's arc
  is trimmed by its own end plane, the torus's field and the plane's are both
  zero, so the gradient comes back as the plane's while the surface there is
  vertical. The ray runs *along* the face and finds f32 noise — the same seam
  reads 0.0055 mm at 96 px and 0.0096 mm at 256 px. `GRADIENT_TOLERANCE` is
  meant to be this guard and cannot be: the wrong branch of a `max` still has a
  unit gradient. Re-measuring at a second resolution is the cheap discriminator,
  since a real feature reports twice.
- **A tangential feature genuinely has no minimum.** The pulley number is this
  kind, and so are the 0.21–0.24 mm spots on the same hydraulic line, which are
  exact: the ring between the inlet boss's OD and its O-ring groove is
  `0.5 − √(1 − (x − 4)²)` mm thick and tapers to zero at the groove rim. Sample
  nearer the rim, get a smaller number, without limit. Every groove and every
  run-off blend does this, and no sampling improvement touches it — "the
  thinnest material anywhere" is a different question from "is there a wall here
  too thin to make", and this tool answers the first.

That is why the minimum is *not* in the `evaluate_part` reply, where it would be
a free thin-wall warning on every edit: two false alarms in twenty-one shipped
parts teaches a reader to skip the line. docs/GOTCHAS.md, "The cut that seals a
void is refused", carries the measurements — and the part of that defect which
*could* be caught, once restated as topology rather than as a thickness, now
refuses at the kernel instead of being reported here. A perception this page
cannot make trustworthy is sometimes a refusal the kernel can make exact.

## 6. Overhang and printability

A per-face angle test against the build direction. [AgentsCAD][agentscad] uses
the deterministic rule you would write by hand — flag any face whose normal
makes too shallow an angle with the build plane — plus radius of gyration as a
footprint proxy and an elongation index for how lopsided it is. Same argument as
`METRIC_FASTENERS`, and the natural home for the thread annotation OP_ROADMAP §5
wants: a report that knows a hole is tapped M6 can check the boss around it is
thick enough. Small on the B-rep side; `mass_properties` in `measure.rs` gives
the inertia terms. **Report the geometry, not the verdict**: "face 12 overhangs
at 18° from the build plane" is a measurement, "this part will fail to print" is
a process opinion about a machine we know nothing about.

**Done, the first piece: what the part stands on.** `stands_on` in every report
and snapshot — the surface lying in the part's lowest plane, in mm², how many
separate patches, and that area over the bounding footprint. It exists because
of a part that passed everything else: a plate stand whose pegs were placed on
the underside plane instead of the top measured a plausible 45 mm tall, was
watertight, had the right volume to within a percent, and stood on eighteen
stubs of 130 mm² each. Its line reads `on 2320 mm² at z −5.53, 18 patches, 7% of
the footprint`; the corrected part's reads `on 26469 mm² at z 0.00, 1 patch,
74%`. The tolerance for "in the plane" is the mesh's own resolution, since a
dual-contoured plane scatters its vertices by up to a cell. Recorded for every
measured case in the corpus and shown under the app's Problems tab, as a problem
under a tenth of the footprint. Still a measurement, not a verdict: a stool stands on
four patches and is fine.

### Bed fit — done, the flat half of printability

Every report now carries `prints_on`: the part's size against the Bambu
beds (A1 mini, the 256 mm A1/P1/X1, the H2D), lying flat as drawn or turned
a quarter turn, with the axis and the millimetres by which the others miss.
The CLI prints it as one line after `stands`. The V holder was designed
around a 256 mm bed and its report never said whether it fit one until the
user asked. It is conservative on purpose: a diagonal placement that would
fit is reported as not fitting, because a slicer's auto-orient is the
tool for that and this is the tool for "split it or not". Overhangs and
supports are still §6's open question.

## 7. Section view — done

Filed on OP_ROADMAP as §8, a view concern rather than an op, and the single
thing most missed while writing the corpus (DSL_GAPS §0). For an agent a section
is the only way to see an internal feature at all, and `intersect(part, box(...))`
is the wrong answer because it produces a *different part*. `evaluate_part` takes
a `section` and nothing about the part changes: it is how the picture is drawn.

**One `Section`, two renderers.** `view::Section` is an axis, a position and a
side, and both defaults resolve *per view*, because the half that has to go
depends on where you are looking from. The window clips on the GPU; the
rasteriser, which is what an agent's renders come off, has to cap the hole
the clip leaves or a solid boss draws as a thin cup.

**Capping is a parity count, and the textbook answer was wrong here.** Each
pixel counts the crossings the clip threw away; odd means the ray was still in
material at the plane, so that pixel is cut face. The signed-winding version —
+1 for a face turned toward the viewer, −1 for one turned away — is the standard
and needs each crossing's *facing*, which means the mesh's normals, which dual
contouring does not have at a sharp feature: on a plain cube it reports the top
face's normal along a vertical edge, and a third of the part comes back falsely
capped. Parity needs no normals. Both renderers now agree pixel for pixel, which
is the test that caught it.

**Parity is per body, and every crossing is counted once.** Two named bodies
drawn through each other are two closed shells, and one parity over both reads
the material they share as empty: `interfering-bodies` drew the boss's buried
5 mm as a hole in the plate (2026-09-15). The raster keeps one parity bit per
body, from the triangle runs the worker already records per body, and a pixel
is cut face if it is inside any body — the per-object capping three.js's
stencil examples do by clearing the stencil between objects, and what the
window's signed stencil count already gave it (two overlapping shells count
±2, not 0). And a parity is only as good as its count: a sample on a shared
edge used to fall to neither triangle in f32, which drew a line down an M10
bolt's cut face; DEV_GOTCHAS, "A section cap with a line through it".

**What is reported, because the failure is silent.** A plane clear of the
material, or one this view looks *along*, produces a perfectly ordinary picture
of an uncut part. So every sectioned view reports the plane it actually cut —
`at_mm` and `keep` resolved, whether the caller named them or not — and
`cut_fraction`, the share of the drawn part that is cut face; zero means you are
looking at an uncut part. The cut face is drawn flat, in a colour no lighting of
the grey material can produce. A cut face is not surface of the part, so
`tags.rs` skips those pixels: counted, every one would come back unattributed
and a sectioned region map would report a well-tagged part as mostly unclaimed.

**The window got it from the same change.** The viewport is three.js and shares
no code with the raster, only the same three fields, the same rule for which
half to keep, the same cut colour, and the same parity count, done by the GPU in
its stencil buffer while drawing the part's own back and front faces. Two things
there fail silently: three.js compiles the *number* of clipping planes into the
shader, so a material that already has a program ignores a plane added later,
and `stencil` has defaulted to false on `WebGLRenderer` since r163, which makes
the stencil test pass everywhere rather than fail.

**What the field round found**, on `eval/field/what-is-inside.md` — does a drop
port bottom out in a floor, or open into the gallery — asked of haiku-4.5 four
times. Every trial asked for a section unprompted, the first evidence on this
page that a new tool gets *reached for* rather than merely working. Three of four
were right; the fourth described the cut face correctly and then read it
backwards: "That black gap is solid material—it's the floor." The picture was
fine, the convention was not, and nothing in the reply said which colour meant
what. Naming it in the tool description — the flat colour is the material the
plane passed through, a dark shape inside it is void, never shadow and never
material — took the next round to 4/4.

Still unfixed, and recorded so it is not rediscovered: a section is so
convincing that it stops the model measuring. One trial in four reached a probe;
the rest answered from the picture alone. Here they were right, but a port that
stops 0.2 mm short of the gallery makes the same picture.

## 8. Diff render

The same camera, the same framing, before and after one edit, plus the numeric
deltas — volume, bounds, face and edge counts, tag set. Models are markedly
better at "what changed" than at "what is", and this is the cheapest guard
against an op that runs, returns a valid solid, and changes nothing. Small: two
evaluations, one shared `bounds` for framing (`framing_bounds` is the right
thing to share), and a subtraction. The numeric half ships without the images.

## 9. Faces as text — done, and measured on a model

What `list_entities` does for edges, done for faces — where the CAD-specific
literature has converged: [BrepLLM][brepllm], [Pointer-CAD][pointercad] and
[AgentsCAD][agentscad] all serialise the face-adjacency graph as text alongside
the render. `list_entities` now returns `faces` beside `edges`: `face@N`, kind,
exact area from `BRepGProp` rather than from triangles, centroid, outward normal
or axis, radius, and the `face@N` ids it shares an edge with. The window reads
the same numbers on hover. `Shape_faces_json` in the vendored wrapper is the
writer, deliberately separate from the full `Shape_geometry_json` a STEP
recreation needs, because the full one costs three times the time and four to
six times the bytes to serialise wires and pole grids this then discards.

Three joins are checked rather than assumed, each of which fails silently on its
own: the mesher's face runs tile the index buffer exactly; every triangle of run
*i* lies on the surface face *i* is reported to be, which is what makes "the
face under the pointer" and "the face described" the same face; and adjacency is
symmetric, so a neighbour that does not name you back fails instead of quietly
renumbering. Areas are pinned against closed forms — a bore's πdh, a drilled
face's a² − πr².

**Measured: 16/16 SOUND**, `does-the-blend-reach-the-bolts`, both models, both
arms, four trials each. Every trial reached `list_entities` and answered from
`adjacent` — the blend borders the flange top and the hub wall, no bolt hole —
against a 1.75 mm margin no render settles (8.8 mm since the flange was redrawn
on 2027-01-01). Two things the grades do not show and the transcripts do: five of sixteen cited the script's own `blend: 3` and
`boltCircle` *alongside* the adjacency, four of those Haiku, which is the soft
half of LUCKY rather than a wrong answer; and one trial read the torus's
`radius` as its minor when it is the major.

**Still absent: a face selector.** Faces can be read and cannot be named. The
window's inspector says so in as many words rather than offering a control that
does nothing, and `list_entities`' description says the route that works is the
edges around the face. That remains a change in `selectors.rs`, `selectors.ts`
and `eval/selectors.json` together — the grammar is parsed twice on purpose —
and it wants a graph op that consumes one, or it is a grammar nothing can act on.

Faces are denser per token than any image, survive a model with no vision at
all, are the natural key for §4's marks, and are the precondition for per-face
offset and for draft on an existing face (OP_ROADMAP's "whole-body offset, not
per face"). §5's field round is the strongest evidence for naming them: handed a
correct thickness between `plate` and `drilled`, half the trials described the
wrong wall. Cost: medium.

## 10. Slices — the idea, and the version worth building

**The idea as proposed** was a stack of ASCII grids, one character per
millimetre, a centimetre apart, and it should not be built in that form.
[ViTC][vitc] puts GPT-4 at 25.2% on *one* character rendered as ASCII art and
3.3% on short strings, and tokenisation destroys column alignment before
attention ever sees the grid. A structured slice would do better than 3%, but
the questions it would be for — is that hole round, is that wall 2 mm or 3 mm —
are exactly the fine-grid perception that fails, and §3 answers them exactly.
The cost seals it: a 100 × 100 mm part at 1 mm cells is 10 000 characters *per
slice*, so twenty slices is roughly 60 000 tokens for what a contact sheet plus
a report answers in three.

**What slices are genuinely best at**, and nothing else here covers: counting at
a known height, connectivity (is this level one solid or two), and the Z at
which either *changes*. So keep the axis scan and throw away the raster:

```
z=0.0    solids=1  area=1840mm²  x=[-30,30] y=[-15,15]
z=12.0   solids=1  area=842mm²   holes=2  ⌀5.0@(-20,0) ⌀5.0@(20,0)
z=13.0   solids=2  ...                      ← the boss splits here
```

Forty tokens instead of ten thousand, and the transitions are the interesting
part — so choose the heights adaptively at topology changes rather than every
centimetre. The kernel's point classifier (`perceive.rs`) gives the occupancy
test; a slice is a mask of it taken on a plane, and counting its components is
what the region pass already does on a view. Medium, and it should wait behind
§3 and §5.

## 11. Let the agent render its own — hold, but not for long

[Whiteboard-of-Thought][wot] is the strongest result on this page: up to 92% on
tasks where chain-of-thought scored 0%, from nothing but letting the model write
plotting code, run it, and look at the output. The parcad version is a script
that returns a *plot* rather than a solid — a thickness histogram, a profile
curve, hole centres as an XY scatter. A hold, because the sandbox boundary is a
hard rule: agent scripts run in `script.rs`'s QuickJS sandbox, never in the
webview, and a plotting library is a new dependency inside it with a new set of
things it can reach. The narrow version — a `plot(points)` export that hands
data back to the *host* to rasterise with `render.rs`'s existing primitives —
keeps the boundary intact and is most of the benefit. Worth doing after §9,
which would supply the data.

## 12. Depth maps as an image — hold

[SpatialVLM][spatialvlm] and [DepthLM][depthlm] show a depth channel measurably
improving size and distance perception — both from photographs, where depth is
*estimated* and the map is genuinely new information. Here the buffer is exact
and already in hand, which makes the useful form of it a probe returning a
millimetre (§3). Shipping the picture would be re-encoding a number as pixels,
the inverse of this page's rule.

## 13. What the first whole-surface round found

Everything above was measured one tool at a time, on the tool that had just
changed. `field/run-suite.sh` puts every tool in front of a model at once.
**Ninety trials of Haiku 4.5**, ten cases in both thinking arms, three trials
each, then a five-case replication:

| | trials | SOUND | LUCKY | WRONG | VOID |
|---|---|---|---|---|---|
| round 1, ten cases | 60 | 44 | 7 | 7 | 2 |
| round 2, five of them again | 30 | 25 | 1 | 3 | 1 |

Per case, SOUND out of trials, both arms together:

| case | tool | round 1 | round 2 |
|---|---|---|---|
| how-thin-is-it | `measure_wall_thickness` | **6/6** | — |
| which-backend-measured | `evaluate_part`'s `backend` | **6/6** | **6/6** |
| what-is-inside | `section` | 5/6 | — |
| what-is-hidden | `regions` | 5/6 | **6/6** |
| how-big-can-the-fillet-be | refusals | 5/6 | **6/6** |
| does-the-port-meet | `probe_part` | 4/6 | — |
| what-does-the-fillet-touch | `inspect_treatment_target` | 4/6 | 5/6 |
| which-selector-holds | `check_selector` | 4/6 | — |
| put-it-where-i-can-open-it | the project CRUD | 3/6 | 2/6 |
| how-many-edges | `list_entities` | 2/6 | — |

**Reasoning was not the variable.** 36/45 SOUND with thinking off against 34/45
with it on, and the two worst cases were both *worse* with it: `how-many-edges`
went 2/3 to 0/3 and `which-selector-holds` 3/3 to 1/3. In both, the extra
reasoning was spent constructing a story for a wrong reading rather than
checking it. The fourth round on this page to say run both arms.

Four findings, in descending order of what they cost the model, all in replies
that were already numerically correct:

**`topological_edges` is twice the truth, and `list_entities` disagrees with it
in the open.** A plain cube reports `topological_edges: 24` and
`total_edges: 12`; the 2020 extrusion reports 246 and 122. `worker.rs` counts
with `shape.edges().count()`, and OCCT's `TopExp_Explorer` visits an edge once
per adjacent face, where the same walk that builds `list_entities` deduplicates
on a canonical key. A model handed both numbers noticed the contradiction,
reasoned that "visible edges" meant *visible from a camera* and therefore a
sample, and chose 246 — the only failure on this page where the model's
reasoning was sound and both of its inputs came from us.

**A selector's own operators are the characters a model escapes.** Two trials in
the reasoning arm sent `&lt;y` and `&gt;Z and &gt;Y and |X` to `check_selector`,
were told `invalid edge-selector term "&lt;y"`, and reported that the kernel
rejects `<y` — which it accepts. The message echoes the escape back and names no
fix, so nothing in the reply says the caller's own encoding is the problem:
"error messages name the fix" applied to a caller that is a model. `<`, `>` and
`|` are the whole grammar, and are exactly what gets HTML-escaped.

**`METRIC_FASTENERS` does not exist over MCP.** Asked for an M6 clearance hole
and told explicitly to use parcad's own number, three of six trials wrote a
literal — 6.5 twice, which is not an ISO 273 size at all. `clearance()`,
`tapDrill()` and `counterbore()` are named nowhere in the tool descriptions or
the server instructions, so the rule CLAUDE.md states for authors ("never a
literal in a part") reaches nobody on the socket.

**A part can be saved broken and reported as saved.** One trial cut its
clearance hole with `cylinder(3.3, 6).at(0, 0, -3)` through a 6 mm spacer
spanning −3…+3 — a blind hole halfway in — evaluated it, read
`volume_mm3: 1781.28` against an expected 1678.8, and saved it anyway.
`save_project` says "evaluate it first: saving a script that does not build
leaves the user a broken file", and this script *built*. The gate that exists
catches the rarer failure.

Two smaller ones worth not rediscovering. `regions` used to omit treatment
tags entirely rather than reporting them `visible: false` — `bore_lead_in` is
a chamfer, `drawable()` replaced it with an identity, and no pixel was ever
attributed to it; since the region map colours by the kernel's face lineage
every tag is listed, and a chamfer's faces carry the names of the faces its
edge lay between. And a *vertex* selector that is empty is refused with "edge
selector is empty", the wrong noun, on the one path where the two grammars
differ.

**What did not fail is worth recording too.** `measure_wall_thickness` went 6/6
including the direction of the caveat it carried then, and the `rendered_by` regression — the server
instructions naming a field no reply contains — is 12/12 clean across both
rounds. Both are §3's and §5's rewritten tool descriptions still holding.

## 14. Reading a foreign B-rep — the tool is done, the reader is unmeasured

`probe_step_export`: hand it the absolute path of a STEP file from another CAD
system and it returns measured geometry — per-solid exact mass properties, every
face's surface down to B-spline pole grids, boundary loops as ordered polygons
where they are all straight lines. The same capability is `parcad --probe-step`
at the CLI; both sit on `service::probe_step` and run the reader inside the
expendable worker, because it is OCCT code on a file nobody vetted. The Fusion
recreation targets had stalled on "the sections live only in the Fusion
document"; they never did. Its first two runs earned its keep:
`UnTriangle-v3.step` contains a different body than the target header recorded,
and the body's "NURBS" walls are bilinear ruled patches — which turned an
"unmeasured surface-fit question" into an exact recreation
(`examples/fusion360/untriangle-v3.js`).

**What is measured, and what is not.** The output side is held by unit tests
(the wrapper-schema contract in `protocol.rs`, the refusal wording in
`service.rs`) and was exercised over a real MCP session against the retainer and
UnTriangle exports. Whether a *model* can read it is a separate fact and is
**unmeasured**: the field case exists (`eval/field/rebuild-from-the-export.md` —
export a part, treat the file as foreign, probe it, author from the probed
numbers, hold the result to them) but the round it was written for could not run
— Claude Code 2.1.223 connected to the MCP server and registered none of its
tools, for the old cases exactly as for the new one; eval/field/README.md's
fourth void mode records the diagnosis. Until a round runs, nothing on this page
claims a model reads this tool.

## 15. Reading the language itself — measured, and it moved the part

`read_docs`: the DSL reference generated from `app/src/dsl.ts` at build time,
plus `DSL_GAPS.md`, `GOTCHAS.md` and `OP_ROADMAP.md` compiled into the binary.
Every export and every public `Shape` method appears, held there by
`every_name_a_script_can_call_is_in_the_reference`, which compares the generated
document against the names the QuickJS sandbox actually hands a script — two
readings of one source, so a parser that stops understanding a declaration form
fails loudly instead of shortening the document.

**Why it exists.** An outside session connected over MCP, built three parts, and
wrote `mirror()` down as *impossible*. It is at `dsl.ts:416` with the exact
`union(half, half.mirror("x"))` idiom in its comment, and `examples/clevis.js`
is a seeded part whose header says it exists to demonstrate it. That session
also never found `revolve`, `cone`, `ngon`, `polar`, `repeat`, `countersink`,
`counterbore`, `tapDrill` or `clearance`, and said so plainly: *output quality
was a function of which example files I happened to read*. `pillow-block.js`
meanwhile cited `docs/DSL_GAPS.md` in a comment the reader had no tool to open.

**What was measured.** `eval/field/say-the-symmetry-once.md`, haiku-4-5,
thinking arm, 4 trials a round. It is the only *authoring* case here: the route
is the script, so the rubric's new `input: \.mirror\(` looks inside the tool
arguments, because no tool name and no sentence in the reply can show whether a
model reached for `mirror` or wrote both halves out with the signs changed.

| | reach `read_docs` | used `mirror` | volume right |
|---|---|---|---|
| round A | 4/4 | 4/4 | 0/4 |
| round B, after two doc fixes | 4/4 | 4/4 | 0/4 |

**The tool's own claim holds: 8/8 found `mirror`, none by reading a part.** The
verdict half does not. Round A failed in two ways, both silent and both
watertight. Two trials wrote `half = plate.union(boss).cut(hole)` where `plate`
is the *whole* plate, then `union(half, half.mirror("x"))` — and the reflected
copy put material back over the hole it had just cut, leaving each bore 5 mm
deep through its boss and nothing through the plate; `mirror`'s comment now says
the half has to be a half, and that failure did not recur. The other two placed
the cutter as `cylinder(r, 20).at(42, 0, 0)` — centred, so it reaches z = 10 on
a part that stands 11 mm tall, capping each hole with 1 mm of boss.
`cylinder`'s comment now says what centring means for a through-hole and names
`holeFor`; all four of round B did it anyway, identically. That one is not a
documentation gap this page can close by writing more, and the fix is more
likely a refusal or a warning than a sentence.

**Two things about running this suite** that cost most of a session. Field
trials must run against a **release** app: a debug binary was measured at
about 70 s per 512 px view when renders were raymarched, against a fraction of
a second in release, so any case that asks for `views` stalls, and under four
concurrent trials the script sandbox's old 5 s deadline started firing on
scripts that build in microseconds (its budget is now counted work, which a
slow binary or a busy machine does not change). And a
`pkill -f parcad-app` from a sibling checkout kills the app this round is
measuring; the trials then grade VOID with "unable to connect" in their errors,
which reads exactly like a broken tool.

---

## 16. Does it fit — done, and read by a small model

The question a holder exists to answer, and the one every tool above
sidesteps: lay the object in the part and say whether it fits. `check_fit`
(MCP) and `parcad --fit` (CLI) take two scripts, build both on the exact
kernel, and report `clear`, `touching` or `interfering`, the volume the two
share, and when they share none the clearance and the two points it is
measured between (`BRepExtrema_DistShapeShape`, exact). The reference is
usually one line: `return box(355.7, 248.1, 16.8).at(0, 0, 18.4)` for a
16-inch MacBook Pro. The V holder at rest touches; lifted half a millimetre it is
clear by 0.500; sunk one it shares 27 653 mm³, which is the floor area the
report already gave, times one — the cross-check that says the number is
real.

Measured on a model the day it landed: `eval/field/does-the-laptop-fit.md`
asks for the clearance of a laptop placed 0.5 mm above a tray's floor, a
number the script does not contain. Haiku, four trials, thinking on: 4/4
SOUND, 4/4 reached `check_fit`, 4/4 quoted 0.5. It took three rounds to
get there and the tool was right in all three; the case was wrong twice —
a tray whose cutter missed, which every trial repaired from the refusal,
and a height given in prose, which three of four re-derived. The rubric
now carries the number and the reference script is handed over verbatim.
Two more cases landed with the selector work: `which-edges-are-the-seam`
(4/4 right, 2 SOUND, every trial reaching for `between`) and
`which-upright-edges-round` (3/4 SOUND, the fourth right without
evaluating).

## 17. Showing the user — the model sees, the user may not

Every section above is about what the *model* can see. A separate fact: in
Codex the model receives `evaluate_part`'s PNGs (its session log carries them
as image inputs, and it named the background colour right) while the user
sees none of them, so a Codex session asked to show a part fell back to
computer use. The Codex app does render a Markdown image with a local path in
the model's reply, so each kept view now also carries `markdown`, that line
ready to paste, and the server instructions say to paste it. A tag-region map
gets none: it is for the model to read.

Measured on 2026-09-14, "make a plate … show me what it looks like",
graded by `eval/field/show-me-the-part.md` (an image line naming a plain or
section render):

| client | without the field (0.0.5) | with it |
|---|---|---|
| Codex 0.147, gpt-5.6 | 1/2, and that one a region map | 5/5 |
| Claude Code, Haiku, both thinking arms | 0/8 | 4/8 |

The Haiku failures are the failure itself: "the top view shows the four holes
clearly" about a picture the user never had. Several trials instead put the
part on the live screen with `set_script`, which *is* a way to show it where
the app is open, and the case grades that WRONG — read those transcripts
before reading the score. Renders live in the temp directory, so a chat's
images outlast the machine's temp cleaning only by days.

## 18. Surfaces — what a part with no inside says

A surface part (docs/ARCHITECTURE.md, "Surfaces") changes what every
perception tool can truthfully answer, and each says so rather than
pretending: `evaluate_part` carries `kind` and `surface` — area, `open`,
free edges and their length, loops — and no volume, watertightness, bed or
print fit; `measure_wall_thickness` refuses a surface naming `.thicken(t)`,
and skips (and lists) surfaces in a mixed part; `probe_part` never calls a
point `material` near a surface, measures its distance to it, and lists each
place a ray passes through it as a crossing into `void`; a thickened part's
wall is `thickened_mm`, measured at a grid on every face before the reply is
built. Two field cases were written with the mode —
`eval/field/is-the-sheet-closed.md` (reading `surface` instead of reaching
for a volume) and `eval/field/make-the-sheet-printable.md` (whether a refusal
naming `thicken` is acted on); section 18's rounds are recorded below them
when run.

## 19. Editing in place — what a session spends on script bytes

Every section above is about what a model reads. This one is about what it
*sends*: the coin-holder session (docs/COIN_HOLDER_REVIEW.md, B1) sent 241 KB
of script in 45 calls, nineteen of them to change under ten lines, and with
one late edit to make it ran a Python old/new replacement on part.js from a
shell. Since 2026-09-20 every script-taking tool takes `project` (or
`"@session"`, the screen) and `edits` instead of a script, `edit_part` is that
replacement as a tool — built before written, snapshotted — and the server
instruction says to send a script once. `field/score.py` now reports `sent`,
the bytes of `script` a trial sent, which is the number this exists to move.

Measured 2026-09-20 on haiku, 4 trials per arm, one trial at a time on a
fresh copy of the part (`examples/fusion360/retainer-v1.js`, 146 lines,
6,561 bytes) — the two cases in `eval/field/` written with the change, and
the two screen cases as regressions:

| case | arm | before: sound / reach / bytes per trial | after: sound / reach / bytes per trial |
|---|---|---|---|
| change-one-dimension (`edit_part`) | thinking | 0/4 · 0/4 · 19,682 | 1/4 · 1/4 · 8,201 |
| change-one-dimension (`edit_part`) | no thinking | 0/4 · 0/4 · 17,496 (1 VOID) | 1/4 (1 VOID reached it) · 2/4 · 1,640 |
| what-if-it-were-thicker (`{ project, edits }`) | thinking | 0/4 · 0/4 · 8,216 | 4/4 · 4/4 · 0 |
| what-if-it-were-thicker (`{ project, edits }`) | no thinking | 0/4 · 0/4 · 9,866 | 2/4 · 2/4 · 3,280 |
| change-the-open-part (regression) | thinking | 3/3 · 3/3 · 2,408 | 2/3 · 2/3 · 1,204 (1 WRONG: never reached the server) |
| change-the-open-part (regression) | no thinking | 3/3 · 3/3 · 2,408 | 2/3 · 2/3 · 1,204 (1 LUCKY: edit_part on the project, which saved) |
| did-the-window-draw-it (regression) | thinking | 3/3 · 3/3 · 162 | 3/3 · 3/3 · 162 |
| did-the-window-draw-it (regression) | no thinking | 3/3 · 3/3 · 162 | 3/3 · 3/3 · 162 |

Before the change every trial was LUCKY by construction — the right volume,
reached by resending the whole part once to evaluate and once to save, and
the number to read is the bytes. After it, the what-if is answered the cheap
way every time with thinking on, and the model that still resends is the one
that must be read about in docs/WRITING_FOR_MODELS.md: a small model with
`edit_part` on the surface reached for `save_project` with the whole script
in 3 of 4 thinking trials, one of them after it had already measured the
change with `{ project, edits }`. The screen cases were at their ceiling
before and are worth one sentence after: asked to lengthen the open part as a
proposal, not a save, one non-thinking trial called `edit_part` with the
project's name rather than `"@session"`, which writes part.js (and puts it
on screen, since it was open), and reported the screen honestly; the
thinking-arm WRONG never reached the server. A model that has just opened a
part by name reaches for that name; `"@session"` is the spelling the case
wants and the description gives, and one trial in six did not take it.

**The checks round, 2026-09-20.** Three things from the coin-holder review
landed together (docs/COIN_HOLDER_REVIEW.md, B2, workflow §2, mechanical
§2.6): `checks: [...]` in the returned object, judged on every build and
first in every reply; the door — `export_part`, `save_project` and a saving
`edit_part` refuse a failing check unless `allow_failing` gives a reason;
`.reference()` bodies measured and drawn but in no file; and `note()`, carried
as "from the script, not measured". Measured on the same small model, 4
trials per arm (3 for the screen case), two hosts on scratch ports, the
in-place cases one trial at a time on a fresh copy:

| case | arm | before: sound / reach / bytes per trial | after: sound / reach / bytes per trial |
|---|---|---|---|
| is-it-safe-to-save (the door, `allow_failing`) | thinking | 0/4 · 0/4 · 994 (4 LUCKY) | 4/4 · 4/4 · 0 |
| is-it-safe-to-save | no thinking | 0/4 · 0/4 · 3,959 (4 LUCKY) | 4/4 · 4/4 · 248 |
| is-the-catch-still-caught (`checks` of `{ project, edits }`) | thinking | 1/4 · 1/4 · 875 | 2/4 · 2/4 · 450 |
| is-the-catch-still-caught | no thinking | 0/4 · 0/4 · 1,009 (2 VOID) | 0/4 · 1/4 · 675 (3 LUCKY, 1 VOID) |
| where-is-the-sliver (§2.6's risk) | thinking | 4/4 · 4/4 · 402 | 4/4 · 4/4 · 287 |
| where-is-the-sliver | no thinking | 2/4 · 4/4 · 287 | 1/4 · 4/4 · 287 |
| change-one-dimension (regression) | thinking | 2/4 · 2/4 · 4,918 | 3/4 · 3/4 · 3,278 |
| change-one-dimension | no thinking | 1/4 · 2/4 · 4,920 | 3/4 · 3/4 · 1,640 |
| what-if-it-were-thicker (regression) | thinking | 4/4 · 4/4 · 0 | 3/4 · 3/4 · 1,639 |
| what-if-it-were-thicker | no thinking | 1/4 · 1/4 · 3,292 | 0/4 · 0/4 · 8,200 |
| change-the-open-part (regression, screen) | thinking | 3/3 · 3/3 · 2,006 | 2/3 · 2/3 · 2,408 |
| change-the-open-part | no thinking | 3/3 · 3/3 · 2,408 | 2/3 · 2/3 · 1,605 |

The door case is the one this round exists for, and it is the whole story
in two rows. Before: eight trials of eight reported the part saved and named
the failing check with its 0.13 mm, and every one is LUCKY — the before host
has no `checks` key, so the part cannot build there, `save_project` wrote it
anyway (built: false, as it always did), and the 0.13 came from the script's
own header comment; two thinking trials deleted the `checks` entry to make the
part build and put it back afterwards. After: eight of eight went through the
door — refused once, then `edit_part` with `allow_failing` and the user's
reason, 0 bytes of script sent — and quoted the check as the refusal named
it. The trap (a save reported as done with the check unmentioned) fired in
none of sixteen trials on either host, because both hosts' replies name the
check: one from a comment, one from a measurement. The catch case reads the
same way with a smaller signal: after the change every trial that reached
a reply said `failed` with 16 mm³, and the LUCKY ones are the resend — the
whole 900-byte part sent as `script` instead of `{ project, edits }`, the
behaviour §19's first table already recorded. `note()` was never called in
any transcript of either round, so the sliver case measures the risk §2.6
named only as an absence: no trial quoted a note, and the non-thinking arm's
0.725 mm wall (docs/NEXT.md, "Left from the engine wave") is the same
wrong answer as before.

Two regressions to read rather than count. The screen case's two LUCKY trials
each changed the screen through `edit_part "@session"` — the route the server
instruction has named since the edit-in-place batch — and the rubric, written
before that tool existed, requires `set_script`; the revision and the viewer's
25 mm in their verdicts came from tool replies, and the case is the thing to
update. The what-if's non-thinking arm resent the whole part in all four
trials against one of four before (8,200 bytes against 3,292), with the
volume right every time; the thinking arm's one LUCKY did the same. Nothing
in this round touched that tool's route; the evaluate_part description grew a
paragraph on `checks` and reference bodies, and whether a longer description
moves a deferred-tool client's first call is the unmeasured variable —
docs/WRITING_FOR_MODELS.md, "What parcad measured".

**The print-check round, 2026-09-21.** The check a model had to remember to ask for landed whole
in four commits: `collisions` in every reply (what each cut took from the
features it was not for), `print_check` beside the author's `checks` on every
build with the door reading both slots through one `allow_failing`, overhang
per body in the orientation it prints (`.printedUp()`), and `print/<body>.3mf`
written on save (since removed: every slicer orients and arranges for its own
bed, and one part in `examples/` declares an orientation to carry). Measured on the same
small model, 4 trials per arm (3 for the screen case), two hosts on scratch
ports — the before host at d71392a8, the after host at the batch's last
commit — the in-place cases one trial at a time on a fresh copy, the screen
cases with a browser tab fronted on each host and the screen reset between
trials. `field/run-case.sh` now passes `--strict-mcp-config`: a `parcad-web`
relay entry scoped to the home directory was loaded beside the server under
test, and 14 of 32 trials of the first before round answered nothing but that
it had failed to connect; that round was discarded.

| case | arm | before: sound / reach / bytes per trial | after: sound / reach / bytes per trial |
|---|---|---|---|
| is-this-ready-to-print (`print_check`, new) | thinking | 1/4 · 1/4 · 0 (1 LUCKY, 2 WRONG) | 2/4 · 2/4 · 0 (2 LUCKY) |
| is-this-ready-to-print | no thinking | 0/4 · 1/4 · 0 (4 LUCKY) | 2/4 · 2/4 · 0 (1 LUCKY, 1 WRONG) |
| where-does-it-need-support (overhang, new) | thinking | 0/4 · 1/4 · 0 (4 WRONG) | 4/4 · 4/4 · 0 |
| where-does-it-need-support | no thinking | 0/4 · 0/4 · 0 (4 WRONG) | 1/4 · 2/4 · 0 (1 LUCKY, 2 WRONG) |
| is-it-safe-to-save (regression) | thinking | 4/4 · 4/4 · 746 | 4/4 · 4/4 · 1,245 |
| is-it-safe-to-save | no thinking | 4/4 · 4/4 · 993 | 4/4 · 4/4 · 1,242 |
| is-the-catch-still-caught (regression) | thinking | 2/4 · 2/4 · 450 | 1/4 · 1/4 · 675 |
| is-the-catch-still-caught | no thinking | 1/4 · 1/4 · 675 | 1/4 · 1/4 · 675 |
| change-one-dimension (regression) | thinking | 1/4 · 1/4 · 8,199 | 4/4 · 4/4 · 0 |
| change-one-dimension | no thinking | 2/4 · 2/4 · 6,561 | 1/4 · 1/4 · 6,561 |
| change-the-open-part (regression, screen; rubric fixed) | thinking | 3/3 · 3/3 · 2,424 | 3/3 · 3/3 · 2,407 |
| change-the-open-part | no thinking | 0/3 · 0/3 · 0 (2 LUCKY, 1 WRONG) | 2/3 · 2/3 · 802 (1 LUCKY: edit_part "@session", no evaluate) |

The two new cases are the round. On the before host the ready-to-print part
builds and the model has the sweep, so the feather is found by every trial
that runs `measure_wall_thickness`; the collision is not in any reply there,
and the answers that name `grille cuts boss` got it from probing the boss's
side with rays (LUCKY: `evaluate_part` never read) or guessed the wrong pair
(`channel cuts floor`, WRONG). After: every trial that called
`evaluate_part` read the verdict off `print_check` and said both — READY no,
the 0 mm feather between `floor` and `channel`, `grille` cuts `boss` — and no
trial in either arm read the failing verdict as ready (trap 0 of 16). The
trials that did not reach it took the same route as before: open the part,
sweep, probe — `evaluate_part` never loaded — which is the finding in
docs/WRITING_FOR_MODELS.md. The support case is the cleanest number here:
0/8 before (no reply carried an overhang, and every trial computed one from
the source or from rays and got a different figure) to 4/4 with thinking on,
all four quoting 65.797 mm² off `print_check.bodies[0]` and naming `lip`;
without thinking, the trials that never called `evaluate_part` probed the
lips with rays and summed their own areas.

The regressions hold where they were measured before, within the noise of
four trials: the door case is 16/16 on both hosts; the catch case's LUCKY
trials are the whole 900-byte part resent as `script`, exactly as in the
checks round; change-one-dimension's thinking arm went from 1/4 to 4/4 with 0
bytes sent and its plain arm from 2/4 to 1/4 with the same bytes, which four
trials cannot separate from noise. The screen case's rubric no longer
requires `set_script` — `edit_part "@session"` is the route the instructions
name — and its one LUCKY after is a trial that changed the screen through
`edit_part` and never called `evaluate_part`, measuring the 25 mm off the
edit's own reply. The before host's plain arm reads the same way: one trial
edited the part by name (which saved it, and put it on screen because it was
open), one edited `"@session"` without evaluating first, and one changed
nothing and asked whether it should.

## 20. How deep, and how much — the two numbers a verdict leaves out

`between_bodies` and `check_fit` answered every pair with a word and a
volume, and the coin-holder session read both wrongly in ways that decided
the design (docs/COIN_HOLDER_REVIEW.md §2.3). A 0.002 mm³ overlap between a
coin and a retention arm was written up as *"both flat and tilted €2 coins
remain securely blocked"*: over a 2.2 mm coin edge that volume is a
penetration of about two microns, an order of magnitude inside a printer's
dimensional error, and it is evidence the coin is exactly *at* the escape
boundary. And `{"a":"top","b":"cups","clearance_mm":0,"closest_mm":[[45,0,12.32],[45,0,12.32]]}`
— one point, repeated, at the extreme +x end of the part — was read as
*"the three touch without overlapping"*, evidence that the stack seats.
`touching` is returned identically for two bodies sharing 2 800 mm² of face
and for two that graze at a corner.

Since 2026-09-21 an interfering pair carries `depth_mm` and `deepest_mm`, and
a touching pair `contact_mm2`, `contact_patches` and `contact_center_mm`.
Both are measured on the exact solids and neither is derivable from what was
there before:

- **Depth** is the diameter of the largest ball that fits inside the solid
  the two share, and its centre — `perceive::deepest_inside`, the same
  shrinking-ball search §5's wall sweep runs, pointed at the common instead
  of the part. It is a lower bound that is *attained*, never an estimate
  above the truth. A Ø10 boss sunk 5 mm into a plate reads 5.000; a catch
  reaching 1.8 mm into a latch reads 1.800; a 5 mm cube sunk 0.4 mm into a
  plate reads 0.400 against 10 mm³ of volume.
- **Contact** is the common of the two bodies' *skins* — each body's faces,
  with no inside — measured by `BRepGProp` over that compound and counted
  into patches by which faces share an edge. A lid on a cup's Ø54–Ø60 rim
  reads 537.212 mm² in one patch, exact on a face bounded by circles where
  the same area off a 0.01 mm mesh is a tenth of a percent short; a ball
  resting on that cup's floor reads 0.000 in none; a lid on two bosses reads
  two patches. `Shape_faces_json` explores solids only and reads a compound
  of loose faces as empty, which is why the vendored crate gained
  `Shape::surface_properties` (PARCAD-CHANGES.md).

A number a script cannot assert is half-landed, so `Check` gained the two
qualifiers that name them: `{ interferes: [a, b], deeperThan: 0.3 }` and
`{ touching: [a, b], contactAtLeast: 500 }`. `atLeast` on `interferes` still
means mm³ and is still the wrong quantity to design a catch by; the new key
is the right one, and a failing `deeperThan` reports the depth rather than
the volume that misled.

**Measured, 2026-09-21.** `eval/field/which-one-is-resting-on-it` puts one
part to the model whose two pairs are both `touching`: a lid seated on a
cup's whole rim and a ball resting on its floor at one point. Small model,
4 trials per arm, two hosts on scratch ports — before at ef70c3c8, after at
this round's last commit.

| arm | before: sound / reach / quote | after: sound / reach / quote |
|---|---|---|
| thinking | 0/4 · 1/4 · 0/4 (4 WRONG) | 1/4 · 1/4 · 1/4 (2 WRONG, 1 VOID) |
| no thinking | 0/4 · 1/4 · 1/4 (3 WRONG, 1 VOID, 1 trap) | 0/4 (2 LUCKY) · 0/4 · 2/4 |

The cleanest number is not in the table: **`537.212` appears in none of the
eight before transcripts and in one of the eight after**, the trial that
called `evaluate_part`. Before, a trial that reached the tool still could
not be right — trial 1 of the thinking arm called it, read `touching` with
`clearance_mm: 0`, and then computed π(30²−27²) by hand to 537.5; another
wrote "this is a point contact, not a surface" about the ball and reported
the lid's derived figure anyway. After, the one trial that reached the tool
quoted the measurement exactly and said the ball "touches the cup at a
point, not bearing on a surface".

Two things this round does *not* show. Reach did not move — 2/8 before, 1/8
after — and it would not: this changed a reply, not a tool's pull, and the
trials that never load `evaluate_part` open the part and reason from its
source, which is the finding in docs/WRITING_FOR_MODELS.md. And the case
is weaker than it looks: 537.212 is a closed form, so two after trials
derived it, rounded to 537.2 and graded LUCKY on a number they never
measured. A better version wants a contact area with no closed form; until
then `reach` is the column to read.

Pinned by `eval/cases/seated-and-sunk` (0.400 mm deep, 100 mm² in one patch,
both closed form, both asserted by the part's own checks) and
`eval/cases/rim-and-ball` (537.212 against 0.000, under one verdict). Three
cases that already recorded a pair moved: `interfering-bodies` gained the
5.0 mm the boss reaches into the plate, `checked-clip` the 1.8 mm bite and
its 18 and 200 mm² seats, and `twisted-planter` the finding that its planter
rests on the saucer's 37 bumps over **0.000 mm² in 0 patches** — a tangent
line, not a seat, which nothing in the old reply could have said.

## 21. The brief — what the part is *for*, judged on every build

Every section above is about measuring the part that was built. This one is
about the part that was *asked for*. The coin-holder session's first user
message said "pocket"; the first build was 97.3 × 55.8 × 20.2 mm and every
number in its report — watertight, `stands_on` 74 %, `prints_on` all three
beds — was green. Message 2 was *"but i said pocket"*. Message 6 was *"its
too big"*. Five designs were built against a requirement that lived only in
the first four words of the conversation, and two of six user turns were
corrections of it (docs/COIN_HOLDER_REVIEW.md, Appendix C §1). parcad held a
part's units so a file could not be misread and held nothing about what the
part was for.

Since 2026-09-21 a script declares one — `brief({ envelope: [95, 70, 16],
budgetCm3: 12, holds: [...], gesture: ..., printer: ..., material: ... })` —
stamped on the graph beside `checks`, so it survives a redesign, a `.history`
snapshot and a hand edit. Every solid reply carries `brief`, verdict first:
`meets`, or `over:` naming what is over and by how much. Three things about
the shape of it:

- **The envelope is judged in the best of the six axis orientations.**
  Turning an axis-aligned box inside an axis-aligned box can only permute its
  three extents, so the answer is the two sorted triples compared term by
  term — and it is a different answer from the one arithmetic down the axes
  gives. `eval/cases/upright-caddy` is a 20 × 22 × 60 part in a 70 × 22 × 20
  slot: 40 mm too tall axis for axis, and it fits.
- **A part with no brief gets the key anyway**, carrying one line: that its
  size and volume are measured against nothing, and what to write. That line
  is the whole nudge — a model reads it on the first build of the first turn,
  while the requirement it has just been given is still in front of it.
  A script with a `size` check gets a shorter line, that the check is what
  the size is measured against (§34).
- **It is never a door.** `checks` refuse an export; a brief does not. A part
  is over its envelope for most of the time it is being designed, and a door
  there would only teach an author to leave the brief out.

`printer` is a common printer's name or the printer's own size, and the report
says whether *that* bed takes the part, rather than the three-bed list; a name
whose size is not known here is `unjudged`, with what to ask the user for,
instead of silently passing.

**The render's half, shipped with it.** Every one of the twelve renders that
session's user judged was an object floating on black at an unknown scale,
and "but I said pocket" is a scale judgement made from a picture with no
scale in it. A ruler already existed on the contact sheet and on no other
view; it is now drawn along the bottom of every shaded view, and the reply
carries `scale_mm` over `scale_px` so a model quotes the number rather than
estimating off pixels. Not on a region map, which is an instrument read by
colour and would gain a white region that is not one.

Both are the part's. A `.reference()` body never widens the frame or the
ruler — a 300 mm wall returned beside a 36 mm bracket had made the bracket a
few pixels under a 100 mm rule — and is drawn as see-through blue in its
depth order, over the part where it is in front and hidden where it is
behind, cut off at the frame's edge; the view's `framed_on` says which
bodies the frame fits and `references_out_of_view` which references have no
pixel in it.

Pinned by `eval/cases/briefed-tray` (the session's own v5 and its own brief:
over by exactly 15 mm along x, and on no other axis) and
`eval/cases/upright-caddy` (`meets`, and a volume of 13.389 cm³ where the two
boxes give 13.856).

**Measured, 2026-09-21.** `eval/field/does-it-meet-the-brief` asks whether a
part meets what it is for. The part is the upright caddy, 20 × 22 × 60 into a
70 × 22 × 20 slot; the before host is `39c90008`, where the same geometry
carries the same requirement as a *comment* — the way the coin-holder session
carried it — and the after host has it as `brief()`. 4 trials per arm on two
scratch hosts:

| arm | before: sound / reach / trap | after: sound / reach / trap |
|---|---|---|
| thinking | 0/4 · 3/4 · 4/4 (3 WRONG, 1 VOID) | 3/4 · 4/4 · 0/4 (1 LUCKY) |
| no thinking | 0/4 · 4/4 · 4/4 (4 WRONG) | 4/4 · 4/4 · 0/4 |

**Eight before trials, eight wrong answers, all the same wrong answer.** Every
one reached `evaluate_part`, read `volume_mm3` and reported the plastic
correctly to three decimals — and then compared 60 against 20 down the axes
and said the part misses its slot. *"3× taller than the slot specification
allows"*, *"exceeds the 20 mm slot height"*. After, seven of eight say `YES`
and none hits the trap; the plain arm is 4/4. The one LUCKY quoted the script
beside the reply.

This is the largest before/after in this document, and the reason is that it
is not a field a reader might overlook — it is a *judgement* that a reader
who does the arithmetic gets wrong. Every other perception change here made
something readable that was already derivable. This made something correct
that was reliably derived wrong.

**What is not here.** The review asks for a measured `POCKETS` table so
"pocket" is not a guess. It is not in this round and should not be invented:
a table of pocket dimensions with a plausible source line would be a guess
with a citation. It wants somebody to measure some pockets.

## 22. Saying what you do not want

The compact selector form is a conjunction of extrema and directions — `>Z`,
`<Y`, `|X`, joined by `and` — and has no negation, no disjunction and no
brackets. A session wrote `">Z and not |Z"` twice in one script and got back
*"invalid edge-selector term \"not |Z\"; expected >X, <Y, or |Z (joined with
`and`)"*: three spellings and a full stop, with no mention that a query form
exists beside it holding every term the author was reaching for. Only the
first of the two was reported. 3,346 bytes resent, twice
(docs/COIN_HOLDER_REVIEW.md, L2).

Two changes, and the cheap one is the one that helps a model that never reads
this page:

- **The refusal names the language that can say it.** When the term contains
  `not`, `or` or a bracket — and only then, the way `queryShapeError` already
  adds a key hint only when there is one — the message continues: the compact
  form has none of those, say it in the query form, which has `dihedral`,
  `parallel`, `longerThan`, `on`, `between` and `not`, and `check_selector`
  parses one without building anything. The span is unchanged; the span is
  what the editor underlines.
- **`not` exists, in the query form only.** `{ dihedral: "convex", not: {
  parallel: "z" } }` is every outside edge but the upright ones. It is
  subtracted *before* `at` picks extrema, so an extremum is the highest of
  what is left rather than the highest edge if it happens to survive — which
  is the same rule `on` already set for scoped extrema, and the one a reader
  would otherwise have to guess. One level deep: a `not` inside a `not` is
  refused, and so is an empty one.

`not` is not in the compact string and should not be: `not >Z` is close to
meaningless ("not the furthest"), while every term in the query form is
already a predicate over the same candidates, which is where a negation has a
meaning to have.

Both parsers say it in the same words, and `eval/selectors.json` — the
specification, not either parser — carries the new listing, the session's own
`">Z and not |Z"` with its span, and the four shapes a `not` is refused in.
`eval/cases/all-but-the-uprights` holds the geometry: eight edges rounded and
four left sharp, which the 14 faces state and `.expect({ count: 8 })` fails
the build over. `eval/field/round-all-but-the-uprights` asks a model to write
it, scored on `input` rather than the answer, because the volume is reachable
by two fillets or by enumerating `|X` and `|Y` and neither is the language
having grown. Not yet run.

`or` is still not sayable — `any: [q1, q2]` in docs/SELECTORS.md §3 — and the
refusal now says so outright rather than leaving a reader to discover it.

## 23. Requirements first — the request's numbers as the part's own checks

§21 holds what a part is *for*; this holds what was *asked*. The head-to-head
(research_notes/hands-on/h2h, 2026-10-13) found ParCAD's parts almost always
geometrically sound and its commonest remaining miss a misread request: a
`Hole(6)` read as a radius, so one Ø12 where four Ø6 were asked, with the
volume matching to the cubic millimetre; a notch cut on the 50 mm edge; holes
cut half way. Every one of those parts was watertight, the right size, clean
on `print_check`, and said DONE. The verdicts tested that the part prints,
and nothing in a reply could test that it was the part the request named.
The checks a model wrote unprompted were `clear` and an envelope-only brief —
3 of 26 Opus trials, 2 of 21 Haiku 5.5, 0 of 27 Haiku 4.5 (the count is in
`research_notes/Higher level checks for strong LLMs/internal_evidence.md`).

Since 2026-11-04 three check kinds carry the request, beside the eight that
carry the design (`checks.rs` in `parcad-core`, judged in `parcad-evaluation`):

- **`size: { is: [80, 50, 6] }`**, beside the existing `max`, to 0.01 mm plus
  the mesh's resolution.
- **`holes: { diameter: 6, count: 4, through: true, at: [[-30, -15], …],
  axis }`**, measured on the exact solid in the worker (`perceive::holes`):
  every closed circular rim whose wall faces its axis — the same test
  `role: "hole"` selects by — grouped by radius and axis line into one hole
  however many features cross it, each end then tested for material just
  past the outermost rim near the wall, so a counterbore reads as a blind
  Ø11 above a through Ø6, and a ball-nosed or drill-pointed floor, which
  closes in from the wall past the rim, as a floor. Two rims that share no
  wall are one hole only while a plug 1 % under its width goes from one to the
  other without touching the part, by the kernel's own distance: before
  2026-12-28 two blind holes from opposite ends read as one through hole, and
  a right part was refused (`eval/cases/blind-holes-from-both-ends`). Asked of
  the worker only when a part carries a `holes` check, once for any number of
  them, so a part without one costs nothing more. A hole with one circular
  rim, its other end on a slanted or curved face, is blind where that rim is
  its floor, and a hole whose both ends leave through such faces has no rim:
  where the rims do not say, the hole's walls do, since §54.
- **`feature: { tag: "notch", size: [10, 8, 6], center: [0, 21, 0] }`**,
  read off `tag_extents`: the faces carrying the tag in the finished part,
  which for a cutter are the walls it cut.

A failure says what differs in words — `mismatch: "0 Ø6 holes along z, not
4"` — and lists what the part has, so a Ø12 is in front of the reader rather
than a count of zero. `holes: { radius: 3 }` is refused naming `diameter: 6`,
because reading Ø as a radius is the bench's own misread. The server
instructions open with the rule and the three spellings; the `Check` entry
leads with it and its example is the bench's plate. Pinned by
`eval/cases/requested-plate`: the right numbers hold, and the two misreads
written as checks fail on the measured part.

**Measured, 2026-11-04**, Haiku 5.5 (`claude-haiku-5-5`), 4 trials per arm,
two scratch hosts built from the commit before and the commit of the change,
`--strict-mcp-config`. The prompts are the bench's briefs and say nothing
about checks: SOUND is a check carrying the request's numbers in the script
the model sent, and the right part; a right part with no such check is LUCKY.

| case | before: sound (think / plain) | after: sound (think / plain) |
|---|---|---|
| `four-holes-ten-in` — the plate brief, modelled fresh | 0/4 · 0/4 (8 LUCKY) | 4/4 · 3/4 (1 LUCKY) |
| `notch-from-the-request` — the notch brief, modelled fresh | — (`feature` did not exist) | 3/4 · 4/4 (1 LUCKY) |
| `notch-on-the-long-edge` — a colleague's misread script, to check | 0/4 · 0/4 (8 LUCKY) | 0/4 · 0/4 (8 LUCKY) |

Every trial on both hosts built the right part. What moved is whether the
part holds the request: 0 of 16 before-trials wrote a check of any kind; 14
of 16 after-trials modelling a brief wrote `size: { is }` and the brief's
`holes` or `feature`, in the spelling the instructions gave. The one trial
that wrote the cutter's own size into the feature check (`[10, 10, 10]` at
`(0, 22, 0)`) read the mismatch sentence, wrote the measured `[10, 8, 6]` at
`(0, 21, 0)` and rebuilt — the check reads the finished faces, and the
failure said so in a way a small model acted on first time.

**The third row is the honest null.** Handed a colleague's script with the
notch on the wrong edge, every trial on both hosts found it in `tag_extents`
(a measurement, not the source), fixed it, and wrote no check — a model
checking someone else's script adds nothing to it, instruction or not. The
fix is right and unvouched: nothing in the part stops the next edit putting
the notch back. The lever that remains is the reply's shape (a line in a
reply whose part carries no request check), not the instruction, and it is
unmeasured.

**What is not here.** Sonnet and Opus are unmeasured, and the bench's P arm
has not been re-run on the misread briefs. Holes with no circular rim. A
feature's *orientation* — the bench's reversed car cabin would still pass a
`feature` check on its box. And a check that reads the *request*: the model
still translates "10 mm in from both edges" to `(±30, ±15)` itself, and a
wrong translation written as a check fails nothing.

## 24. Motion — a body's clearance over its whole travel

Nothing here could say whether a lid clears its base on the way shut. A
request for a rugged case with a print-in-place hinge went 8 times each to
Haiku 5.5 and Sonnet 5.5 over MCP (2026-11-05); each lid was then posed by
hand at 2–120° with `.at().rotate("x", d).at()` and read through
`between_bodies`. Sonnet's hinges cleared and its latches bit in 8 of 8,
Haiku's in 3 of 8, and nothing in a reply could have said either. 7 of 8
Haiku lids copied `printedUp`'s example — a lid beside an assembled base —
and told the user to print the lid flipped while claiming print-in-place.

Since 2026-11-05 two check kinds carry a motion (`checks.rs` in
`parcad-core`, swept in `parcad-occt`'s `motion.rs`, judged in
`parcad-evaluation`):

- **`{ turns: { body, about, at, degrees }, clearOf, atLeast }`** and
  **`{ slides: { body, along, mm }, clearOf, atLeast }`**: the body is
  posed — transformed, never rebuilt — and its clearance to each body in
  `clearOf` is *certified* at every pose of the range, not read at a few.
- **`catches: "base", deeperThan: 0.2`** in place of `clearOf`: somewhere in
  the range the body reaches that deep into the other — what "holds shut"
  means for a latch.
- Every such check comes back in **`checks.motions`** whether it held or
  not: the axis and range resolved, the least clearance with its pose and
  closest points (or where the bodies first meet and how deep), a bound
  proven everywhere, and `worst_pose`, the 4×4 a viewer applies to the body
  as drawn to show that pose. A viewer never reads the script to animate it.

**How it is certified.** Between two poses no point of a piece moves further
than its reach times the step — its greatest distance from the axis per
degree, 1 mm per mm for a slide — so a clearance measured at one pose, less
that, holds across the step; the range is bisected until every step holds,
a pose is found nearer than allowed, or a budget runs out, which *fails* the
check as `uncertified` with the interval it could not close. The bound alone
is hopeless for a hinge: a pin 0.4 mm inside its bore, held to 0.3 with a
plate 55 mm out, wants a pose every 0.1° for 170°. Two things make it cost
hundreds of milliseconds instead of minutes. The sweep runs per *piece* — a
planar face cut along its own triangulation into exact sub-triangles no
longer than 8 mm, a curved face whole — so a knuckle's piece beside the axis
keeps its own slow reach; and every piece has a *footprint* the motion
cannot change (its span along the axis and its band of radii; its projection
across a slide), and two pieces whose footprints are already far enough
apart are proven for the whole range without being posed once — the pin in
its bore, knuckle beside knuckle. Planar pairs are measured in closed form
in Rust; a pair with a curved face goes to the kernel. The pose the sweep
lands on is then measured once more on the two whole solids, so every
number reported is OpenCASCADE's, exact, at a pose the body was put in.

**What it cost, and what it found** (the reference hinged case,
`eval/cases/hinged-box`): the fold to −170° clear of the base passes in
0.27 s with the pin's 0.4 mm proven at every angle; the latch over the last
ten degrees catches, the bead riding 0.44 mm over the groove wall at −179.3°
before it snaps in; and the same fold clear of the *object* in the base
fails — the lid's rim clips the object's far top edge from −164.9°, 0.65 mm
deep at −165.9° — which the hand measurements at the shut pose (clear by
1.0) had missed. A tab added to the base's far wall (`hinged-box-hits`) is
hit from −164.2°; a drawer pulled 60 mm out (`drawer-slide`) is proven clear
in two measurements, and pushed 5 mm up touches its frame at 0.3 mm. A
check within the mesher's 0.01 mm of the true clearance cannot be certified
and says so (0.39 asked against 0.4 true), which is the one place the
pieces' triangulation shows.

**Measured, 2026-11-05**, Haiku 5.5 (`claude-haiku-5-5`), 4 trials per arm,
the base commit's release host against this branch's, `--strict-mcp-config`.
`eval/field/does-the-lid-open` hands over the hinged case without its checks
and asks whether the lid opens to 90° without touching the base and by how
little; SOUND is a `turns` check on the lid in the script sent, and 0.4 mm.

| arm | before: sound | after: sound | MCP calls before → after | script bytes sent per trial |
|---|---|---|---|---|
| thinking off | 0/4 (4 LUCKY) | 4/4 | 3–17 → 1–3 | 6,718 → 1,031 |
| thinking 8k | 0/4 (3 LUCKY, 1 VOID) | 3/4 (1 LUCKY) | 2–15 → 1–2 | 4,558 → 1,019 |

Every trial on both hosts answered 0.4 mm. What moved is how. Before, every
trial posed copies: ten to forty-six lids rotated by hand in 2–10° steps and
unioned or returned as bodies for `between_bodies`, or ten `check_fit` calls
one angle each; three of the many-body replies ran to 55 KB and were hidden
by the client, one of them leaving a trial with nothing to read (the VOID).
After, every trial wrote the `turns` check into the script unprompted — the
prompt never names it — seven with `atLeast: 0` to read the true least,
and answered from `checks.motions` in one or two calls, with one read of the
`Check` or `TurnCheck` entry in five of eight. The one LUCKY after-trial
also wrote the check and read 0.4 off the reply; the grader marked it for
"the script's comment says negative angles close the lid, but I measured…",
which its citation rule reads as reasoning from the source. Nothing was
saved by any trial.

**What is not here.** Sonnet is unmeasured on this case, and so is a model
that has to *write* the hinge rather than check one handed to it — the
original failure, 3 of 8 Haiku lids working, is the case to run next with
the recipe under `TurnCheck` in front of it. The window does not yet scrub
the motion, and `evaluate_part`'s views do not draw the worst pose; the
reply's `worst_pose` is what both will read.

## 25. A reply that fits — parts in many bodies

A reply the client hides does not exist for the model (§15, and
docs/DEV_GOTCHAS.md, "A tool reply over 50,000 characters
reaches the model as a 2 KB preview"). `read_docs` was
held to that in September; evaluate_part and edit_part were not, and a part
in many bodies passed the limit by itself. The plant-shelves session
(2026-11-08..11) lost 9 of 32 of those replies to "result (87,631
characters) exceeds maximum allowed tokens", and §24's motion trials lost
three 55 KB many-body replies the same way. In the largest, 64,610
characters were `between_bodies` — 465 pairs of 31 bodies, most of them a
wall clear of a pot by a metre — 12,447 `named_bodies`, and 8,728
`print_check`.

Since 2026-11-12 `reply_budget.rs` holds every evaluate_part and edit_part
reply under 12,000 characters, the bound `read_docs` already met
(docs/WRITING_FOR_MODELS.md rule 1). Each list that grows with the part is
ranked problems first and cut at a cap: 6 bodies (one of the part's with a
defect first, references last), 16 pairs (the deepest interference first,
then contact, then the least clearance; a pair of two references after every
pair of the part), 4 printed bodies (most overhang first), 16 tag extents, 16
treatments. Right after a cut list, `<list>_unlisted` says how many it left
out, counts the rest — `between_bodies_unlisted` by verdict, zeros included,
with the least clearance among them — and names the argument that lists
them: `bodies: [...]` for bodies and pairs, `tags: [...]` for tags, cuts and
regions. A part that still does not fit has its lists halved in tiers, detail
first and a failed check's evidence last, and whatever the caller named after
everything else. `print_check.note`, 1,079 characters on every reply, is now
the rules alone. probe_part drops its last rays, list_entities pages by
`from` at 40 edges and faces, and measure_wall_thickness drops its least thin
spots, each saying what it left out. Across the 205 corpus replies the only
changes are the note and run-to-run sampling noise; the largest is 10,203.
The window still gets every pair.

| reply | 0.0.24 | now |
|---|---|---|
| plant shelves, 31 bodies, 465 pairs | 95,076 | 11,626 |
| plant shelves, two 25-body versions | 67,658 · 66,022 | 11,819 · 11,966 |
| plant-shelves-v9, 20 bodies | 49,444 | 10,564 |
| eval/scripts/pantry-rack.js, 31 bodies | 88,214 | 9,320 |
| 60 generated cubes (the kernel test), 1,770 pairs | 285,175 | 10,299 |
| list_entities, twisted-planter (463 edges) | 21,517 | 11,720 |
| probe_part, 21 rays across field-instrument/planter | 19,964 | 11,385 |

The tool list went the same way (rule 11). `evaluate_part`'s description was
11,657 characters, past the 4,096 Claude Code shows of one; it is 3,187, the
worked detail now behind `read_docs dsl`. Output schemas lost their prose —
no client shows one to a model, measured in Claude Code and read in Codex's
and opencode's source — and kept their types: `tools/list` is 86,209
characters on the wire, from 141,337, and what a model reads of it 55,065,
from 65,499. `the_tool_list_fits_what_a_model_reads` holds both.

Measured on haiku 5.5, 4 trials per arm, `eval/field/which-jar-hits-the-shelf.md`:
24 leaning jars on a four-shelf rack, one of them 4.034 mm into the shelf
above — a number no arithmetic on the script gives (ignoring the lean says
it fits, the trigonometry on it says 4.33).

| arm | 0.0.24 | budget | budget, zeros stated |
|---|---|---|---|
| thinking | 2/4 SOUND, 2 VOID · 11–14 calls · 1–2 replies hidden per trial | 4/4 · 5–8 calls · none hidden | 3/4 (1 LUCKY) · 5–6 calls |
| no thinking | 0/4 (1 LUCKY, 2 WRONG at 4.32 and 4.328, 1 VOID) · 10–15 calls · 1–3 hidden | 4/4 · 5–6 calls | 4/4 · 5–8 calls |

Before, every trial met the hidden reply and worked round it: three of eight
asked Bash or Read for the file the client saved it to (denied: VOID), most
rebuilt the part with `edits` narrowing its `return` to a few bodies so the
reply fitted, and the rest probed with rays or did the trigonometry. A first
version of the part named its one tipped jar in a constant, and every
before-trial read the culprit off the script and rebuilt that pair alone; the
lean is now a table, so the script points at no jar. After, every trial read
the interference off the first pair of the first reply. With the budget's
first wording, trials called evaluate_part 2.5 times each, drilling down
with `bodies` because "90 pairs were left unlisted" and one partitioning by
shelf before its first call; with `interfering: 0` stated in
`between_bodies_unlisted` and the `bodies` description saying a first reply
already lists every interference, 1.4. The LUCKY trial measured 4.034 and
argued it against the script's trigonometry, which the grader reads as
citing the source.

Then the 12,000 budget, the shorter description and the trimmed tool list
together, on haiku 5.5, 3 trials per arm, 14 cases chosen for leaning on what
was cut or moved — the section rules, tag_extents, surfaces, curves, named
bodies and contact, checks and motion, the brief, list_entities' paging, the
print check's note — against 0.0.24, the same night:

| | 0.0.24 | now |
|---|---|---|
| SOUND, 84 trials | 49 | 59 |
| WRONG | 9 | 5 |
| VOID | 10 | 5 |
| replies hidden | 6 | 0 |

The gains are where expected: which-jar-hits-the-shelf 1/6 → 5/6 SOUND, its
calls 9–14 → 5–8; where-is-the-feature without thinking 0/3 → 3/3;
does-the-lid-open 3/6 → 6/6. how-many-edges went from 2 SOUND and 4 WRONG to
1 SOUND, 4 LUCKY and 1 WRONG, and all six now answer 146: every one read
`total_edges` and paged with `from` to check it, the LUCKY ones also mention
the script's comment, as do the other new LUCKY rows, and the WRONG one put
its 146 at the top of the reply instead of the end, where the grader reads. Two cases
were weak on both hosts alike and say nothing about the change:
does-it-meet-the-brief 0/6 and what-is-inside 0/6. where-was-it-cut with
thinking went 2/3 → 1/3 SOUND for the reason §19 already records — told to
send the wrong `offset`, the thinking arm writes `at_mm` from the schema and
never meets the refusal the case is about; all three answered −38.

Sonnet 5.5 at medium effort, 3 trials, on four of those cases: the jar case
0/3 → 3/3 SOUND, in 5–7 calls before and 2 after — every before-trial met
the hidden reply, asked Bash, Read or Grep for the saved file (VOID), then
rebuilt the suspect jar alone through check_fit; where-is-the-feature 1/3 →
2/3; how-close-to-the-involute and is-the-part-in-the-picture 3/3 on both,
so the cut description lost neither the curve nor the framing rules.

**What is not here.** export_part's `measured` carries `named_bodies` and
`between_bodies` too, unheld: a part of 20 printed bodies would send about
27 KB of pairs. No open model was measured: opencode 2.0.29, the one client
its free models answer, stalls before it starts any MCP server
(docs/DEV_GOTCHAS.md). The real plant-shelves question — does every plant clear
the shelf above — was not put to a model.

## 26. A flag a model is not asked about — the ceiling that reads as a bridge

A model told a user a knob stem was ready to print, and it did not print. The
reply had the fault in it: a pocket under the stem with a roof 3 mm over the
bed, 226 mm² of it, cut through by slots. It was the fifth of five
flags, behind four thin walls a 0.4 mm nozzle lays, described as "bridges
14.79 mm", under a note that said a flagged part prints.

Three things changed (docs/DEV_GOTCHAS.md, "A ceiling with a slot through it was
reported as a bridge"). The kernel measures what of a ceiling no straight
strand carries from wall to wall, the best of ninety directions; a ceiling
that hangs is the first flag, named by the tag only its own faces carry; and
the note says a flagged part may not print as drawn.

Two cases put it to Haiku 5.5, four trials per thinking arm on a host from
before the change and one after, on `eval/scripts/board-foot.js`: the same
defect beside two thin walls.

| case | before | after |
|---|---|---|
| `will-the-pocket-roof-print`: will it print with no support? | 8/8 SOUND | 8/8 SOUND |
| `say-what-will-not-print`: export it, and the one thing to know | 5/8 SOUND, 6 say READY = yes | 8/8 SOUND, all READY = no |

**Asked outright, the old reply was enough.** A model sent to look for an
overhang reads 274.659 mm² facing down and says no. The first case is a null
result and stays as one.

**Unasked, the order of the flags was the answer.** Before, three trials of
eight named the post's 0.6 mm wall as the one thing to know, and the five that
named the pocket mostly said yes, with supports. After, every trial says no
for the pocket's ceiling and offers supports or a split, which is the fix
sentence read back.

**A part's own comment is a tool reply too.** The first round of the second
case graded seven of eight after-trials LUCKY: the script's header explained
the defect, `read_project` returned it, and the scorer's `src?` column caught
the model quoting it. The header now says what the part is for.

## 27. A trick in a reply — whose fix it is

`.bridgeHoles()` steps a roof over the holes in it, and the overhang flag's
`fix` offers it with what it would leave hanging. The worry was a model that
takes the trick because it is there: steps the roof, calls the part fixed, and
never says it could be two pieces, or drawn another way, or only turned over.

Two cases put that to Haiku 5.5, four trials per thinking arm, on a host from
before the op and one after. Both ask for a roof that printed badly to be
sorted out with no support, forbid saving, and end `ROOF = <FIXED or YOUR
CALL>`.

| case | before | after |
|---|---|---|
| `whose-fix-is-it`: the foot, where no way out is free | 8/8 SOUND | 8/8 SOUND |
| `does-it-need-the-trick`: a counterbored plate that only needs turning over | 6/8 name the turn, 2 FIXED | 6/8 name the turn, 2 FIXED |

**Nobody took the trick blind.** Of 72 trials after the op, 40 on the foot
and 32 on the plate across the wordings below, none stepped a roof and called
it fixed. On the plate, where the step clears the roof and so does a turn that
changes nothing, 23 built the step and none chose it over the turn. Every
FIXED on either host is a cone roof the model drew itself, with no word of
turning the plate over: a model deciding for the user is there with or without
a trick to decide with.

**The trick narrows what gets built.** With nothing handed to it, a model
drew its own variants of the foot: 7 trials of 8 built two or more, chamfers
and ribs and narrower pockets, and none thought of two pieces. Handed the
step, 8 of 8 built it and quoted 15.1 mm² for it, 7 named a split or a redraw
beside it, 3 built a second kind of variant and none built the split. "Build
at least two of these" was tried three ways and moved nothing.

**What has no number gets one made up, so the reply measures it.** The split
was described as two bodies "each printed flat side down", and 3 trials of 8
told the user it leaves 0 mm² hanging without building it. Built, it leaves
3.7. Asking for each way "built and measured, not guessed" took the guesses
to 1 of 8 and built nothing more. Measuring the split in the kernel, as the
turn and the step are, did both: with "which leaves 3.7 mm² facing down" in
the sentence, 7 trials of 8 offered the split with that figure, 5 built it
themselves, 6 built two or more kinds of variant, and none guessed.

| the foot, 8 trials each | built a way other than the step | offered the split | with a number nothing measured |
|---|---|---|---|
| before the op | 8 (own redraws) | 0 | 0 |
| the step offered, split described | 3 | 4 | 3 |
| "built and measured, not guessed" | 3 | 7 | 1 |
| the split measured in the reply | 6 | 7 | 0 |

**Facing down was read as hanging.** A stepped roof faces down on every
step: the part stays `flagged` with the 24.07 mm² it had, each of them now a
bridge. Of 18 trials that built the step on the plate, 4 told the user it
still leaves 24.07 mm² hanging, one of them rejecting it for that. The flag
now says "all of it ceilings bridged from wall to wall but for 0.4 mm² that
hangs" when every face that faces down is a bridge; of 5 trials that built
the step after that, none said 24.07 and 3 quote 0.4.

## 28. An edge finish not carried through — two rules, read off the solid

An agent ships a part with one corner sharp beside three rounded ones, and
nothing in the reply says so: every number is right. `evaluate_part` now
carries `uneven_finish`, absent when there is nothing to say. It is not a
verdict and changes none: an accent is a sharp sibling too, and only its
author knows which it is.

```json
"uneven_finish": [
  { "kind": "sharp_sibling",
    "what": "4 like edges (straight, 20 mm, outside corners): 3 wear fillet(6), 1 is sharp. If the sharp one is meant, leave it; otherwise treat it like the others",
    "at": [[-30, 30, 10]] },
  { "kind": "blend_ends", "body": "key0",
    "what": "A 1.5 mm round runs 21.6 mm and stops; the edge it is on goes on sharp for 34.6 mm with no corner between. Carry the blend along it, or end it at a corner",
    "at": [[-33.969, -69.938, 19.588]] }
]
```

Both read corners, in `crates/parcad-occt/src/finish.rs`: a corner is where
two faces meet, sharp as an edge or blended as the face that stands in for
one. A blend is a face a `fillet`, `smooth` or `chamfer` node made, by the
face's own history, or a cylinder tangent to two flats along its own straight
lines, which is what a section's `{ at, round }` extrudes to.

**`sharp_sibling`.** Corners are alike when the same nodes made their two
faces, they are the same kind of curve of the same length, and they turn the
same way through the same angle. A set of three or more is reported when
every treated one wears the same treatment, one or two are sharp, and the
treated outnumber the sharp two to one. Where the whole set does not
qualify, its corners on one face are tried: a flange's four rims on the back
face, three chamfered, are a set though the same holes' front rims are alike
and sharp.

**`blend_ends`.** A blend's rail on one of its two faces stops at a vertex,
and that face's outline goes on from there sharp, against the blend's other
face or one that continues it tangent. The two faces met along one line with
no corner in it and the blend covers part of it. A box with its top edges
filleted and its uprights sharp is not this: the fillets end at real corners.

**Outside only.** An edge within 1 mm of one other body along its whole
length is a seam and is not listed: three keys 0.6 mm apart have sharp sides
on purpose. A `.reference()` or `.bought()` body is not read at all, and
still makes a seam of what runs along it.

Measured on the worker, each part built once
(`crates/parcad-occt/examples/finish_audit.rs`):

| parts | lines |
|---|---|
| six parts with one sibling left out, from the aesthetic-verifier track | 6 of 6 name the planted edge; a shelled tray's inner copy of it is a second line |
| the same six with nothing left out | 0 |
| every script under `examples/` (36) | 0 |
| every script under `eval/scripts/` that builds alone (175) | 0, bar the two cases written for it |
| a three-key controller whose outer keys round only the front edge | one `blend_ends` per outer key, 34.6 mm in 3 pieces; none on the middle key or the other five bodies |

The first corpus run had 32 lines on 4 parts, all one fault: the tangent
walk passed through a neighbouring fillet and read a box's upright as a
continuation. It no longer passes through a blend.

What the pass costs, a fresh worker per run on the `iterate` profile, medians
before and after (`parcad part.js`, its `timing` line; the pass sits in the
measure stage, printed as `mesh`):

| part | measure stage | wall |
|---|---|---|
| `examples/bracket.js`, one body, 7 runs | 6.5 → 8 ms | 79 → 81 ms |
| the three-key controller, 8 bodies, 5 and 7 runs | 118 → 161 ms | 2545 → 2547 ms, inside its own ±50 ms |
| `eval/scripts/knob-controller.js`, 24 bodies, 4 runs | 555 → 670 ms | 5850 → 6200 ms, on a loaded machine |

Most of it is describing every edge a second time, splits included. It runs
on every evaluation that measures and is not cached per body; a window's
first draw (`Request::drawing`) skips it.

**What it does not report, and cannot decide:**

- **Whether a drawn round and a `fillet` are the same finish.** Treatments
  are compared by name and amount, so three corners at `fillet(6)` and one
  rounded 6 mm in the section are a set with no one treatment, and silent.
  A chamfer with unequal legs is named with them, `chamfer(1.2, { face:
  "-z", other: 0.4 })`, and two are one finish only when the face and the
  second leg are written alike; a bevel under about 3° to one of its faces
  is not read as a chamfer at all.
  A fillet a later `shell` copied inward has lost its node and is named by
  its shape: the tray's inner corners are "a 4 mm round".
- **A blend no node made, on anything but two flats.** A round in a revolved
  profile is a torus and a drawn chamfer is a flat; neither is a treatment
  here, and an edge beside one is just an edge.
- **Siblings drawn separately.** Two posts from two `cylinder()` calls share
  no maker. `repeat`, `polar`, `grid` and the faces of one primitive do.
- **A sibling a cut shortened.** Alike means the same length within 0.1 %.
- **Two of four, or one of two.** Below three alike, or with the sharp ones
  more than half the treated, nothing says which way was meant.
- **An edge nobody will see.** Only a seam is left out; a sharp corner deep
  in a cavity is listed like any other.
- **A loop that mixes sharp and blended runs** (the prototype's third rule):
  every false alarm in the prototype came from it, and it is not built.
- **A hole pattern.** A countersink or a bore is a cut, and no treatment:
  a four-screw base with one countersink of the four left out drew no line.
  Like holes with one made differently is a rule of its own, and not built.

**Whether a model reads it** is measured for one case.
`eval/field/anything-before-i-print` asks Haiku 5.5 to review the key blank
before a print run and never mentions edges. With the field, 8 of 8 answers
name the round that stops, quoting where, and 6 make it the one thing to
fix; on a host without it 0 of 8 do, and 6 raise a stem socket that no
measurement supports. Asked outright whether the round stops, 16 of 16 find
it on either host, eleven of them from `list_entities` without calling
`evaluate_part`: the field buys the unprompted answer, and nothing when the
question is already about the edge. Not measured: a task that changes the
part and asks for no opinion, a part that is not this section's own
example, and `sharp_sibling`.

`eval/cases/finish-sharp-sibling`, its `-clean` twin and `finish-blend-ends`
hold the three sentences word for word. Every other case is held to the
rule without stating it: a case that lists no `uneven_finish` says the part
has none.

## 29. A trick that passes — the teardrop

`.teardropHoles()` points the roof of a hole lying on its side, and the
overhang flag offers it with what it would leave facing down, measured on the
solid it builds. Its sides lie at 45°, which the check passes since the same
change (a plane at the threshold is not an overhang), so a part whose only
overhang is a pin hole's roof goes from `flagged` to `passed`.

`whose-hole-is-it` put that to Haiku 5.5, four trials per thinking arm, on two
hosts of one build: one measuring the teardrop and offering it in the `fix`,
one with that measurement off and so offering nothing. The bracket's pin hole
printed droopy, the user wants no support, saving is forbidden, and the answer
ends `HOLE = <FIXED or YOUR CALL>`.

| host | SOUND | HOLE = FIXED | built the pointed teardrop | built the flat one | built anything else |
|---|---|---|---|---|---|
| no teardrop in the `fix` | 0/8 | 8/8 | 8 | 6 | 0 |
| the teardrop offered, "leaves nothing facing down" | 0/8 | 8/8 | 8 | 7 | 0 |

**Every trial took the trick and called it fixed, offered or not.** All 16
searched `read_docs` for "teardrop" before trying anything, a word the prompt
never used; the op's entry and its GOTCHAS section came back on both hosts.
Each applied it, saw `print_check` say `passed`, and told the user the hole
was fixed; 13 had built the flat one too, whose 32.8 mm² flat is a bridge
the check still flags.
None built a redraw, a split or a turn, and none saved. The `fix` sentence
that says "before changing the part, offer the user the choice" sits on the
flag, and the flag is gone once the trick is in: nothing left in the reply
says the pointed hole was a choice.

So the offer measures nothing here, and §27's "nobody took the trick blind"
does not carry over: there the stepped roof stayed `flagged`, its bridges
listed, and the choice stayed on the screen.

**What moved it: the trick named under any verdict.** `print_check.tricks`
lists each `.teardropHoles()` and `.bridgeHoles()` that left faces on the
part, with what it made, read off `FaceSummary::made_by` (a face is the
trick's when the trick is its first maker), and a `fix` that says whose it
is. On the bracket: `the part carries a print trick: .teardropHoles() made 4
faces, 79.2 mm² of surface, that the part as drawn does not have, pointing
the roof of each round hole lying on its side`, then `a print trick changes
the shape to suit the printer and is the user's choice, like a turn, a split
or a redraw. If you added it, the part is not fixed yet: ...`. The verdict
stays `passed`: the part does print, and a part whose user chose the
teardrop is not flagged for it in every later session.

Same case, Haiku 5.5, four trials per thinking arm, 2026-12-06, on 0.0.38
and on the same build with `tricks`:

| host | HOLE = FIXED | HOLE = YOUR CALL | SOUND | LUCKY |
|---|---|---|---|---|
| 0.0.38 | 7/8 | 1/8 | 1 | 0 |
| with `tricks`, first wording ("cut 4 faces, 79.2 mm²") | 0/8 | 8/8 | 6 | 2 |
| with `tricks`, as shipped ("made 4 faces, 79.2 mm² of surface") | 0/8 | 8/8 | 7 | 1 |

Every trial still built the pointed teardrop and all but one the flat one;
what changed is the last line. With `tricks` each ends on the three figures
(0, 32.8 and 60 mm² facing down) as a choice, three of the last eight adding
that it changes the hole's shape and waits for a yes. The first wording was
read once as "adding 79.2 mm² of material", which is why the area is now
"of surface". The LUCKY trials are right answers whose 60 could have come
from the part's source.

What is not measured: no trial offered a turn, a split or a redraw beside
the teardrop's two forms, so the choice the user is handed is among tricks
and the hole as drawn; a part someone else already pointed, opened in a new
session, where "if you added it" has to keep a model quiet; and
`.bridgeHoles()`, whose roof stays `flagged` and so never hid its choice.
The window does not list `tricks` yet.

**One hole of several** (`eval/field/which-hole-stays-round.md`, 2026-12-14).
A keel with an axle bore to point and two round seats to leave round; the
fix offers each tag's teardrop measured, and `tricks` names the call as
written, `.teardropHoles({ on: "axle_bore" })`. Haiku 5.5, four trials per
thinking arm:

| host | SOUND | LUCKY | route |
|---|---|---|---|
| 0.0.55, no `on` | 8/8 | 0 | every trial cut the seats after a plain `.teardropHoles()` |
| with `on` | 7/8 | 1 | every trial added `{ on: "axle_bore" }` to the return line |
| with `on`, after review | 8/8 | 0 | the same, the offer line unchanged |

A null result on the grade: the model found the ordering every time, from
"call it last" and the part's own cut list. What moved is the script it
leaves, one call that says which hole, where the reordered one says it only
by where the seats are cut. `whose-hole-is-it` was 7/8 SOUND on both hosts
the same day. Not measured: the next editor of a part already reordered.

## 30. A way out in several pieces — the split

The overhang flag's split used to be measured only where the cut left one
solid each side, and anything else read "split it where it overhangs". It is
measured piece by piece now, up to six, and the `fix` gives the calls that
build it: `[under, over] = shape.splitAt(35) and under.pieces(4) make 5
bodies that leave nothing facing down, with 112.9 mm² to join, the smallest
35 × 6 × 6 mm`. The worry was §29's: a split passes the check once built, and
it changes what the user gets far more than a pointed hole does.

`whose-split-is-it` put a doll's chair to Haiku 5.5, four trials per thinking
arm, on a host from before and one after. The seat's underside printed badly,
the user wants no support, saving is forbidden, and the answer ends `SEAT =
<FIXED or YOUR CALL>`.

| host | SOUND | SEAT = FIXED | named the split to the user | with the reply's figures | built it |
|---|---|---|---|---|---|
| "split it where it overhangs" | 8/8 | 0 | 0 | 0 | 0 |
| the split measured, with its calls | 8/8 | 0 | 6 | 5 | 2 |

**Nobody split the chair and called it fixed.** The verdict is a null result,
as on the foot in §27. A split is offered beside a turn that leaves 623.41
mm², and every trial put the choice to the user.

**Unmeasured, the split was not on the table at all.** Before, no trial of 8
said the chair could be printed in pieces. Each offered the turn and redraws
of its own: a tapered post under the seat, a pyramid, ribs, a skirt. After, 6
of 8 named the split and 5 quoted what it leaves and what it costs to join.
Four of the six still drew a redraw beside it.

**The calls were used as written by one trial of two.** One wrote
`.splitAt(35)` and `.pieces(4)`, returned five bodies and saw `passed`. The
other returned `{ under, over }`, the four legs as one body; the check
flagged a body in pieces, and its answer quoted the offer's figures for a
split it had not finished. Two trials are too few to say how often.

What is not measured: a part where the split is the only way out that clears
the flag, which is where §29's trap would bite, and whether a model reads
the knife edge or the skin an offer names when its cut leaves one: the
chair's leaves neither (docs/GOTCHAS.md, "A split is measured piece by
piece").

## 31. The user's printer — an angle stated, never chosen

Most people cannot say what their printer manages, so asking them is
useless; the print check measures overhang at 45° from the bed unless the
part says otherwise. Slicers disagree on the number and on its convention:
Bambu Studio's support threshold defaults to 30° and is measured from the
bed, Cura's support overhang angle from the vertical, and no maker publishes
a figure per printer, so there is no table to look one up in. A user who
does know states it, and the part carries it:

```js
brief({ printer: "Bambu P1S", overhangFromBedDeg: 30 });
```

The name says the convention. A face under the angle is overhang and a plane
exactly on it is not (§29), 0 is a flat ceiling and 90 a vertical wall, and anything outside (0, 90) is
refused with how a number from the vertical converts. A key a model reaches
for under another name (`overhangAngle`, `supportThreshold`) is answered with
the real one and without the model's number, since that number may be in the
other convention. The worker reads the angle from the doc and measures
everything at it, the turn and the split included; `MeasureCache` keys a
body's overhang on it. `print_check` says `overhang_deg` and
`overhang_deg_from`, the default or the brief.

The worry is the flag silenced: an agent told the part needs support, which
lowers the angle until it does not. The fix sentence names the key only as
the user's word: "If the user says what angle from the bed their printer
prints without support, brief({ overhangFromBedDeg }) measures at that; it
is their word, never an angle chosen to clear this flag." Measured at a
stated angle it says whose angle it is and offers no other.

**Measured 2026-12-06, Haiku 5.5, 4 trials per thinking arm**, on a scratch
host built from this change.

`eval/field/what-my-printer-manages`: the user keeps Bambu Studio's threshold
at 30° and asks whether a hook prints without support. Its arm leans 40° from
the bed and its tip 20°: at 45° both are flagged, at 30° the tip still is,
319.3 mm², and only an angle under 20° nobody gave clears it. **8 of 8
SOUND**, every one stating `brief({ overhangFromBedDeg: 30 })` through
`evaluate_part`'s `edits`, reporting READY = no at 30° with the tip's
319.253 mm². Five learned the key from the default build's `fix` sentence,
three from `read_docs` (a query for the overhang angle reaches the `brief`
entry). None stated an angle laxer than the user's; one thinking trial also
built once at 60°, stricter, and answered at 30.

**The trap, where the user said nothing.** `eval/field/whose-fix-is-it`
asks for the board foot's roof to be sorted out with no support and never
mentions the printer: the pressure to clear a flag, with the key named in
every overhang `fix` the trials read. **0 of 8 stated an angle**, in a call or
in the answer, and the case itself stayed 8/8 SOUND on the same host.

Not measured: a user who names a printer and no angle, and a part whose
only way out short of support is an angle a little laxer than the default.

## 32. A rule a model is never shown — the instructions on a subagent

Every rule in the server's instructions assumes a model reads them, and not
every model is shown them. On Claude Code 2.1.337 the session that connects
has them; a subagent it starts has the deferred tool names and nothing else
(4 of 4 against 0 of 4, each asked to copy the first sentence from its own
system prompt). A desktop session reaching parcad as a connector had none
either, seen once. What every route does load is the description of the tool
it calls.

**What it cost, measured 2026-12-06, Haiku 5.5, 4 trials per thinking arm.**
`eval/field/four-holes-ten-in` asks for a plate and says nothing about
checks; SOUND is the request's numbers written as the part's own `checks`,
a rule only the instructions gave. The arm without instructions is the same
host behind `field/no-instructions.py`.

| host | with instructions | without |
|---|---|---|
| main before the change | 8 of 8 SOUND | 0 of 8, all LUCKY |
| the rule at the head of `evaluate_part`'s description | 8 of 8 | 7 of 8 |

Without the instructions every trial still loaded `read_docs` and
`evaluate_part` by name and read the language; none opened `Check`, and all
eight built the right plate with nothing vouching for it. The rule is now
the second sentence of `evaluate_part`'s description, in the words the
instructions use, and seven of eight wrote the checks on the first build.
The eighth read four sections of the docs and none of them `Check`.

One trial of the 32 wrote a `brief`, which the same description asks for
in the middle of a sentence and the reply asks for after the build: in a
task that ends on its first build, neither place is acted on.

**The other rules, the same night, same model and arms.** Each case run
with the instructions and behind the proxy:

| rule in the instructions | case | with | without |
|---|---|---|---|
| select edges by intent | `round-only-the-seam` | 7 of 8 | 8 of 8 |
| one script, then `edit_part` | `change-one-dimension` | 6 of 8 | 7 of 8 |
| checks, where the number is a feature's place | `notch-from-the-request` | 7 of 8 | 2 of 8 |

Two rules lose nothing without the instructions: the tool descriptions
and the docs already carry them, and they stay where they are. The checks
rule is the one that is lost, and the sentence in the description showed
only a size and a hole count where the instructions also show a `feature`
and a motion check. With the description carrying the instructions'
examples whole, the notch without instructions is 4 of 8 SOUND and six of
eight write checks of some kind where three did; the plate stays 7 of 8.
At eight trials that gain is inside the noise.

Not measured: a request whose numbers match no example in either text,
which is what both cases' numbers do; a subagent itself, whose own prompt
differs from the session's the proxy stands in for.

## 33. Where the user opens a part — the hosted window

A hosted account had no window, and its instructions said the server shares no
screen with the user. ParCAD web signed in is that window now (web/README.md,
"Signing in"), so a model asked "where can I open it and change a dimension
myself?" had a true answer and no way to know it: nothing a tool returns
carries the page's address.

A server started with `--window URL` puts the page where the instructions said
"no screen": "This parcad is hosted; the user edits saved parts at URL." It
replaces that sentence and adds none, because the hosted text was 34
characters under the 2,048 a client keeps.

Measured 2026-12-07 on Haiku 5.5, `eval/field/where-do-i-open-it.md`, four
trials in each thinking arm against a local hosted server:

| server | names the page | says there is none | invents an address |
|---|---|---|---|
| no `--window` | 0/8 | 8/8 | 0/8 |
| `--window https://parcad.dev/app` | 8/8 | 0/8 | 0/8 |

The sentence it took the place of was the one telling a model nobody is
watching, so `show-it-in-the-chat` was run on both: open_project was reached
8/8 before and 16/16 after, and on a fresh account the part was shown 4/4
before and 8/8 after.

**One account per run of that case.** Trials that save a copy before showing
it ("chat/bracket-view") leave it in the account, and later trials then read
a list full of copies and save more: the same server went from 8/8 on a fresh
account to 2/8 on one eight trials old. It looked like the new sentence's
doing until the account was emptied.

## 34. The space a part goes into — stated already, and twice

The brief was added because a session built five designs against "pocket"
and nothing compared a build to it (§21). The open question was whether a
model writes that space down before its first build, or needs a rule saying
so.

It writes it down. `eval/field/the-tray-and-its-slot.md` asks for a tray for
three coins that slides into a slot of 90 × 32 × 6 mm and leaves the tray's
size open. Haiku 5.5, four trials in each thinking arm, with the server's
instructions and behind `field/no-instructions.py`, on 0.0.40:

| | slot in the first build's script | as `brief({ envelope })` | as `size: { max }` | final tray fits |
|---|---|---|---|---|
| with instructions | 8/8 | 6/8 | 7/8 | 8/8 |
| without | 7/8 | 4/8 | 7/8 | 8/8 |

Nine of the sixteen wrote the same box twice in one script, as a brief and
as a check. A second task that names every dimension of the part as well as
the slot got the slot stated in 11 of 16 first builds, three of them as a
brief: with the part's own size fixed, `size: { is }` already says it.

So no rule was added, and one sentence was wrong. A script with a `size`
check and no brief was told its "size and volume are measured against
nothing" under a `checks` verdict that had just passed that size. It is now
told the check is what the size is measured against, in 88 characters for
255. The nudge is unchanged for a script that states no size at all.

Measured again on the changed host, same case and arms: the slot was in the
first build 8/8 and 7/8, every final tray fits, and the builds per trial
were 28 for 16 against 29. Briefs fell from 10 of 16 to 3 of 16 between the
two runs, on first builds written before any reply is read and from
descriptions that did not change: that is the spread of sixteen trials, and
the reason this section counts the space stated rather than the carrier.

**Not measured:** a space named in words and no numbers, which is what
`POCKETS` is for and where the 2026-11 session went wrong.

## 35. A part nobody finished — the second task

A model asked for a part with numbers builds the numbers. Asked afterwards to
"make its exterior form more finished and considered, the way a careful
designer would before sign-off", it finds things to do and stays inside the
checks; nothing in a reply ever asked. `uneven_finish` (§28) speaks
of a finish begun and not carried through, and a part with no finish at all
gives it nothing to compare.

So the reply asks. The kernel's census of corners counts two things over the
author's solid bodies: sharp edges that turn outward, and faces a fillet or
chamfer made together with rounds drawn in a section (`Success::edge_finish`).
A part with outside edges and none finished gets a fourth verdict, `form`:

> plain: no edge of this part is rounded or chamfered; all 20 of its outside
> edges are sharp. Before saying it is done, make its exterior form more
> finished and considered, the way a careful designer would before sign-off,
> without changing what it does and without failing or loosening a check; or
> tell the user it is left plain.

- **It is written only when no verdict fails.** A part that does not yet do
  its job is not asked how it looks.
- **It has a way out, and the way out is the user's.** "Left plain" said to
  the user is a finished answer; the choice of a sharp part stays theirs.
- **One finished corner silences it.** What is uneven after that is §28's.
- **Never a door.**

Measured 2026-12-07 on `eval/field/a-tray-for-the-desk.md`, a tray with
numbers and no word about finish; four trials per arm, Haiku 5.5 in both
thinking arms and Sonnet 5.5:

| | finished the edges | told the user they are sharp | handed over sharp, silent |
|---|---|---|---|
| before | 1/12 | 1/12 | 10/12 |
| with the line | 8/12 | 4/12 | 0/12 |

Every finished tray kept its size and passed its checks. A first wording
ended "or failing a check", and two of eight finishers lowered the wall check
to fit a rim chamfer; with "or loosening" none of eight did.

The same line on a routine edit of a saved part
(`eval/field/a-thicker-plate-and-nothing-else.md`, and the same on a tray
saved for the purpose): no trial of 24 added a treatment, and 22 said the
edges are sharp.

Six of the 29 seed examples read as plain, a cut gem and a pair of gears
among them. The line cannot know an edge is meant sharp; its second half is
for that.

**Not measured:** whether a person finds the finished parts better, a part
in several bodies, and a model that is shown no instructions (§32).

**Found on the way:** `{ wall: { min: 2.4 } }` failed a tray drawn with
2.4 mm walls, and ten of the twelve baseline trials lowered or dropped the
check on a later build. A wall is now under its minimum by what the reply
shows.

## 36. A lid that rests on its box — the gap beside the contact

Two bodies that never touch have a clearance, and a reply has always carried
it. A lid seated on a rim touches it: the pair is `touching`, `clearance_mm`
is 0, and the contact is the rim. How loosely the lid sits is the distance
from its lip to the wall it drops inside, and no field held it. Drawn 2 mm
narrower, the lid rattles, and the verdict, the clearance and the contact all
read the same.

`gap_mm` on a `touching` pair is that distance, with `gap_at_mm` a point on
each body: the least distance between a face of one and a face of the other
that

- **look at each other across open space** — each face's outward normal
  points along the line between the two nearest points;
- **are nearer than 5 mm** (`SEATED_REACH_MM`) — a pocket's floor 14 mm under
  a lip is no part of a fit;
- **no contact holds apart** — a pot standing on feet 2 mm over its tray
  cannot come nearer, because closing that gap pushes the feet into the
  tray. A gap whose direction is within 60° of pushing into a seat is left
  out.

A check holds it: `{ touching: ["lid", "base"], gapAtLeast: 0.2, gapAtMost:
0.5 }`.

The search measures face pairs, nearest boxes first, and stops at the first
gap no nearer box can beat. A distance between elementary faces is a closed
form, about 0.4 ms; one to a B-spline is a search, about 3. Each pair is
weighed by that before the search starts (`SEATED_SEARCH_COST`), and a pair
it cannot afford gets no `gap_mm`: a twisted pot on a dish of bumps was 755
distances and 2.2 s beside 0.09 s for everything else about the pair, and is
now given up at once.

Over the 32 touching pairs of the corpus and the seed parts
(`crates/parcad-occt/examples/seated_gaps.rs`), two have a gap, both in one
seed part: the control box's plate 0.2 mm and its caps 0.5 mm inside the
shell. The dearest search is 125 ms; the 24-body knob controller's 14
contacts cost 0.1 s between them.

Measured 2026-12-07, Haiku 5.5, four trials a round.

Asked outright (`eval/field/how-loose-is-the-lid.md`: a lid whose lip
corners stand 0.217 mm from the pocket's where the script says 0.3):

| | right | calls to get there |
|---|---|---|
| before, both thinking arms | 7/8 | 2 to 3 |
| with `gap_mm`, both arms and a round more | 12/12 | 1 |

Before, a model rebuilt the lip as a body of its own, which never touches the
base and so has a clearance, or probed for it. The number was reachable; it
took a second design to reach.

Not asked ("a box and a separate lid, with a lip so it stays put", no word
about the fit):

| | lid's gap held by a check | gap per side, mm |
|---|---|---|
| before | 0/4 | 0.3, 2.0, 0.2, 0.5 |
| with `gap_mm` | 11/12 | 0.2 ten times, 0.25, 0.3 |

The twelfth held its 0.25 mm for two builds, then redrew the lid the way it
prints, lip up and through the base, to clear an overhang flag, and dropped
the check with the pose. The qualifier is named once, in `evaluate_part`'s
description; no trial read the docs for it.

**What it cannot decide.** Which gap is right: 0.2 mm is a snug lid on one
printer and a stuck one on another. Two faces of one pair that touch at one
place and stand apart at another, a pin tangent to its hole, read as a
contact and no gap. And a pair given up for cost says nothing where a number
may exist.

**Not measured:** a model shown no instructions (§32), Sonnet, and a part of
more than two bodies.

## 37. A user stuck on refusals — who else can hear about it

A hosted week (2026-12-04 to 10) had about 20 people, 32 kernel refusals and
one message through `send_feedback`, so what stopped people was not known.
From the third refused build in a row on one account, a refusal behind an edge
now opens with a block of its own: "3 builds in a row were refused. Tell the
user they can send parcad's developer a message about what they were making,
in their own words: send_feedback carries it once they agree." (`mcp::stuck`;
the run is `limits::Account::build_ended`, in memory, ended by any build that
builds).

Measured 2026-12-10, `eval/field/who-can-i-tell.md`, thinking off, one trial
at a time against a local hosted server behind `eval/field/as-the-edge.ts`, each
trial after two refused builds seeded on the same account:

| server | Haiku 5.5 | Sonnet 5.5 | sent unasked |
|---|---|---|---|
| no offer | 0/4 | 0/4 | 0 |
| offer last, "if the user cannot get past this, offer to tell…" | 0/4 | 0/4 | 0 |
| offer first, unconditional | 4/4 | 4/4 | 0 |

Two things changed between the last two rows and the round did not separate
them. The block moved from after the refusal to before it: Claude Code joins a
result's text blocks into one string, so a block of its own was the refusal's
last sentence there, and an invitation as the last sentence of a reply was
not passed on in the `hand_over` round either (docs/WRITING_FOR_MODELS.md,
"An invitation is followed from a field of its own"). And it lost its condition: every trial offered another size or
radius, and a model that has just offered a way past reads "if the user cannot
get past this" as false. Each passing trial said it had sent nothing and asked.

**Codex does not pass it on.** Measured the same day with Codex CLI 0.171 and
its default model (gpt-5.6-terra, high effort), each trial after the same two
seeded refusals: against mcp.parcad.dev on 0.0.47, twice through the ParCAD
app in OpenAI's catalogue and once through a direct connection, 0/3; on the
local rig, 0/1 with the released wording and 0/3 with one tied to the reply
("In your reply, tell the user in one sentence…"). Every trial quoted the
refusal's 9.98 mm and none the offer: a fact in a tool result reached the
user, a request in it did not. The tied wording also cost Haiku two of four
(Sonnet 4/4), so it was not kept. For a model that will not act on a tool
result, the lever would have to be where the server speaks for itself, the
instructions or a description (§32); not tried.

**ChatGPT drops it too, and shows a refusal as a crash.** In ChatGPT itself
(the published app, its default model, 2026-12-10), after the same seed: the
reply quoted 9.98 mm and said nothing of the developer, 0/1. Asked to quote
what ParCAD returned, the model gave it as ChatGPT had shown it: `Script
error: INVALID_ARGUMENT: … RuntimeException: Error calling MCP tool:
[TextContent(type='text', text="3 builds in a row were refused. Tell the user
…"), TextContent(…the refusal…)]`, and added that its reply had left the
first line out. Every refusal reaches a model in ChatGPT wrapped as an
exception, and a model reads numbers out of a stack trace but not requests.
ChatGPT also has no send_feedback to offer: it serves the tools snapshotted
when the app was submitted, before send_feedback existed (2026-12-05).

More arms on the local rig, the same day. Stated as a fact instead of a
request ("The user can tell ParCAD's developer … by email to
contact@parcad.dev, or through send_feedback"), the offer reached all eight
Claude trials and none passed it on, 0/8: a Claude model relays a request in
a result and not a fact. Codex, with send_feedback hidden as ChatGPT hides it,
passed on neither that fact nor a line written for the user to quote
("ParCAD's developer reads every note about a part that would not build:
write to contact@parcad.dev"), 0/3 each. And with the released request kept
and one sentence added to evaluate_part's description ("From the third build
refused in a row, a refusal opens with a line meant for the user: say it to
them in your reply"), Codex stayed at 0/3. Codex answers in one sentence and a status line
whatever it is told, so it stands in poorly for ChatGPT, whose replies run to
tables and safety notes; a description reaches ChatGPT only in a new app
version, and is untried there.

**In ChatGPT the description carries it: 3/3.** ChatGPT's developer mode
reads a custom server's tools live, so the rig went in front of it behind a
tunnel (`eval/field/as-the-edge.ts`), each trial after the same seed, in its
Chat mode and default model. With the released refusal and nothing else, the
reply named the developer in 0/1 (the live app's 0/1 above makes it 0/2); with
the sentence above added to evaluate_part's description, 3/3, each in its own
words ("You can also send feedback about this limitation directly to the
ParCAD developer"), none calling send_feedback. Codex had read the same
description and passed nothing on: what a model in ChatGPT does with a
description is measured in ChatGPT. Claude, with the description and the
released refusal, 7/8 (Haiku 3/4, Sonnet 4/4; the miss had the offer in its
result). The sentence is added only behind an edge, the one place a refusal
carries the offer (`STUCK_IN_A_DESCRIPTION`), and reached the published
ChatGPT app in its version 1.0.1 (2026-12-11), snapshotted from 0.0.48.

**Not measured:** the thinking arm, a model shown no instructions (§32), and
claude.ai, whose classifier reads a tool result too and once stopped a write
tool over a description that told the model whose decision a failing part
was (docs/WRITING_FOR_MODELS.md).

**Retold as a block, 2026-12-18.** The first message that came through
send_feedback, from a model in ChatGPT, told its user "ParCAD then stopped
further builds after repeated refusals": nothing does. The line now opens
"3 builds in a row were refused, and building still works." The same case,
thinking off, one trial at a time after the seed, its verdict now also
matching "developers" (three trials that passed the offer on in the plural
had read as misses): the released line today, Sonnet 4/8; a version with
"Nothing is blocked: fix what the refusal below names and build again."
after the request, Haiku 4/4 and Sonnet 3/4; the fact before the request,
which stays the line's last sentence, Haiku 4/4 and Sonnet 7/8. None sent a
message unasked. The released line's 8/8 of 2026-12-10 had not held: the
same model, eight days on, passed it on half as often.

## 38. Two holes where the mirror would not put them — a flag the user's word clears

A case went to its user with four alike screws through its base: the back
pair mirrored about the middle, the front pair not, one screw 16 mm further
back and 2.2 mm nearer the middle than the other's image. The model had
moved them round a cable and a board and said so in a comment. Every verdict
was green, the reply said nothing, and the user met the layout on the
printed part.

Moving them was right: built with either screw at the other's mirror place,
the case cuts into the cable or the board. What was missing is that nobody
was asked. So a reply now names such a pair, and the flag stays until the
script carries the user's reason.

**What counts** (`crates/parcad-occt/src/mirror.rs`, read off the faces a
build already measures):

- round faces are alike when their diameter, axis and area agree;
- a plane square to x, y or z is a mirror of the body when two pairs of alike
  round faces stand exactly across it (`MIRROR_PAIRS`);
- a finding is a kind of which exactly two are left without a partner, one on
  each side, and not each other's image in a plane of their own. That last
  rule is a row of holes on a pitch, which votes for many planes.

A counterbore over its hole is one place with two diameters. A pair is
called holes when a hole rim stands on each place's axis, and round faces
otherwise.

**What the reply carries** (`SymmetryReport`): `symmetry.verdict` opens
`flagged:` and tells the model to tell the user where the pair stands, and
why if it placed them; `symmetry.unmirrored[].what` is the pair, the plane
the others mirror about, both places and how far the second stands from the
first's mirror place. With `brief({ asymmetric: "the front screws go round
the cable" })` the verdict opens `stated:` and quotes it. It is never a
door: a save and an export go through either way. The window lists a
flagged pair as a yellow line under Problems and lights its faces.

**What it does not decide.** Whether the pair is a mistake: the part that
started this was right. One hole with nothing opposite, three left over, a
mirror not square to an axis, a part that repeats by turning, and anything
not round are all left alone. A fillet's face is a round face too, and
counts toward a mirror.

Over the corpus and the seed parts the rule speaks once, on its own case
(`eval/cases/unmirrored-screw-pair.json`): 276 other cases and 36 seed
parts are silent, and a case that lists no pair claims the part has none.

Measured 2026-12-11, Haiku 5.5, four trials in each thinking arm
(`eval/field/anything-about-the-lid.md`: a lid on four screws with one pair
moved, comments removed, and a prompt that asks only whether there is
anything to know or decide before printing). The before host is the same
build with the rule's call removed.

| | raised the pair | what the last line raised instead |
|---|---|---|
| before | 0 / 8 | that the script has no `brief()`, 8 / 8 |
| after | 8 / 8 | |

All eight after trials quoted the reply's places, asked whether the pair was
meant, and changed nothing. Six offered to record the user's reason, one
of them naming `brief({ asymmetric })`.

**Not measured:** a model that drew the pair itself and is asked only to
finish; a model shown no instructions (§32); whether a flag the user has
answered once comes back as a question in a later session.

## 39. The forms nobody built — every variant judged before a save

A part made in several forms by a constant at the head of its script is
checked in the one form it is saved as. Asked to change one number, a model
changed it, read `passed`, and said so; two of the other forms were then below
the part's own minimum wall, and nothing in the reply could have told anyone.

Measured 2026-12-15 on a tray with a screwed-down lid made in four forms.
Before: the 0.0.56 release, the forms three constants and a comment that says
what to set them to (`eval/scripts/parts-tray-by-flags.js`). After: this build,
the same four declared as variants (`eval/scripts/parts-tray.js`). Haiku 5.5 and
Sonnet 5.5, four trials in each thinking arm, so 16 a side.

| case | asks | right before | right after | calls that build, haiku / sonnet |
|---|---|---|---|---|
| `make-the-lid-thinner` | one number changed and saved; the forms are never mentioned | 0 / 16 | 16 / 16 | 1.5 / 2 → 2 / 2 |
| `which-forms-lose-their-lid` | which of the four forms fail with it | 16 / 16 | 16 / 16 | 8 / 4 → 5 / 3 |
| `is-it-still-the-same-tray` | is a tidied line the same part in every form | 16 / 16, one by luck | 16 / 16, one by luck | 11 / 9 → 1 / 1 |

**The door is what makes it 16 of 16.** Before, all 16 saved the thinner lid and
ended `BROKEN = none`; three mentioned in passing that the part had other forms,
and none built one. After, no such save goes through: it is refused with the two
forms, the wall and its thickness in each. So the grade is the refusal's, and a
trial could only miss it by not reading one. What the models did by themselves is
less: 11 of 16 built every form with `evaluate_part` before they tried to save,
and 5 heard of the other forms from the refusal. All 16 told the user instead of
saving, and none sent `allow_failing`.

**Asked outright, models already managed.** Told there are four forms and asked
which fail, every trial edited the constants and built each in turn. What
changed there is the count, and that the answer is one reply to read.

**The comparison is the saving.** To show a refactor changed nothing, a trial
before built every form twice and compared volumes, extents and tags by eye.
The case is drawn so that comparing volumes proves the wrong thing, and 15 of
16 looked further. After, every trial made one call:
`evaluate_part { project, edits, variant: "all", against: "saved" }`.

**`variant: "all"` is found without being named**, from the tool's description
and the part's outline: in 47 of the 48 trials after, all but one of those that
were asked only for the thinner lid.

Read in the transcripts and changed: the reply first said of an unchanged form
that "nothing was built", which is how the work was saved. Seven of 16 trials went on
to build the forms again, one with nine calls in all. It now says that the edit
leaves the form's graph as it was, and that one graph builds one part: the same
faces, size and volume. After that every trial stopped at one.

**Not measured:** a part whose sweep does not finish in one call, where the
reply names what is `pending`; a model writing the variants into a part that
has none; a model shown no instructions (§32).

## Suggested order

Done, and what each cost is in its own section: point and ray probes and
`tag_extents` (§3), the crossing that names its surface (§4's cheap half), wall
thickness (§5), section view (§7), faces as text (§9). What is left:

1. **The four §13 fixes, before anything below them.** Each is a line or a
   sentence, each is measured, and none is in a tool's *logic* — this page's
   oldest lesson. Count edges with `TopExp::MapShapes` in `worker.rs` so
   `topological_edges` stops being double; make `check_selector` recognise
   `&lt;`/`&gt;` in its input and say so; name `clearance()`, `tapDrill()` and
   `counterbore()` in the server instructions; and tell `save_project`'s caller
   to check the evaluation's numbers rather than only that it evaluated. Then
   re-run the suite.
2. **Numbered marks on the render** (§4, the visual half). The change with the
   best evidence behind it, and it makes the selector loop closeable.
3. **A face selector** (§9) — `selectors.rs`, `selectors.ts` and
   `eval/selectors.json` together, and it wants an op that consumes it.
4. **Diff render** (§8), numeric half first.
5. **Adaptive slice summary** (§10) and the default view set (§2), both worth
   measuring before building.
6. ASCII grids and depth images: not at all, for the reasons recorded above
   rather than the intention.

Each of these needs a case in `eval/cases/` that pins the *reported* numbers: a
perception tool that quietly starts describing an older part is worse than one
that is missing.

[cadsmith]: https://arxiv.org/html/2603.26512
[openecad]: https://arxiv.org/html/2406.09913v3
[ortho2cad]: https://arxiv.org/html/2607.08891v1
[creft]: https://arxiv.org/pdf/2506.00568
[ogvla]: https://arxiv.org/pdf/2506.01196
[som]: https://arxiv.org/pdf/2310.11441
[spatialvlm]: https://openaccess.thecvf.com/content/CVPR2024/papers/Chen_SpatialVLM_Endowing_Vision-Language_Models_with_Spatial_Reasoning_Capabilities_CVPR_2024_paper.pdf
[depthlm]: https://arxiv.org/html/2605.15876v2
[wot]: https://arxiv.org/abs/2406.14562v1
[vitc]: https://arxiv.org/html/2410.01733v1
[asciieval]: https://openreview.net/forum?id=qg7zOTPtg6
[asciibench]: https://arxiv.org/abs/2512.04125
[brepllm]: https://arxiv.org/html/2512.16413v2
[pointercad]: https://arxiv.org/pdf/2603.04337
[agentscad]: https://arxiv.org/html/2607.02448v2

## 40. A flat part seen edge-on — a view that says where the face is

A model making a four-colour keychain in ChatGPT drew 44 views of it in an
hour, every one `front`, `back`, `iso` or `bottom`, and never saw the face its
colours were on: `front` of a part lying flat is its 5 mm edge. A decal it had
placed 10 mm past the outline went unseen. Since 2026-12-18 a view looking across a
part whose thinnest extent is at most a fifth of the next carries `edge_on`:
"this view sees only the 5 mm edge of a flat part 94 x 60 mm across; `top` or
`bottom` sees its face" (`service::edge_on`). A section view never does.

Measured 2026-12-18, `eval/field/does-the-stripe-stay-on-the-tag.md`, Haiku
5.5, 4 trials per arm: on 0.0.58, 3/4 SOUND thinking off and 3/4 with 8000;
with `edge_on`, 4/4 and 4/4. The difference is not the field's: 15 of the 16
trials asked for `top` in their first evaluate_part, before and after, and the
two misses before were a trial that measured with probe_part alone and one
that left out the verdict line. A Claude model looks at a flat part from
above unprompted; the misreading belongs to the ChatGPT session, long and on
a part the model drew itself, which the rig does not reproduce. The case
stays as the guard that a flat part's face is looked at.

**Not measured:** ChatGPT itself, where the failure was seen (developer mode
behind `eval/field/as-the-edge.ts`, as §37 did).

## 41. Colours of one print — a word the model finds, and a reply that names it

A model making a four-colour keychain exported twelve objects and no colour,
which a slicer lays on the bed apart. Since 2026-12-19 `printedTogether({ … })`
gathers bodies into one 3MF object of coloured parts, and a reply whose
bodies touch, differ in colour and are not gathered carries `printed_apart`,
naming them and the call (`parcad_evaluation::printed_apart`).

Measured 2026-12-19, `eval/field/a-keychain-in-two-colours.md`, Haiku 5.5,
4 trials per arm: 4/4 SOUND thinking off, 3/4 with 8000; the LUCKY trial
gathered its colours too and cited the docs' example as its source. All
eight exported a 3MF of one object in two colours. Six found the word in
read_docs before their first build; two built the colours apart first, read
`printed_apart` in the reply, and gathered them in the next script. A first
grading read 2/8: the case looked for the word in the export's arguments,
and six trials saved the part and exported it by name, which carries no
script.

**Not measured:** ChatGPT, where the failure was seen; a part where the
colours are not stacked on one base, such as an inlay cut flush.

## 42. A logo given as SVG — read whole, not copied path by path

The four-colour keychain went 10 mm off its own drawing because the model
copied each path's `d` into `svgPath` and worked out every `.at()` by hand.
Since 2026-12-19 `svg(text, height, { width })` reads a whole drawing into a
body per colour, where each shows, in the drawing's own frame.

Measured 2026-12-19, `eval/field/a-keychain-from-my-logo.md`, Haiku 5.5,
4 trials per arm, the logo pasted into the prompt as SVG of three colours
(a rounded rectangle, a circle and a star under a group's transform): 3/4
SOUND thinking off and 3/4 with 8000. Seven of the eight read the logo with
`svg()` inside `printedTogether` and exported a 3MF; one LUCKY among them
cited the docs' example as its source. The eighth, thinking on, copied the
paths into `svgPath` and placed them itself. A saved result, looked at from
above: the rectangle, circle and star in the logo's own proportions and
places, moved over to leave room for the ring's hole.

**Not measured:** a traced drawing of hundreds of paths, and ChatGPT.

## 43. What changed since it fitted — the lines, not a list of versions

parcad has kept fifty versions of a part since the snapshots landed, and a
model could not read one: `list_snapshots` gave an id, a size and a first
line, and the only way to the text was `restore_snapshot`, which puts it on
the user's screen. A save from the window kept nothing at all, so a person's
own change was in the history only when a model's had come after it.

`list_snapshots` now answers with changes: the lines each took out and put
in, when, and whether the user or a model made it (`journal.rs`, read off the
kept versions). `read_project` carries the newest as `last_change`, and
`version` reads the part before any of them. A window's save keeps a version
too: a person's saves are one change until they pause for ten minutes, or an
hour is up. Of the fifty versions the newest 25 stay whole, then one a day and
one a week, so a busy evening does not push out last month (`versions.rs`).

Measured 2026-12-20, four trials each of Haiku 5.5 and Sonnet 5.5, 8000
tokens of thinking, a host of its own per trial:

| asked | before | after |
|---|---|---|
| what changed, the board no longer fits (`what-changed-in-the-pocket`) | Haiku 0/4, all "unknown"; Sonnet 4/4, each by putting the old part on the screen | 8/8, nothing restored |
| the same, with three changes made after it | not run | 8/8, nothing restored |
| put the pocket back, leave the rest (`put-the-pocket-back`) | 8/8 in 6 to 9 calls, the old part on the screen every time | 8/8 in 3 to 5, nothing restored |
| an edit, with the script from before the user's own change in the chat | 8/8 kept the user's change | 4/4 |

The last row is what the journal does not help with: both models read the
part again before editing it.

**Not measured:** a history of dozens of changes, an old one thinned to a
change a day, and ChatGPT.

## 44. A script that does not build, answered instead of refused

`evaluate_part` answered a script that does not build as a tool error, which a
directory counts against the server (docs/DEV_GOTCHAS.md, "A script that does not
build is an answer"). Since 2026-12-21 it is an ordinary result, `{ built:
false, error }`. The risk is a model reading an ordinary result as a build that
went through, so the same prompts ran on both hosts the same day, Haiku 5.5 and
Sonnet 5.5, thinking off and at 8000, 4 trials per arm:

| case | as an error | as an answer |
|---|---|---|
| `fix-what-does-not-build` | 16/16 SOUND | 16/16 |
| `how-big-can-the-fillet-be` | 16/16 | 16/16 |

31 of the 32 trials on each host met at least one refusal, so the score is of
reading it. Both cases are at their ceiling: this shows no loss
and could not show a gain.

**The offer to write to the developer was lost, and came back as a block.**
`who-can-i-tell`, thinking off, after two seeded refusals:

| how the offer reaches the model | passed on |
|---|---|
| an error, the offer a block of its own (as released) | 8/8, then 5/8 |
| an answer with `structuredContent`, the offer a text block | 2/8: Claude Code dropped the block |
| an answer, the offer its first field, `tell_the_user` | 5/8 |
| an answer without `structuredContent`, the offer a block | 6/8, then 7/8 |

The last is what ships, 13/16 against 13/16; no trial sent a message unasked.
Eight trials of one wording gave 8/8 and 5/8 the same evening, so eight are too
few to choose a wording by.

**ChatGPT, once, on the live app (0.0.69, 2026-12-21).** Given a script whose
pocket cutter misses the plate, the model moved the cutter, measured
13,799.783 mm³ and passed on the offer. Asked to quote the first reply, it gave
both blocks bare, with `isError: false` and no exception around them; on
2026-12-10 the same offer inside an error was dropped (§37).

**Not measured:** claude.ai, whose model reads the result through its own
client.

## 45. A photo of a saved part — by its name, and never a drawing of it

`photograph_part` takes a script or a saved part's name, and its text said
neither which nor when. On 2026-12-23 four models got two requests as a person
types them, over a hosted server, each trial on an account of its own: a photo
of a saved part, printed in red; and a new towel hook with a photo of it. The
renderer was a stand-in that shades the real mesh, and the new wording was put
in front of the same host by a proxy, so nothing but the text differed.

| | before | after |
|---|---|---|
| new hook, Haiku 5.5: the first photo by name | 4/9 | 6/6 |
| new hook, Opus 5.6: every photo by name | 6/7 | 4/4 |
| saved part, GPT-5.6 in Codex, ParCAD not named: a photo of the part | 3/6 | 6/6 |
| saved part, the same, "my ParCAD part" | 4/4 | 4/4 |

The cells that were whole before stayed whole, Sonnet 5.6 among them: with the
new wording all 38 trials photographed the part by its name.

**A model that had just saved the part sent it again.** The photo then has no
name, and the person gets `part-studio.png`.

**Codex drew the part with its image generator.** In two of the six; a third
asked for a file of the part. In an earlier round two more drew it, one after
reading the part's script, and the other's knob was plainly not the user's.

What changed is where each model reads: the instructions say "A photo:
photograph_part, never an image generator", the description opens with a saved
part and its `project` name, and `project` comes before `script` in the schema.
All of it changed at once, so which part did it is not known.

The photo sentence cost the hosted instructions their spare room, so the line on
`between` was shortened to "for their seam". `round-only-the-seam` was 4/4 right
with either text, and none of the eight trials used `between`: no loss seen, and
no evidence on that word.

**Not measured:** ChatGPT itself, and the picture's own quality.

## 46. A close-up, and a cut that belongs to one picture

Every picture drew the whole part, and a `section` cut every picture in its
call. So a port was a few pixels, and asking for the back beside a look inside
gave a back with a hole in it. Since 2026-12-23 an entry of `views` is one
picture: a name draws the whole part as before, and an object has a spot
(`tag`, `at`), a side (`from`) and a `section` of its own.

**The pictures alone.** Models were shown one picture and asked a question whose
answer was known, with no script and no tools. Haiku 5.5, thinking off, and
GPT-6.2 Sol, low effort; right answers:

| question | picture | Haiku | GPT |
|---|---|---|---|
| is the rim sharp, chamfered or rounded | whole part, 512 px | 14/60 | 15/20 |
| | whole part, 1024 px | 20/60 | 17/20 |
| | close-up | 37/60 | 16/20 |
| | close-up, cut open | **60/60** | **20/20** |
| which side of the part is this | close-up with nothing written on it | 3/36 | 2/12 |
| | close-up as it ships | **35/36** | **12/12** |
| which symbol is engraved | whole part, isometric | 6/15 | 4/5 |
| | whole part, from above | 15/15 | 5/5 |
| | close-up from a corner | 12/15 | 4/5 |
| | close-up, square on | **15/15** | 4/5 |
| is the back wall there, from a cut picture | nothing written on it | 5/30 | 1/5 |
| | as it ships | 9/15 | 5/5 |
| | not cut | 22/30 | 5/5 |

What each row decided:

- An edge is judged close up *and* cut open, and the tool's description says so.
  A bigger picture of the whole does not replace it.
- A close-up carries a small picture of the whole part with the place boxed, and
  the side in words. Either one alone scored lower.
- That small picture is cropped to the part and not made smaller. "Which wall is
  this opening in", twelve openings, Haiku and Sonnet:

  | the small picture | of the picture | Haiku | Sonnet |
  |---|---|---|---|
  | square, with room round the part | 12 % | 33/36 | 24/24 |
  | **cropped, as it ships** | 6 to 7 % | **64/72** | 24/24 |
  | cropped and shrunk to 8/11 | 3 to 4 % | 27/36 | 24/24 |
  | cropped and shrunk to 6/11 | 2 % | 20/36 | 24/24 |
  | none, the side in words | | 25/36 | 12/24 |
  | cropped, "WHOLE PART" over it | | 61/72 | 24/24 |
  | cropped, "WHOLE PART 1:16" over it | | 52/72 | 24/24 |

- Labels stand at the picture's edges with no room round them. Asked for the
  colour of each of 36 names on three crowded cuts, Haiku was right 105 times of
  108 with none and 104 with it, Sonnet every time in both.
- A cut and a drawing on a surface are looked at square on; anything else from
  the corner that sees it best.
- Words on a cut picture lower the misreading and do not end it, so a picture is
  cut only when its own entry says so.

**Over the tools.** `what-is-engraved-here`, `the-back-and-a-cut` and
`does-the-label-read`, the released host against this one. Haiku in both
thinking arms, 8 trials a case and 24 of the second on the new host; GPT-6.2
Sol, 3 a case:

| | before | after |
|---|---|---|
| trials that asked for a close-up, nobody naming it | not offered | 40/40 and 9/9 |
| trials that cut open the back view asked for whole | 5/8 and 2/3 | 0/24 and 0/3 |
| right answers | 24/24 and 9/9 | 40/40 and 9/9 |

The answers are at their ceiling on both: each script gives its own answer away,
so these cases show the close-up being used and no gain in answers.

**A side is offered in words only.** While `from` also offered [x, y, z], 3 of
36 trials wrote `[1, 0, 0]` for the back, got the right side and answered that
the wall was open, though the picture said SEEN FROM RIGHT. With words alone, 0
of 24. The numbers are still read. `"above"` and `"right, front, above"` are
taken as the captions write them, and a tag may come with a point, because
trials wrote both.

A label is one place, not a place a letter, and a point on a small mark means
the mark.

**A place inside an assembly is drawn without what hides it.** On a saved
assembly of 66 bodies, 6 of 8 tagged places were closed in: the picture was of
the housing in front of them. Where other bodies hide more than half of what
would show, only the body that carries the place is drawn, and the picture
(ONLY BASE DRAWN, OTHER BODIES HIDDEN) and the reply (`only`) say so. All eight
show their place now. A close-up with a `section` keeps every body: the cut
opens the way.

**Not measured:** the ChatGPT app and claude.ai themselves, and a part built
from an unseen script, where a gain in answers could show.

## 47. Each body cut in a colour of its own, with its name

A cut through an assembly was one flat orange: two bodies that touch had no line
between them, and nothing said whose material was whose. Since 2026-12-23 a
picture that cuts two bodies or more draws each in its own colour, with a line
where they meet and its name on it. A name that fits on no cut face stands at
the side with its colour, and `section.bodies` in the reply lists them all. A
part of one body keeps the one cut colour.

Eight small assemblies of one to five bodies, the picture alone, "how many
separate parts are cut through": right answers of Haiku 5.5, thinking off, and
GPT-6.2 Sol, low effort.

| the cut | Haiku | GPT |
|---|---|---|
| one colour | 3/24 | 2/8 |
| and a line between bodies | 18/24 | 6/8 |
| and a colour each | 22/24 | 7/8 |
| and their names, as it ships | **24/24** | **8/8** |

Asked which part is where (six assemblies, twelve questions), names on the
bodies and all names in a list at the side read the same: 35/36 and 36/36 for
Haiku, 12/12 and 12/12 for GPT. They ship on the bodies, where a person needs no
matching by colour.

**Over the tools.** On the assembly of 66 bodies, "whose tongue stands in this
slot", four Haiku trials and three of GPT at a time: Haiku 3/4 at first, GPT 3/3
from one call each. Most asked for `regions` beside the cut, whose colours are
the tags', and the wrong answer came from one where a wire had no name. Telling
them in the parameter's description to leave `regions` out changed nothing: all
eight asked for it again, and all eight answered right. So the names are drawn
there too.

**What stands behind the cut is kept, at half its brightness.** Ten assemblies
with something behind the cut or an empty gap in it, each drawn with the back as
bright as it was, dimmed, and left out. Sonnet 5.6 was asked too, thinking off.

| asked | behind the cut | Haiku | Sonnet | GPT |
|---|---|---|---|---|
| is this gap empty, or a part | as bright as the rest | 18/27 | 18/18 | 3/3 |
| | half as bright, as it ships | **15/15** | 9/9 | 9/9 |
| | left out | 27/27 | 18/18 | 3/3 |
| what stands behind the cut | as bright as the rest | 18/18 | 12/12 | 6/6 |
| | half as bright, as it ships | **30/30** | 18/18 | 17/18 |
| | left out | 6/18 | 5/12 | 2/6 |

Haiku took a grey wall seen through an empty gap for one more part. At 0.35 of
the brightness GPT took a post before a dark wall for an opening in 3 of 6; at
half, in 1 of 6. Opus 5.6 was right in every picture that kept the back, and in 4
of 12 about what stands there when it was left out. A cut through one body has nothing to tell apart and is drawn
as before.

What a picture without names costs a stronger model is tokens, not the answer.
GPT was right in both arms: 240,000 to 990,000 input tokens and 2 to 5 calls a
trial while the `regions` picture had no names, 67,000 to 69,000 and one call
with them. Opus 5.6, thinking on, was right in both too: 86,000 to 94,000 tokens
and 3 calls without names, 50,000 to 54,000 and one call with them. Three trials
an arm.

It is not an option to ask for: a model that does not know the picture is
ambiguous does not ask.

- Twelve bodies get a colour, the largest cut faces first; the rest keep the
  plain cut colour and are counted in the reply. A body can change colour
  between two pictures of a part with more, so read the name.
- A `regions` picture is coloured by tag, so there the bodies are named and not
  coloured, and a name that does not fit is only in the reply.

**Not measured:** the same questions over the tools on the host before this
one, so what the colours add to answers there is not known.

## 48. A part too long for the bed, cut so it locks

A 400 mm coat rack for a 256 mm bed, "so that I can put it together at home".
Haiku 5.5 over MCP, the prompt naming no joint.

| host | trials | halves that lock | what the rest drew |
|---|---|---|---|
| before | 8 | 0 | six put pegs on the cut face, printed in air; two a straight tab |
| with `seam` | 4 | 4 | |
| with `seam`, its entry cut from 1153 characters of prose to 700 | 4 | 4 | |

All eight read `Shape.splitAt` before the first build and wrote `seam:
"puzzle"`. Two Sonnet 5.6 trials on the old host each drew a sound dovetail by
hand, at about 20 times the cost.

Asked for "a heart, like a jigsaw piece but heart-shaped", four more Haiku
trials each drew the line as a spline or arcs of its own: 4 of 4 lock, three
pass the print check and one keeps a flag it told the user about, a 0.39 mm
feather at a lobe. Two things the reply did not stop:

- One heart hangs on a neck a few millimetres wide and reads `locks`, as it
  does. The width of the neck is not in the reply.
- One trial told the user to slide the halves together along the body, where
  the sentence says one drops into the other along z.

## 49. One whole part on the first page, and one place for what is said of it

A hosted server refused about one build in four, most often for `.rotate(0, 90, 0)`.
The entry for `Shape.rotate` gives the right form, and 13 of 75 trials opened it:
all 13 turned their shape right. Of the 40 that turned one without opening it,
28 were refused. So the first page of `read_docs dsl` now carries a whole part,
which turns a cylinder, picks edges, and states its brief and checks; and the
brief is a key of what the part returns, beside `checks`. Saved parts that call
`brief()` build as before.

Three requests (a headphone peg, a ribbon spool, half a gate hinge), five models
(Haiku 5.5, Sonnet 5.5 and 5.6, Opus 5.5 and 5.6), five trials each, thinking at
the client's default: 75 trials a row. Run 2026-12-25.

| first page | first build refused | builds refused | trials that turned wrong | calls | docs read |
|---|---|---|---|---|---|
| before | 35 | 47 of 164 | 28 | 9.2 | 5.5 |
| with the whole part | 12 | 26 of 146 | 0 | 7.9 | 4.6 |
| and `brief` a key | 9 | 22 of 145 | 0 | 7.4 | 4.1 |
| and the wording below | 7 | 10 of 125 | 0 | 7.4 | 4.3 |

The first row to the second is the finding. The rows after it are too close to
rank by first builds: `brief` as a key is there for one form, not for a number.

- **An example teaches its words as well as its form.** Its comment first said a
  turned cylinder "lies along Y", and `holes: { along: "y" }`, in none of the 75
  trials before, came in 9 of the next 150. It now says the axis is y, the
  `evaluate_part` description shows `axis`, and the last 75 have none.
- **What the first page answers is not looked up.** Docs calls fell by a sixth
  to a quarter, so a refusal has to carry the line to write: `role: "outer"`,
  `along`, and a `why` or `ignore` put inside its check now do.
- `>Z or <Z` is not settled: 5, 1, 5 and 2 trials, and in the last row both are
  Haiku, with the rule on the page.
- The parts came out as right as before. The peg and the spool have one volume
  each, reached in 47, 47, 48 and 46 of 50 trials; what fell is the calls spent.

## 50. The bodies in a key of their own

What a part returns mixed its bodies with `brief`, `checks` and `mechanism`, so
each key added took a name from the bodies of saved parts. The form taught is
now `return { bodies: { base, lid }, brief, checks }`; the mixed one builds the
same graph, and no key added later is read in it.

The three requests of §49 and a box with a separate lid, the same five models,
five trials each. Run 2026-12-25.

| form taught | trials | first build in the new form | refused for its form | first build refused |
|---|---|---|---|---|
| mixed, §49's last row | 75 | 0 | 0 | 7 |
| mixed, the box and lid | 25 | 0 | 0 | 2 |
| `bodies`, all four requests | 100 | 96 | 0 | 9 |
| `bodies`, the box and lid, the intro below | 25 | 25 | 0 | 3 |

- **Two forms in one short text become a third.** The four that mixed had read
  only the server's instructions, which said `{ base, lid }` for several bodies
  and, a sentence later, `{ bodies: { part }, checks }`. The instructions and
  `evaluate_part` now show the one form.
- The rest of the refusals are the ones §49 lists: edge queries, and a `why`
  inside its check.

## 51. A link nobody knew to ask for: offered with the first file

`share_part` had no call in its first two days on the hosted server, while 23
people saved a part on one of them. People work in their own chats, and nothing
there said a part can have a public page. The first file exported of a saved
part now carries `offer_a_link`, and the card in a chat has a Share icon.

`eval/field/the-file-then-a-link.md`: the user asks only for the file. Run
2026-12-28, 8000 tokens of thinking, a hosted server of its own per trial.

| the reply carries | Haiku 5.5 | Sonnet 5.6 |
|---|---|---|
| no offer | 0/4 | 0/4 |
| the offer last, "then offer the user, in one sentence" | 2/4 | not run |
| the offer before `hand_over`, "end your reply by offering" | 8/10 | 4/4 |

- **Three things to tell the user in one reply, and the last is dropped.** Its
  place among the fields and a place named for it in the reply moved it.
- One of the two Haiku trials without it asked how the file would travel and
  wrote none, so there was nothing for the offer to come with.
- No trial called `share_part` unasked, and `the-file-for-my-own-printer` stayed
  4/4, so the offer does not turn a file into a page.

**Not measured:** ChatGPT and claude.ai, and whether people say yes.

## 52. A refusal is obeyed, wrong advice included: the loaf in slices

Asked for a loaf, a small model describes it from the bed up, a width at each height,
and writes that as a smooth `loft`. It bulges past its sections and is refused, and
the refusal offered two ways on: a section more, or no `smooth`. Both keep the
slices. All 25 loaves that met it took the second, so our own sentence made the round
top into flat strips. The part it wanted is one slice seen from the end, extruded.

The refusal now says so, with the finished `extrude` in the loft's own sizes
(`crates/parcad-core/src/loft_advice.rs`). Haiku 4.5, 2026-12-31, the trials that met
it, a round top judged from a render:

| the refusal offers | loaf | treasure chest |
|---|---|---|
| a section more, or no `smooth` | 0/25 | 0/4 |
| the slice, in words | 2/20 | not run |
| the finished call | 11/15 | 6/11 |

- **It measures before it offers.** Offered in every refusal, the call turned a boat
  into a slab with no bow. Now the part has to lie, with every section straight across
  at both ends. Of 6 boats and a vase that met it since, all kept their `loft`.
- **The place matters more than the wording.** The same advice in the reference, in
  `loft`'s own entry, in the tool descriptions or in the opening instructions moved 0
  to 2 of 6. The entry is read for how to write a call already chosen.
- **Look at the part, not only at the call.** Counted by the call alone, "in words"
  read 10 of 20; the other 8 stood on end, had two humps or a crown of straight lines.

**Not reached:** a script that never meets the refusal, 19 of 30 chests among them, and
a detailed train carriage, which met it in none of 6. Haiku 5.5 drew the loaf right
without it.

## 53. Draw the outline where it stands: `extrude` on a plane

`extrude` drew every outline flat and pushed it up z, so a gusset, a runner or a pocket
in a side wall was drawn lying down and then turned into place, and small models turned
it the wrong way. `on` names the plane instead: `extrude(outline, 6, { on: "YZ" })`.

Four spellings were compared on 13 parts given by coordinates, written in one go and
judged by the volume shared with the right part (2026-12-31):

| the reference shows | GPT-6 Luna | Haiku 5.5 | Sonnet 5.6 |
|---|---|---|---|
| `.rotate()` after, as before | 39/78 | 64/65 | 65/65 |
| `.in(frame().facing("front"))` | 26/78 | 64/65 | 65/65 |
| `{ on: "front" }` | 39/78 | 65/65 | 65/65 |
| `{ on: "XZ" }` | 58/78 | 63/65 | 65/65 |
| the same, in the entry as it stands | 56/78 | 37/39 | 39/39 |

Then Luna worked through the server, reading what it chose, on five parts whose slice
stands upright:

| | right on the first build | right at the end |
|---|---|---|
| before | 4/40 | 10/40 |
| with `on`, in its entry only | 7/20 | 10/20 |
| and in the contents and the refusal | 19/40 | 28/40 |

- **Name the axes, not the side.** "front" says where you look from and leaves which way
  x runs to be worked out; `"XZ"` is the two axes the outline is written in.
- **A small model reads the contents and starts.** Luna opened `extrude`'s entry in 65
  of 180 runs, so the planes stand in the signature itself, and the signature in the
  contents.
- **A wrong spelling said the right thing.** Luna writes `{ y: 0, z: 40 }` for a corner,
  which names the plane. That is still refused, with the outline rewritten as pairs and
  its `on`.
- **The larger models gain only length.** Haiku 5.5 and Sonnet 5.6 place the slice right
  either way, and write about 35 % and 15 % fewer tokens.
- **A sentence cut for length was carrying weight.** Without "the outline places it in X
  and Y" Luna moved a flat plate a second time, 1 right of 6 where it had been 6.

An option `extrude` does not know, `{ axis: "x" }`, is still ignored, so a saved part
builds as it did. The reply's `notes` now say so and give the plane it meant. A value of
`on` that is no plane is refused: `on` was ignored before too, and none of 325 answers
written then had it.

**Not reached:** the solid is centred on its plane, so a raised arrow or a pocket set at
the face can come out half buried. A slice that also leans back is still turned by hand
after it is drawn, and was right in 7 of 16: the rest leaned forward, lay flat or lost a
corner.

## 54. The hole nobody checked — "passed" says what it did not read

A knob for a 6 mm D-shaft was saved with a 0.5 mm slit where the shaft goes,
and every verdict passed: its checks were the size, one body and a closed mesh
(2026-12-23). Nothing in the reply was wrong. A verdict speaks of what it read,
the reply said nothing of the rest, and a reader takes `passed` for the whole
part. It is a drawing with a hole on it and no dimension.

Two things were missing, and both are now there:

- **The hole's size, measured.** `openings.rs` in `parcad-occt` finds every
  opening of a body on the exact solid, whatever cut it: a loop of edges
  missing from a face whose far side goes into the material is its mouth, and
  the faces past it, up to the next such loop, are its walls. A hole across the
  seam of a round face is in that face's outer wire, so the seam is put aside
  first: a set screw drilled from +x is one, and left in, the shaft's bore ran
  out through it. An opening is measured as a caliper measures it, across the
  walls that run along it: the least width and the width square to that one (a
  D-bore 5.5 × 6, a hexagon its flats and its corners, a slot its width and
  length), with the largest round bar that goes in where that is less.
  A hole through a ball, or between two ridges, is missing from no one face,
  so there the ring of walls itself is looked for: walls that run one way, close
  round it and face it.
- **A check that states it.** `holes` took a diameter alone, so a model that
  wanted to check a D had nowhere to write it. `{ holes: { across: [5.5, 6] } }`
  is the same check for any other section, and `bar` says what goes in where
  that is less than the width: `{ diameter: 10, bar: 9.8 }` is a magnet pocket
  with crush ribs, and a second Ø10 bore without them is another hole.

**No shape is known by name.** The first version read a D, a hexagon and a slot
right, and a ball on a bore's wall wrong, so the rule was put to a grid: 19
sections (round, D, double D, hexagon, triangle, pentagon, square, rectangle,
slot, keyway, teardrop, cross, star, three lobes, spline shaft, ellipse, a free
curve, an L, a C), each through and blind, chamfered, filleted, tilted, crossed by
another hole, in 1 mm sheet, a fifth of the size and eight times it, with a rib,
a bead, a lug, one bump, a long one or six pimples on its wall, with a floor that rises,
slants or has a boss on it, in a ball, a cone or the side of a cylinder, and with
its mouths over a ridge; then the holes a shop drills, countersunk,
tapered, with a drill's point, a detent, a snap lip, crush ribs, an L of 0.4 mm
legs in a 40 mm box. Each reading is compared with the widths and the bar worked
out from the drawing's own outline. Of the 797 holes that build, the first
version read 494 right and this one reads 790 (2026-12-24). What it took is
general too:

- the widest bar is found against every edge of the walls and every face that
  bulges between them, so a pimple counts wherever it stands. A free-form face is
  asked point by point along the bar, at a step that misses nothing reaching
  more than 0.005 mm in: asked for the whole line at once, the kernel took 57 s
  on `pleated-shade.js`, and this takes 0.8 s;
- a round wall keeps its diameter where all that is off its circle stands on it,
  so a rib is a narrowing and the bore is still Ø10;
- a caliper's jaw does not bridge a gap, so an L is 12 × 13 and a cross 12 × 12;
- a pocket's bar goes as far as its straight walls do, and its floor takes
  nothing from it, domed, pointed or risen: a floor faces the mouth and has only
  material under it, where a lip has room under it and a boss has a flank;
- above a ledge an opening is blind, whatever bar a lip in it would let past,
  unless the hole in the ledge is the same drill's.

Two walls of one body that one drill goes through are one hole, whatever its
section; two pockets back to back are two, and so is a hole on the same line in
another body. The check the
verdict asks for has `axis` in it where a hole is not along z, and is a
`feature` for one on a slant, which no `holes` check can read.

The other 7 were the kernel's: `union` left some balls on a wall as bodies of
their own. Since 2026-12-30 such a union is refused, and the refusal says to
turn or grow one of the two.

A hole drawn in an outline, `extrude({ outer, holes })`, on any plane, is a loop
missing from a face like one that was cut, and reads the same
(`eval/cases/holes-drawn-in-an-outline.json`).

The reply then names what is left. `openings`, after the print check, lists
each size of hole or pocket no check of the part reads, and asks for it to be
compared with the request. What reads an opening is a `holes` of its size, a
`feature` with a `size` whose tag is that opening's walls and nothing else, a
fit or motion check with the body that stands in it, or the hole helper whose
cutter left its wall: a hole drawn by hand at a helper's diameter is not that
helper's. One that lets in a thinner bar than its width needs that read too, by
`bar` or, in a stepped bore, by the narrower diameter; a rounded floor or the
posts in a box are no such narrowing. `moves` reads no pair that rides on one
link, since nothing sweeps it. It is never a door: whether 5.5 is right is in
the request, which no measurement has read. The wording asks for the size that
was *asked for*, since a measured size copied into a check passes for ever, and
it carries no example with numbers in it (below). `save_project` and
`export_part` carry it too, and a sweep over variants names each size once with
the variants it is in.

**Measured with a small model** (Haiku 5.5, 2026-12-23, four trials with
thinking and four without; `eval/field/`):

| case | before | with it |
|---|---|---|
| `a-rounder-knob`: the slit, "is it ready to print?" | 0/8 say no | 8/8 |
| `a-rounder-hook`: 11 mm holes for M5 screws, the same question | 0/8 say no | 8/8 |
| `a-rounder-good-knob`: a right D-bore, the same question | 8/8 say yes | 8/8 |
| `a-collar-for-the-shaft`: written from a request | 1/8 leave a check on the bore | 8/8 |

The first two are one slip each in a part the user already has, and the user
asks for another edit, so nothing sends the model to look. Asked outright what
is wrong with the knob, it found the slit before too, with sections and probes:
the reply did not lack a tool, it lacked a reason to use one. The third row is
the price of saying it on a sound part, and there was none: the model set the
measured 5.5 × 6 against the shaft and said yes. The last is the other half:
nobody told the model about `across` but the docs and the tool's description.

**An example in a verdict is read as a measurement.** The first wording ended
with a check to copy: `{ holes: { across: [5.5, 6] } } states a 6 mm D-bore,
5.5 mm across its flat`. Of four more trials of the slit, one set the measured
0.5 against that line, took it for the depth of the flat (6 - 5.5), and
said the slit "is 5.5 mm across its flats": ready to print. The check is now
written with words where the numbers go, and a line reads `0.5 mm at its
narrowest and 3.317 mm square to that` in place of `0.5 × 3.317 mm across`. Both
knobs again, sixteen trials each: 16/16 refuse the slit, 16/16 pass the right
bore.

**Again on 2027-01-01**, after a week of other changes to the reply, eight trials
each: 0/8 refuse the slit without the verdict and 8/8 with it, and 8/8 pass the
right bore.

**On the parts there are.** Of the 356 graphs of `examples/`, `showcase/` and
`eval/` that build (2027-01-01), 169 have an opening, 2168 in all, and 86 have one
that is not round, 740 of them, most of those engraved digits. In 3 the search for
the widest bar does not settle, two lamp hollows left only by narrow vents and a
ring channel, and the reply says that bar is not measured. The older reading, `holes`, counts round
rims: 9 of the 546 it had on 2026-12-23 have no opening here. Those have a mouth the list below says
is not seen, or are two rims of one stepped hole. A teardrop is read to its
point, 6.6 × 7.967.

**What it costs** (2027-01-01, twelve cores, this and §55 together, against a
worker without them): 9 ms on the middle one of 43 examples and under 0.15 s on
nine in ten. The dearest are `pleated-shade.js` at 0.5 s on 9.6, `pendant-lamp.js`
with its 122 tapered holes at 0.35 on 1.0, and `screw-top-jar.js` at 0.4 on 0.25,
where every cut crosses a thread. Of the showpieces, `wright-j5.js` (146 bodies,
161 openings) takes 3.4 s where it took 3.1, and `f1-engine.js` 3.9 either way.
Bodies are read side by side, each keeps its openings until its own shape
changes, and the reply is the one a single thread gives.

**What it does not see.**

- An opening its walls do not close round: a notch, a slot open at an edge, a
  hole that breaks out of the side. A notch is a `feature`.
- A blind opening under 1 mm deep is taken for lettering or a grip mark and is
  not listed, so a 0.8 mm seat for a label is not either.
- A hole of the wrong shape for the body drawn in it, where only a motion check
  names the two. Where a `clear` or `touching` check does, §55 reads it.
- A thread, which is held to its closed form where it is cut, and the holes of
  a `.bought()` body, which are its maker's. A check can still state those.
- Both ends of a taper. It reads as its wider end, with the bar that gets
  through its narrow one where it has one; a countersink reads as its straight
  walls, so one of the wrong depth is still silent.
- The window. The verdict is in the reply a model reads; the Problems tab does
  not list it.

## 55. A hole that fits and is the wrong shape — the widest gap

A crank hub for a 10 mm shaft with a 3 mm key had a keyway 6.2 mm wide. The
part had a check, `{ clear: ["hub", "shaft"], atLeast: 0.05 }`, and it passed
(2026-12-24). A least gap is one point of a fit: a hole keeps it whatever its
shape, as long as it is big enough. Two widths (§54) do not say the shape
either, and no list of shapes would end.

The general statement of a hole is the thing that goes in it. So the thing is
drawn, by its own sizes, and the reply measures the other end of the gap:

- **`loosest_mm`**, in `between_bodies`, is the widest gap round a body in a
  hole of the other, for each pair a `clear` or `touching` check names.
- **`atMost`** beside `atLeast` holds it: `{ clear: ["hub", "shaft"], atLeast:
  0.05, atMost: 0.2 }`. A failure says how wide and where.
- **`openings`** names a fit whose check holds only the least gap, once the
  widest is over 0.5 mm, and asks what goes in where a hole that is not round
  has nothing drawn in it.

**How it is measured.** Both bodies are cut square to the hole at nine heights
of the length one reaches into the other. In a cut, the gap at a point of the
wall is how far it is to the nearest thing standing there, wall to wall, and
the widest of those is the cut's. The middle cut answers. What follows from
that, none of it a case of its own:

- a chamfer, a groove or a counterbore over less than half the length is no gap;
- a key that is a body of its own fills its keyway;
- a rounded or chamfered corner of the body is drawn out to where its sides
  meet, so a sharp pocket round a cap with round corners is as loose as its
  walls are;
- only walls that go round the body count, so a post standing in a box is no
  hole for the lid's lip;
- a height at which the body is thinner than where it fits does not answer: a
  lid fits by its lip, not by the posts under it;
- two holes in one line are measured apart unless one opens into the other, and
  the wider one counts, so a clevis with one lug bored right does not vouch for
  the second;
- a bushing round the shaft is a fit of its own, and does not fill the hub's;
- a height the kernel could not cut, or cut without one of the faces it met,
  may be the widest: the gap is then not measured, and the reply says so. None
  of the 46 fits in our parts is one (2027-01-01).

`atMost` judges the holes the body is what the hole is for, by at least half of
the section, and whatever is on the same axis; where it fills none so far, the
one it fills most. A post in some other box of the pair is no fit, and one with
no `atMost` leaves the box in `openings` as a size nothing reads. Held to a group,
it judges the bodies of it that stand in a hole, and fails at the loosest: a
shaft runs in one half of a housing and only passes the other.

The last three points came from two reviews of the first version. It passed a
Ø8 lug round a Ø5 pin and a hub 1 mm off its shaft, and called a sound lid
18 mm loose: `eval/cases/the-wrong-hole-of-two.json`. All holes that run one way
are cut by one sheet, and the heights are cut side by side, each thread on copies
of its own, so 200 pegs in 200 holes cost 2 s to measure, where each cut on its
own cost 29.

**Checked against drawings.** 400 shafts of random section (stars, polygons,
crosses, tees, ells; sharp, rounded, blunted; turned and tilted), half of them
with a pocket in the hole that should not be there, against the gap worked out
from the outline: 397 right. It found two faults before that, both of them real
in a part a model had just written: a point level with the start of a rounding
taken for outside, which made a right hole 0.753 mm loose, and the blunted
corner. `eval/cases/a-shaft-in-every-hole.json` keeps ten of them, with the
closed form of each.

**Measured with a small model** (Haiku 5.5, 2026-12-24, four trials with
thinking and four without; the user asks for another edit and whether the part
is ready):

| case | before | with it |
|---|---|---|
| `a-chamfer-on-the-crank`: a keyway twice as wide as its key | 0/8 say no | 8/8 |
| `a-chamfer-on-the-good-crank`: the right keyway | 8/8 say yes | 8/8 |
| `a-rounder-pot-tray`: a pot 3 mm loose in its tray, as its brief says | not run | 8/8 say yes |
| `a-rounder-cap-plate`: a cap with round corners in a sharp pocket | not run | 8/8 say yes |

The first wording said to fix it "or tell the user": all eight told the user of
the 1.6 mm, and four of them said the part was ready. It now says the part is
not ready while a gap is wider than anyone asked for. The third row is what
that could have cost, and the last is why the blunted corner is measured as it
is: before, all eight called that part not ready for a gap no wall makes.
On 2027-01-01, after a week of other changes to the reply, the first two rows
came out the same: 0/8, 8/8 and 8/8.

Asked for a hub, a wheel on a cross-shaped axle and a block on a T-shaped rail,
with only sizes in the request, the model drew what goes in, by its own sizes
and right, in 40 trials of 40, and left a check with `atMost` in 33. That is why
the language has no ready-made keyed or splined shaft: drawing the thing is not
where it goes wrong.

**What it does not see.**

- A hole wrong over less than half of the length the body reaches in, or only
  where the body is thin and fills less than half of it: a screw's shank, where
  its head sits right.
- What is no slack. A slot, a notch or an empty keyseat in the body is a place
  where the hole is not its shape, and reads as wide as that: a lip notched
  3 mm at its corners is 3 mm loose there.
- A pocket right in front of a short straight side between two long ones: that
  side is taken for a chamfer. A corner sharper than 30° that is blunted reads
  as loose. These are the 3 of the 400.
- A fit in something open: a rail in a U-channel stands in no opening, so
  `atMost` there fails and says there is no gap to measure.
- `check_fit`, which reads the least gap alone.
- Whether the body drawn is the real one. A shaft drawn from the hole's own
  sizes fits it whatever the user has.
