# Placing one shape against another: research thread (2026-12-13)

Measured 2026-12-12: a local 35B model building a phone
stand spent 6.5 of its 13 minutes on 440 decimal numbers and about a hundred
sin, cos and tan, to put a tilted panel and a phone where the base already says
they go. This note follows the question by steps, each tied to what lands. The
durable rules go to the doc comments in `app/src/dsl.ts`; this is the evidence.

## Where it stands

| step | what | result |
|---|---|---|
| 1 | prior art | frames are a value; one verb consumes them; CadQuery's x rule is the standard; nobody has "tilt about this edge" in one call |
| 2 | the premise, on Claude models | every model right on every placement; the cost is thinking and hand-typed decimals, not wrong parts |
| 3 | design | A: a frame on a face, and `shape.in(frame)` (shown beside a mate and a pivot form, and chosen) |
| 4 | built | `face`, `frame()`, `frame(x, y, z)`, `Frame.at/edge/tilt/turn/flip`, `in`; text takes a frame in `on` |
| 4b | after | Sonnet and Opus use frames when they read of them (exact, no faster); Haiku reads the pointer and keeps its trig |
| 5 | a user's desk controller | its agent's own frame helpers rewritten with two frames: the same part, 395 measured fields; on an edit, the cost is reading and building the part, not placing |
| 6 | tier 2 | frames read off built faces: built 2026-12-21 as `FrameRef`, a graph feature |
| 7 | our own 609 parts | half of them stand one thing on another; tilts are 3 %: anchors and a pivot added |
| 8 | twenty real parts rewritten | 20/20 identical, twice; half sizes 63 → 14, placement trig 14 → 0; gaps found and closed |
| 9 | the way back | `toLocal`, `toWorld`, `reach`; the desk controller's world-to-deck trig 16 → 2 terms, every body unchanged; Sonnet reaches for `reach` 12/12, Haiku 0/8 |

## Step 1: prior art

Read in the projects' docs and source (all permissive or proprietary; nothing
was copied, the useful parts are small rules reimplemented from their
description).

| system | what a model writes | what it still computes | licence |
|---|---|---|---|
| CadQuery | `.faces(">Z").workplane()` then builds in that plane; `.transformed(rotate, offset)` | the pivot of a tilt (rotation is about the plane's origin), offsets from anything but the origin; `centerOption` defaults to the projected origin, not the face centre | Apache-2.0 |
| CadQuery assembly | `constrain("a@faces@<Z", "b@faces@<Z", "Axis")`, solved | spin about the mating axis is left free | Apache-2.0 |
| build123d | `Plane(face) * shape`, `Plane.offset/rotated/shift_origin`, joints `a.joints["j"].attach(b.joints["k"])` | the joint's `Location` on its part, by hand; `Plane(face)` takes the kernel surface's own x | Apache-2.0 |
| OpenSCAD | `translate/rotate/multmatrix` | everything | GPL family |
| BOSL2 | `attach(TOP, BOT)`, `position()`, `align()`; anchors `TOP+LEFT`; `spin=`, `orient=` | a tilt about an anchor is a plain `xrot` on the child | BSD-2-Clause |
| Onshape | mate connectors (inferred on faces, edges, vertices) + mates | nothing for inferred ones; flip and 90° reorient as discrete controls | proprietary |
| Fusion | joint origins (snap points) + joints, as-built joints | offsets and angles typed in the dialog | proprietary |
| SolidWorks | mates between entities (coincident, concentric, distance, angle) | which entities; spin left free until a second mate | proprietary |
| Zoo KCL | `startSketchOn(solid, face = END)`, tagged faces, `planeOf` | everything outside sketching on a tagged face; `planeOf`'s x is undocumented | MIT (repo) |
| Replicad | `makePlaneFromFace`, `sketchOnFace` (CadQuery's x rule, line for line) | like CadQuery | MIT |

What it says for ParCAD:

- **A frame is a value** (origin, z, x), and one of two verbs consumes it:
  work in A's frame (CadQuery, `Plane * shape`, KCL) or move B so its frame
  meets A's (BOSL2 `attach`, joints, mates).
- **The in-plane axis needs a rule, stated once.** CadQuery's (copied by
  Replicad) is the de facto standard: x = world Z × normal, +X on a level face.
- **Tilt about an edge is in nobody's API as one expression.** That is the
  phone stand, so here it is a choice, not a copy.
- **History beats position for naming faces** (KCL's `END`, tags): that is
  tier 2, where ParCAD's `made_by` provenance already exists.

## Step 2: the premise, measured

Three cases first (`eval/field/lean-the-phone-on-the-stand.md`,
`a-post-square-to-the-slope.md`, `a-hole-square-to-the-wall.md`), then, after
a request for harder parts and more models than Haiku, one shaped like a user's desk controller
(`the-knob-on-the-tilted-deck.md`: a deck tilted 12°, a knob square to it,
three keys on it, a board 8 mm under it turned 30° about the knob's axis).
Each answer is a closed form, and each trial's last script was rebuilt and its
placements held to those forms, not only its verdict line. Claude Code
2.1.3xx, 3 trials per arm, both thinking arms (Haiku 5.5 thinks in the "0" arm
too: 5–13K thinking tokens).

Before (2026-12-13, ParCAD at 9b565ae8, the current DSL):

| model | case | SOUND | median s | median thinking tokens | placements exact |
|---|---|---|---|---|---|
| Haiku 5.5 | phone | 6/6 | 59 | 10.6K | 4/6 (2 hand-typed decimals: 0.000 mm interference, a line contact) |
| | post | 5/6 | 33 | 5.0K | 6/6 |
| | hole | 6/6 | 52 | 8.9K | 6/6 |
| | deck | 6/6 | 64 | 11.0K | 6/6 |
| Sonnet 5.5 | phone | 6/6 | 50 | 4.1K | 6/6 |
| | post | 6/6 | 23 | 1.4K | 6/6 |
| | hole | 5/6 | 37 | 3.1K | 6/6 |
| | deck | 6/6 | 41 | 3.4K | 6/6 |
| Opus 5.5 | phone | 6/6 | 67 | 2.6K | 6/6 |
| | deck | 6/6 | 50 | 1.9K | 6/6 |

So the premise holds as cost and not as failure: on Claude models every
placement is right, Haiku spends 5–15K thinking tokens a part and types
coordinates like `.at(0, 37.9435286, 50.4701525)` (3 of 6 phone stands), which
is where its only inexact placements came from. Sonnet and Opus write the trig
into the script instead. The 13-minute case was a local model, and is not
re-measured here.

## Step 3: the design

Shown as three ways to write the same phone stand: A, a frame on a face
and `shape.in(frame)`; B, a mate (`attach("bottom front", frame, { tilt })`); C,
a pivot option on `rotate`. A was built: one rule for every face (CadQuery's),
the part written as if the face were the floor, tilt hinged on the frame's own
origin, and the same call serves text on a face now and frames off built faces
later. B saves the half sizes but adds a second orientation rule and works only
where the DSL can name a side; C leaves the hinge and the sign to the model.

The rules, as the doc comments state them:

- `shape.face(direction)`: the flat face pointing nearest `"+z"`, `"-y"`, …
  (or `"top"`, `"front"`, …, or a vector) *now*, after `.at`, `.rotate`,
  `.mirror`, `.scale`. Two faces equally near are refused, naming each by its
  normal; none within 60° is refused, listing the normals there are.
- Origin: the face's middle; an extrude's ends take its outline's 0, 0 (so
  `.at(px, py)` on an unrotated extrude is the outline's own coordinates); its
  walls the middle of that straight edge, trimmed by its rounds, halfway up.
- Axes: z out of the face; x level and to the right seen from outside; y up
  the face (+Y on a level top, -Y under a bottom). A face tilted toward +y has
  x = -X: the rule is "seen from outside", and it jumps as a face passes
  level (level means |Z × n| under 1e-9). Stated in `face`'s entry; `frame()`
  gives the primitive's own axes when that is what is wanted.
- Works on box, cylinder and cone ends, extrude (corners, rounds; a drafted one
  has ends and no walls), a part torus's ends, and all of them moved; anything
  after a boolean or a treatment is refused with where to take the face
  instead. Frames are computed in the script: no graph change, no kernel.
- `Frame.at(x, y, z)` moves along its own axes; `edge("+y")` slides to the
  face's edge in line with the origin (exact on arcs, ellipses after a scale);
  `tilt(degrees, toward)` leans z toward one of its own sides, hinged on the
  origin; `turn` spins about z; `flip` turns it over.
- `shape.in(frame)` is one rotation and one translation node, the same nodes
  text placement already made (`orient`), which now uses it.
- `frame(x, y, z)` starts a frame of the script's own (the desk controller's deck).

## Step 4: built and held

- `app/src/dsl.ts`: the Frame section above `Shape`; transforms carry a
  `Site` (the matrix and the primitive's local faces); the six primitives
  record their faces; text's `PLACEMENTS` build `Frame`s and place with `in`;
  `on: plate.face("+z")` lays text flat on a face.
- `app/src/frames.test.ts`: 22 tests, each against a closed form (the phone
  stand's hinge and toe, the wedge's slope, a diamond's rounded corner, an
  ellipse's reach, mirrors, refusals).
- `eval/cases/frame-*.json`: five parts held to closed forms: the phone stand
  68501.563 mm³, the post 64453.781, the hole 26680.247, a face read through a
  scale and a mirror 1642.412, and text placed by a face's frame equal to
  `text-engraved-label`'s hand-placed cut, 2370.757.

## Step 4b: after

Round A, the DSL alone (the reference lists `Shape.face`, `Shape.in` and a
"Frame methods" chapter; nothing else told a model). Medians, before → after:

| model | case | seconds | thinking tokens | trials using frames |
|---|---|---|---|---|
| Haiku 5.5 | phone | 59 → 56 | 10 600 → 9 789 | 0/6 |
| | post | 33 → 36 | 4 990 → 5 420 | 1/6 |
| | hole | 52 → 62 | 8 862 → 10 839 | 0/6 |
| | deck | 64 → 68 | 11 000 → 11 620 | 0/6 |
| Sonnet 5.5 | phone | 50 → 51 | 4 117 → 4 345 | 1/6 |
| | post | 23 → 22 | 1 434 → 1 462 | 6/6 |
| | hole | 37 → 47 | 3 054 → 3 831 | 3/6 |
| | deck | 41 → 49 | 3 387 → 3 517 | 6/6 |
| Opus 5.5 | phone | 67 → 63 | 2 644 → 2 971 | 0/6 |
| | deck | 50 → 51 | 1 893 → 1 959 | 3/6 |

SOUND: Haiku 23/24 → 20/24, Sonnet 23/24 → 23/24, Opus 12/12 → 12/12. Time
and thinking did not move; where Sonnet took frames it spent a read_docs call
or two finding them. Every placement made with frames was exact.

Read in the transcripts: Sonnet opens the "Frame methods" chapter from the
contents and uses it; Haiku goes straight to the entries it already knows it
needs (`Shape.rotate`, `Shape.at`) and never sees the new ones. Haiku's WRONGs
after are the same hand-typed decimals as before (a hole 0.9 mm³ short, a phone
0.000 mm inside the back). So the lever is where Haiku reads: `at` and
`rotate` now each end with one sentence pointing at `in(face)`. The server
instructions would be the other lever, and they are at their 2048-character
limit (the hosted text went 51 over); not changed. Round B measures the
pointers.

Round B, with those two sentences (same day, same cases; Haiku on all four,
Sonnet on the phone, Opus on phone and deck):

| model | case | seconds | thinking tokens | trials using frames |
|---|---|---|---|---|
| Haiku 5.5 | phone | 59 → 55 | 10 600 → 9 465 | 0/6 |
| | post | 33 → 40 | 4 990 → 6 270 | 1/6 |
| | hole | 52 → 60 | 8 862 → 10 573 | 1/6 |
| | deck | 64 → 63 | 11 000 → 10 725 | 1/6 |
| Sonnet 5.5 | phone | 50 → 41 | 4 117 → 3 675 | 1/6 |
| Opus 5.5 | phone | 67 → 73 | 2 644 → 2 676 | 2/6 |
| | deck | 50 → 53 | 1 893 → 1 983 | 5/6 |

SOUND: Haiku 20/24 (two of them LUCKY), Sonnet 6/6, Opus 12/12. Opus took
frames in 7 of 12 trials against 3 of 12 in round A. Haiku read the new
sentence in every phone trial (`Shape.rotate` is the entry it always opens) and
placed with `in()` in none of them: shown the other way, at the moment it
reached for rotate, it kept its own. Its wrong parts are still hand-typed
decimals (two phones 0.000 mm inside the back, a hole 1.5 mm³ short).

What the two rounds say: frames are what a stronger model reaches for when it
reads about them, and they make its placements exact, but they do not save
Claude models time or thinking on parts like these, and they do not reach Haiku
through the reference. The one place Haiku's error is visible is the reply,
where the 0.000 mm interference already is: a pair interfering by less than a
micron is rounding, and saying so there, with `.in(face)` named, is the lever
left to try (Open, below).

## Step 5: a real part

A user's desk controller (kept out of this repository; numbers only) is
1 624 lines that an agent wrote, and it had invented this feature for itself:
its header defines a local frame for the tilted deck (z along the knob's axis,
y up the slope), and seven helpers take shapes and points between that frame,
a sensor's frame nested in it, and the world, about 140 times.

Rewritten with tier 1, two frames (the deck, `frame(0, 0, h).tilt(A, "-y")`,
and the sensor's, `frame().turn(a)`) replace five of those helpers at 73 call
sites left as they were: the shape helpers become `s.in(deck)`, the point
helpers `deck.at(x, y, z).origin`. The assembly (66 bodies, 28 s in the
kernel) builds to the same part: of 395 measured fields, the same volume
176719.403 mm³, the same size; the 12 that differ are mesh noise (2 triangles,
3 print-check samples) and the angle a sampled motion check first reports the
same 0.28 mm interference at. What tier 1 does not cover there: a world point
in a frame's coordinates (used once) and the keys' rotations about their axle,
which are points turned in 2D.

An edit on that part, before and after (one thinking arm, 3 trials per model
per host; ad hoc, since the part stays out of the repository): "add a light
pipe hole to the middle key: 3 mm across, square to its top, centred, 6 mm
behind its front edge". Key1's slab is 3 mm thick in the deck plane, so the
answer is 2489.540 − π·1.5²·3 = 2468.335 mm³; a hole drilled straight down
would give 2467.861.

| model | right | seconds | how it placed the hole |
|---|---|---|---|
| Haiku 5.5 | 0/6 | 36–293 | never measured: the assembly would not build in its time, and it stopped |
| Sonnet 5.5 | 6/6 | 200–450 | the script's own deck helper, through the key's pose where it had one |
| Opus 5.5 | 6/6 | 190–760 | the script's helpers with a `rotate("x", A)`, or once hand-typed coordinates |

Nobody reached for the new frames, before or after: a script that carries its
own frame is placed through it, which is what a frame of its own is for. The
cost on a real part is somewhere else entirely, and it is in every transcript:

- **The script cannot be read.** It is 143 021 characters; `read_project` and
  `get_session` replies were hidden by the client (over its token cap) in every
  Sonnet and Opus trial, and trials of both read the source by making an
  unsaved edit throw slices of it (`String(arguments.callee)`).
- **The assembly does not build in the default time.** 66 bodies and motion
  checks take 28 s in the kernel on an idle machine, and many minutes on a busy
  one (load ~100 during this round, partly these trials). The models that
  succeeded switched the checks off and returned key1 alone.

Both belong to the agent surface, not to placement, and are left as follow-ups:
reading a part of a large script (a line range or a search), and building one
body of an assembly without the rest.

## Step 7: what our own parts place, and what that changed

After the first tier was built, the parts we already have were read for how
they place things: 609 distinct scripts (the corpus's 237, 36 seed parts, 46
of the owner's own, 72 from persona runs, 169 from finishing experiments, 49
from the head-to-head), deduplicated by content. Counted per part:

| idiom | parts | share | times |
|---|---|---|---|
| a primitive offset by its own half height, `.at(x, y, h / 2)` (stood on the bed) | 175 | 29 % | 243 |
| a primitive stood on or hung under another, `.at(x, y, base ± h / 2)` | 153 | 25 % | 434 |
| a hole or axle turned onto X or Y and placed, `cylinder(…).rotate("y", 90).at(…)` | 83 | 14 % | 233 |
| a polar layout by hand (`cos` and `sin` of one angle) | 48 | 8 % | 62 |
| a profile turned into another plane, `extrude(…).rotate("x", 90)` | 49 | 8 % | 75 |
| a turn about a pivot, `.at(-p).rotate(…).at(p)` (hinges, swung lids) | 36 | 6 % | 49 |
| trig on a placing line (a tilted part) | 16 | 3 % | 16 |
| a home-made frame helper, `(s) => s.rotate(…).at(…)` | 9 | 1.5 % | 9 |

The tilt, the case this research started from, is the rarest. What half of all
parts do is stand one thing on another, and that the first tier still left to
the model: `cylinder(5, 20).at(0, 0, 7.5).in(top)` carries the same half height
as `.at(0, 0, base + 10)`. So two additions:

- **An anchor**: `shape.in(frame, "bottom")` puts the named point of the
  shape's bounding box on the frame's origin (BOSL2's `anchor=BOTTOM`, the
  vocabulary most code-CAD users already have). Words or axes, combined:
  `"bottom front"`, `"top left back"`, `"-z"`. The size is read from what the
  script made, exactly: a box's corners, a cylinder's or cone's rims and point,
  a sphere's ball (an ellipsoid once scaled), a torus as its centre circle
  summed with its tube's ball, an extrude's or revolve's outline of corners and
  rounds, and unions of them, through every move, turn, mirror and scale. After
  a cut, a blend or a treatment the size is no longer the script's to know, and
  the anchor is refused with where to put it instead.
- **A pivot**: `.rotate(axis, degrees, { at: [x, y, z] })` turns about the
  parallel axis through a point, the way a mechanism's `turns: { about, at }`
  already spells a hinge. An axis may be a frame's, `rotate(f.x, 30)`.

Round C, with anchors and the pivot in the reference (same four cases; Haiku on
all four, Sonnet on phone and deck, Opus on the phone; 3 trials per arm):
Sonnet put `in(…, "bottom")` or `"bottom front"` in 5 of 6 deck trials and 2
of 6 phone trials, Opus in 1 of 6; Haiku used frames in 4 of 24 and an anchor
in none. SOUND: Sonnet 12/12, Opus 6/6, Haiku 18/24, where two of Haiku's six
misses placed every body right and ended without the verdict line, and its one
wrong part was again a hole typed by hand, a cubic millimetre short. Every
placement any model made with frames was exact. Seconds and thinking did not
move for any model.

Held by `frames.test.ts` (anchors on a box, a turned cylinder, a sphere and an
ellipsoid, a torus flat and on edge, a part torus, a rounded outline, a
revolve, a union; refusals; the pivot against the hand form) and two corpus
cases: `frame-anchored-stack` (12432.596 mm³, closed form 12432.5957) and
`frame-hinge-pivot` (the lid's corners at y 30.885, z 59.392 and 19.305).

## Step 8: twenty real parts rewritten, each the same part

To take the API past cases written for it, twenty real parts were rewritten
with it by a model that learned it only from the reference, and every rewrite
was held to the original by building both: volume, area, face count, bounds
and every named body equal. Six that stack things (a shaft coupler, the seed
planter, a clevis, a lidded box, a desk tray, a control box), four with
hinges and side holes (two hinged boxes, two hinge brackets), four with
pivots (coin cups, a lever and slider, a key hook), five that lean parts (a
pantry rack, a ramp, three plate and postcard stands), and a shelf with its
own drawing-plane helper.

First pass: 20 of 20 built the identical part. Half sizes inside `.at()` went
from 63 to 17 and placement trig from 14 to 8 (what is left is a lever's push
law, a peg's reach used to size a base, a dovetail: not placement). Lines went
from 1 122 to 1 280, most of it named intermediates. Clear wins: stacking on a
face (the lidded box lost all its arithmetic), leaning parts (the ramp and the
postcard stand lost all their trig; a leaning jar resting on a shelf by its
lowest rim point is one anchor, because a turned shape's anchor is read off
its true box), and the pivot. Worse than before: axles and holes lying along X
or Y, where `.rotate("y", 90).at(x, y, z)` was shorter.

What it found, and what changed because of it:

| gap | parts | change |
|---|---|---|
| a face refused after a fillet or cut, so a "blank" variable before every fillet | 8 | a fillet, chamfer or cut keeps the faces as made: their planes are unchanged |
| an anchor re-centred an outline drawn off centre, silently | 1 | an anchor moves only the axes it names; `"center"` centres the others |
| world coordinates on a side face, whose own x runs the other way | 3 | `frame.over([x, y, z])` slides a frame over a world point |
| an axle along X needed a tilted frame whose own axes swapped | 7 | `frame(x, y, z).facing("+x")`: a frame as a +x face would have it |
| a misleading refusal, an unaccepted `"center"`, no table of a face's axes | — | fixed in the entries |

Second pass, on the revised API, by the same model: 20 of 20 identical again.
The blank variables went from the five parts that had them (faces now survive
the fillet or cut), the shelf's recess and cover moved onto anchors (its half
sizes 4 to 1), its plane helper and wall plane became one `facing` each, and
the hinge pins `frame(x, y, z).facing("+x")`, in world coordinates again.
Over all twenty, half sizes in `.at()` 63 → 17 → 14 and placement trig
14 → 0. Fifteen read better than their originals by the rewriter's own
verdict; the hinge family (two boxes, two brackets, a lever, a key hook) reads
about the same and runs longer: for a single axle, `.rotate("y", 90).at(x, y,
z)` was already as short, and nothing is gained by forcing a frame on it.

Not changed: a hole drilled from one face across two walls needs a cutter long
enough by hand (a flush end changed the part silently; an `expect` caught it);
`repeat` and `grid` take world offsets, not a frame's; and a union's faces are
still its parts', so a face is read before the first union. That last one is
tier 2.

## Step 9: the way back

Step 5 left one thing by hand on the desk controller: a world point read in
the deck's coordinates, and the deck's depth at a world height. Built
2026-12-14 as three frame methods, script arithmetic only:
`frame.toLocal([x, y, z])` and its sibling `frame.toWorld([x, y, z])`
(build123d's `to_local_coords`, CadQuery's `toLocalCoords`, Onshape's
`fromWorld`/`toWorld`, three.js's `worldToLocal` all name the two ends local
and world), and `frame.reach(axis, { z })`, the frame slid along its own axis
to one world coordinate, which none of them has as one call. Where they part
from the prior art: three.js converts the vector passed in place, and a frame
read in another frame's coordinates is still a frame in every one of them, so
a placement by local numbers builds silently somewhere else. Here a point is
never changed, `toLocal(frame)` returns a plain `{ origin, x, y, z }` that
`.in()` refuses by name, and `toWorld` makes it a frame again. Each refusal
names the call to write, and `reach` along an axis that never changes the
coordinate names the axis that does.

On the controller, rewritten in a scratch copy: seven hand formulas on the
tilt's sine and cosine went, the `TILT.sin`/`TILT.cos` terms from 16 to 2
(the two left are a printed note), two helpers and a local closure went and
one helper of one `reach` came, and the files lost 12 lines. The built graph
is the original's to 7×10⁻¹⁵ mm in 19 of its numbers; the kernel's whole-part
report is equal in all 135 fields, and the window's 20 456 (every one of the
66 bodies, its tags, its 15 365 body pairs, the print check) differ only in
four motion checks' labels, which print the knob axis to its 17th digit. The 19 `Math` trig calls
left are not the deck's: the switch's own tilt, the keys' arcs and turns in
their plane, a clamp's V.

`eval/field/where-the-screw-meets-the-boss.md` asks for an upright pilot hole
that crosses a boss hanging square under a 12° deck at a world height; the
source answers 30, 29.34 or 26.32 plausibly, the part 32.371. Haiku 5.5, both
arms, 4 trials each: 8/8 right before and 8/8 after, every one by decimals it
worked out in thinking (0/16 SOUND). After, 7 of 8 opened `Shape.rotate`,
where the pointer to `reach` now is, and none took it. Sonnet 5.5: before,
0/8 SOUND, the crossing found with `Math.tan` or a hand division by a frame's
z; after, all 12 trials wrote `root.reach("z", { z: 12 })`, 8 SOUND and 4 that
stopped before the verdict line. So the outcome splits by model: a model that
reads the reference and writes frames takes the inverse at once, and the one
that keeps its arithmetic keeps it. What would move Haiku is the open item
below about the reply, not another doc line.

## Step 6: tier 2

Built 2026-12-21, the second way below: the graph carries a `FrameRef` and the
kernel resolves it (`crates/parcad-core/src/frame_ref.rs`). As written before:

Frames read off built faces: after a union, a cut, a fillet, a shell. Where
it is needed: that controller's key and deck tops are booleans of profiles, so `face()`
refuses on them and a model must find the script's own frame; a model editing a
part it did not write has no primitive to ask. What it takes:

- **Naming the face.** By tag (`part.face({ tag: "deck" })`), which the
  kernel already follows through every boolean and blend (`FaceMakers`,
  `made_by`), or by direction among the built faces. History is the robust
  name (KCL's `END`, tags); direction is the convenient one.
- **Reading it.** The kernel knows a planar face's plane and outline only after
  the build, and the script runs before it. Either the script runs twice (a
  first build to read frames, a second with them, the way `importPart` reads a
  part), or the graph carries a placement node the kernel resolves (`Op::OnFace
  { face: TagRef, child }`), which keeps one build and puts the frame rule in
  Rust as well as TypeScript, held by a shared corpus like `eval/selectors.json`.
  The second is the one that composes; it is a graph feature (`requires`).
- **Curved faces.** A frame on a cylinder's or sphere's side at a parameter is
  what text placement's `PLACEMENTS` already do for primitives; on a built
  curved face it needs the surface's own parameterisation (`BRepAdaptor`), and
  a rule for which way is up.
- **What it must refuse.** A face that is not one plane (split by a boolean
  into several, or several coplanar pieces), and a tag that names several faces
  without saying which.

## Open

- A pair interfering by under a micron, or touching on a line where faces were
  meant to meet, is the trace of hand-computed coordinates; the reply could say
  so and name `.in(face)`. Haiku's only wrong placements in both rounds were
  this, and the reply is the text it does read.
- Reading part of a large script (the controller's is 143 021 characters, hidden by the
  client whole) and building one body of an assembly without the rest: the two
  costs every model paid on a real part.

- `frame.toLocal(shape)`, the inverse of `shape.in(frame)` and Onshape's conjugation idiom: no part has
  needed it (Step 9).
- A group of bodies with a frame of its own (`return { display: { ring, glass } }`, the whole of it placed once):
  not built. A group is a name and a row in the tree, and its bodies are drawn in the part's coordinates; whether a
  local system helps or only adds a second place to read a position from is not settled.
- The 13-minute local model: not re-measured; the local setup needs the GPU and
  the owner's go-ahead.
