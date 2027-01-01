# Gotchas

What goes wrong when you model a part, and the way round each. `read_docs` serves
this file to models. A trap of building or running ParCAD itself goes in
[DEV_GOTCHAS.md](DEV_GOTCHAS.md).

## The script

### An imported part is the saved file

`importPart(name)` reads the part's `part.js` from the parts folder each time
the importer builds, so an unsaved edit to the template in another tab is not
what imports see; save it. Four things follow from the imported nodes being
ordinary nodes of the importer's graph:

- **Thumbnails go stale.** A thumbnail is keyed to the importer's own source,
  so editing a template redraws its importers only when they are next saved or
  the look changes. The sandbox's script cache does check every imported
  source, so a build is never stale; only the picture is.
- **Copies share tags.** Two imports of one template carry its tags twice, and
  `on: "standoff"` in the importer reaches both. Inside each copy a selector
  only sees that copy.
- **`.tag()` on an import replaces the template's own outer tag**, as it does
  on any shape. Tag a copy to tell it from another; its inner tags stay.
- **The window builds twice when a script imports a part it has not read.**
  A script runs synchronously and the host answers asynchronously, so the
  first run stops at the new name, the window fetches it and runs again. The
  next build reads every known part before it starts.

### A name of your own hides the language's in the whole script

`const clearance = wall + 0.8` is allowed, and hides the fastener table's
`clearance` everywhere in the script, above the declaration too. So
`const r = clearance("M3") / 2` before it throws `Cannot access 'clearance' before
initialization`, and after it `clearance` is a number. Where the script needs both,
name the local for what it holds: `closest`, `clearanceMm`.

### A brief can size holes it comes after

The hole helpers return numbers (`clearance("M3") / 2` is a radius the script
goes on to use), so a hole's size is fixed the moment its helper runs. In a
project of several files the brief cannot come first: part.js's imports run
every module before part.js's first line, and a module sizes its holes at its
top. So a `brief: { holeFits }` that would size a hole already asked for another
way stops the script there (`HolesSizedEarly`), and `__parcadRunPart`, which
every runner wraps its run and build in (`engine.ts`, `script.rs`,
`tools/run.ts`), runs it again with that brief known from the first line. Only
the constants above the brief have run by then: on a large assembly of some
2,400 nodes the second run adds 16 ms to 276. A brief that reads a hole's size,
and so changes again, is refused by name. An imported part's own late brief runs
that import again the same way.

### A function default is called, so one meant as the value is not there

`partParams({ label: (i) => "row " + i })` handed a part its function until
variants came. Now a default that is a function works a parameter out from the
others, `(q) => q.width > 70 ? 4 : 2`, and is called with all of them. For a
parameter that takes a function, write `null` and use your own when it is null:
`const label = p.label ?? ((i) => "row " + i)`. Each way of getting it wrong is
refused by the parameter's name: a function that takes its argument for one
value, one that returns a function, and an importer that passes a function where
the default works the value out.

### A part saved in one variant was checked in one

Until `variants`, a part's forms were constants edited by hand, and the checks
and the door read whichever was saved. The narrow form of
`eval/scripts/board-box.js` fails a check the part passes as it opens
(`variant-narrow-fails`), and nothing said so.

### `checks: [...]` on its own line is a label, and built a part with no checks

A Haiku 5.5 field run, the night "requirements first" shipped, wrote the
request's checks as a statement before `return part;`. JavaScript reads
`checks: [...]` as a labelled expression statement: legal, evaluated, and
discarded. The host built the part, reported no checks, and said nothing.

Every runner — the sandbox, the editor, `tools/run.ts`, `importPart` — now
refuses it through `__parcadLabelledPartKeys` in `dsl.ts`, which asks the
engine rather than reading the text: a label may not repeat inside the
statement it labels, so the script wrapped in `checks: { … }` compiles unless
it has a `checks:` label of its own, and renaming every other `checks` in turn
says which occurrence it is. Strings, comments, templates, regex literals and
object keys never trip it, because the parser that will run the script is the
one asked; a label inside a nested function is not found, by the same rule. It
costs two compiles of the source on a script without one — 15 µs on
JavaScriptCore and 75 µs in the QuickJS sandbox for the 55-line bracket, paid
once per source since the sandbox keeps results by it — and the editor
underlines the word through the same call. The list of keys is `PART_KEYS`; `brief` is a call, not a key, so
`brief: { … }` as a statement is the same trap and not yet caught.
`eval/cases/refuse-checks-as-a-label.json` holds the refusal.

## Cuts and unions

### A part can be five bodies and pass every check

`examples/extrusion-2020.js` was in the corpus for months as one watertight part
with the right volume and 37 edges, and it was five bars: its four T-slot
chambers overlap at the corners, which severs the core from each corner block.
Nothing measured caught it because nothing measured *counted* — watertightness is
per edge, volume adds, and the face count of five closed pieces is a plausible
number. `bodies` in `MeshStats` (connected components of the mesh, joined by
vertex position) is the number that does, and `stands_on` found it first by way
of the end face being five patches. Both are recorded for every case now.

A number in the reply was still not a verdict: on 2026-10-13 a model exported a
plate stand whose through-slots had cut the base into nine strips, with
`bodies: 9` and `print_check: passed` in the same reply, and called it a
watertight solid. `print_check` now fails one returned shape in several pieces,
listing each piece's size and place, and fails any piece that starts above its
body's bed; a named body in several pieces is flagged, since naming is how a
script says it means several.

### A cut needs overlength at both ends, and the entry end is the silent one

The rule is usually stated for where a cutter *exits*: run past the material,
because a tool ending exactly on the face it leaves through makes a
zero-thickness sliver. Nothing stated it for where a cutter *enters*, because
until `display-bezel.js` every seeded part cut through something. An external
session recessing glass panels into a model car found the other half: its
cutters' outer faces were meant to lie on the body surface, and it shipped a
**0.004 mm** feather edge that `measure_wall_thickness` found afterwards and
nothing caught when it was made.

**Exact coincidence is not the trap — it is the safe case.** A 60 × 40 × 20
plate, a 30 × 20 pocket 4 mm deep, and the cutter's outer face put at four
distances from the front face it enters:

| the cutter's outer face | volume | faces | mesh | thinnest wall |
|---|---|---|---|---|
| exactly on the face | 45600.00 mm³ | 11 | 28 tri, watertight | 10.000 mm |
| 3 mm proud | 45600.00 mm³ | 11 | 28 tri, watertight | 10.000 mm |
| 0.001 mm short | 45600.60 mm³ | 12 | 24 tri, watertight | 0.001 mm |
| 0.004 mm short | 45602.40 mm³ | 12 | 24 tri, watertight | 0.004 mm |
| 0.1 mm short | 45660.00 mm³ | 12 | 24 tri, watertight | 0.100 mm |

The bottom three rows are not a pocket with a thin lid over it; **they are not a
pocket at all.** The part is a solid block with a sealed void inside it, the
front face is unbroken, and the extra volume is the lid. Nothing that reads like
a failure moves: same bounding box, same watertight mesh, fewer triangles than
the correct part. What moves is the volume, up by the lid, and the face count —
also up, because a void adds surfaces rather than removing them.

**The microns come from arithmetic, not from typing them**, so the trap needs a
face that is not axis-aligned. Take a block whose front face rises 20 mm over
85 mm and a 4 mm panel recessed into it. Write the gradient the way a sketch
reads it — `0.235`, where the exact value is `20 / 85 = 0.23529…` — and the
recess's outer edge runs *inside* the face by `(65 − x) · 0.000294 · cos 13.24°`:
0.0029 mm at one end of the cut and 0.019 mm at the other. OCCT builds it,
reports watertight and 11 faces, and removes 4519.86 mm³ against the
parallelogram's exact 4519.87 — the cutter's own volume and not a micron more, so
the membrane is intact and nothing in the reply mentions it.

**The measurement that finds it used to miss it.** `measure_wall_thickness`
fired from sampled surface points, so it reported a membrane only when a sample
landed on one: on the sloped case above, when it sampled seven rendered views at
96 px it reported a minimum of 10.82 mm and *nothing* under a 1 mm threshold,
while 256 px reported 0.0104 mm — the formula's value there to six places. A
membrane is a wall between two faces that share no edge, and those are now
searched for on the exact surfaces whatever the sample count, and read where
they are thinnest; a sliver whose faces meet is a feather, found from the edge
itself and reported at 0. `eval/cases/pierced-membrane.json` holds a 0.004 mm
lid at 200 samples. docs/PERCEPTION.md §5, "What is certain", has what still
rests on the samples.

So the rule has two ends: **a cutter crosses every face it meets** — past the
material where it exits, proud of the material where it enters. `holeFor` and
`countersink` already do it at 0.5 mm; `examples/display-bezel.js` does it on a
recess, at the entry of its seat and at both ends of its aperture.

### The cut that seals a void is refused; coincidence itself is not, and the table above is why

The kernel refuses one shape of this defect, and it is worth being exact about
which. It does **not** refuse on coincidence, or on any measured clearance. It
counts closed shells across a subtract: a cut that *adds* an internal void has
broken through no face and removed nothing reachable, so the result is a solid
with a cavity sealed inside it — watertight, plausible in every render,
unmanufacturable. There is no threshold in that rule, which is what makes it
safe; row 1 of the table stays at zero voids and goes on building.
`crates/parcad-occt/src/backend.rs` carries it;
`eval/cases/refuse-sealed-void.json` and `coincident-cutter-entry.json` pin the
accident and the safe row against each other.

One limit, real. It catches a cut that closes behind itself, not a cut that
lands thin: a blind hole one micron shy of breaking through the *far* face is
an ordinary blind hole by every topological measure, and stays silent.

Nothing broader fires, and both reasons still hold. Row 1 of the table is correct
geometry — what a boss trimmed back to a face or a slot cut flush with an
underside produces, and `examples/v-block.js` ships one — so a refusal on
coincidence would refuse a legitimate part; and what is actually wrong is
*near*-coincidence, a continuum where 0.004 mm is an accident, 0.4 mm is a
design, and any threshold between them is a number some part reaches
legitimately.

Measuring the outcome instead of the cause fails on trust, not cost: the wall
sweep runs in 10–40 ms at 96 px, but swept over `examples/` it returns
**0.0055 mm** for `hydraulic-line.js` and **0.0069 mm** for `timing-pulley.js`,
both correct parts. Two false alarms, two causes, one fixable. The hydraulic-line
sample sits at z = 20.000, where the bend's arc is trimmed by its own end plane:
both fields are zero, `max` ties, and the gradient comes back as the *plane's*
normal while the tube surface there is vertical, so the ray runs along the face
and the crossing is f32 noise — 0.0055 mm at 96 px, 0.0096 mm at 256 px. (A real
feature reports the same number twice; `thickness.rs` drops *collapsed* gradients
via `GRADIENT_TOLERANCE`, but the wrong branch of a `max` has a perfectly good
unit one.) The other cause cannot be fixed: a tangential feature genuinely has no
minimum wall. The ring between that boss and its O-ring groove is
`0.5 − √(1 − (x − 4)²)` mm thick — x along the boss axis, the torus centred at
x = 4, 1 mm minor radius — so it tapers to zero at the rim, and sampling nearer
returns a smaller number without limit. Every groove, fillet and blend that runs
off an edge does it.

Two false alarms in twenty-one shipped parts teaches an agent to ignore the line,
which is why there is no thin-wall number in every reply: "the thinnest material
anywhere" is not the question "is there a wall here too thin to make". The shell
count escapes that by having a discrete answer where a measurement would need a
threshold nobody can defend. Where a defect can be restated that way it can be
refused; where it cannot, the entry-side rule stays in the examples, in this
file, and in `display-bezel.js`'s comments.

### A cutter coplanar with the face it cuts loses the rim

`countersink()` first built its cone with the wide end exactly on the top face —
where a countersink geometrically ends. OCCT merged the cone's flat top into that
face, and the rim stopped being an edge the cut had generated: the selector
matched one edge instead of five, and no dimension looked wrong. The helper now
builds the cone 0.5 mm taller and wider along its own taper, so the section at
the face is still the called-out head diameter. Same rule as every cutter in
`examples/`: run past the material.

### `.at(x, y, h)` vs `.at(x, y, h - wall)`

A latent bug in an example: placing a lid at `h` instead of `h - wall` sealed the
box in *both* backends, so nothing looked wrong. Geometry that is subtly wrong in
the same way everywhere is the hardest kind to see.

### A multi-tool cut is one cut

`outside.cut(cavity, bore)` — a cavity sealed 3 mm inside every face, and a bore
through the top that opens it — was **refused** as a sealed void, while
`outside.cut(bore, cavity)` built the identical part. The cut ran one boolean
per tool and judged each intermediate, so the cavity was condemned before the
bore reached it. The same fold refused `cut(box(4, 4, 4), box(10, 10, 20))` as a
sealed void and the reverse order as a tool that "meets nowhere", and a blended
`union(left, right, plate)` failed because the two bosses fused first share no
seam to blend.

Now a union or a cut applies all its tools before anything is judged
(`boolean_in_layers` in `backend.rs`): the void count is taken on the result,
a tool is a miss only when it left no face *and* is clear of the original
material (a tool inside another tool's volume is not a miss), and a blend
rounds the whole seam once. `eval/cases/cut-opens-its-own-cavity.json`,
`cut-with-a-redundant-tool.json`, `blended-union-any-order.json` and the two
`refuse-multi-tool-*` cases pin it.

Tools whose boxes are clear of each other go into **one** OCCT boolean: 144
holes in a plate built in 70–100 ms against 1.3–4 s one at a time, 64 bosses in
25–45 ms against 0.3–0.9 s. Tools that overlap go into successive booleans,
because OCCT also intersects the tools of one boolean with each other: forty
slots crossing at a centre took **70–140 s** as one boolean and 1 s in turn.
Intersection stays a fold: `BRepAlgoAPI_Common` with several tools intersects
with their *union*, and an empty common at any step is empty at the end
whatever the order, so its refusal was never order-dependent.

One tool at a time, as a loop of `part = part.union(rib)` makes them, is slower but
no longer by the square: since 2026-12-31 a join or a cut works on the faces its tool
can reach and leaves the rest alone. 199 of them in a row took 22 s and take 2.8, and
an edit to the last one remakes only that one.

Two things are still order-dependent, deliberately. A chain is several nodes:
`outside.cut(cavity).cut(bore)` still refuses, because `outside.cut(cavity)` is a
shape the script made and could return — list both tools in one `cut`. And the
fold's old hazard, "A union of pieces that do not touch each other kills the
fuse" below, did not reproduce on OCCT 8 in either form (three quarter-torus
arcs listed before four runs build in 27–29 ms either way), but a layer can
still hold disjoint pieces.

### A cut that took too much, or too little

Two equal ring grooves that cross on the side of a 12 mm block (`torus(2, 0.5)` and
`torus(2.5, 0.5)` at one height) took the whole block away until 2026-12-31, and inside a
larger part they left 79 mm³ of 1216, a valid watertight solid, with no word of it. Two
tubes of one radius are tangent above and below where they cross, and the crossing goes
through itself there. That one builds now (`eval/cases/ring-grooves-that-cross.json`).

Every cut and intersection is held to its tools since. No face of the result may lie
inside a tool, no face of the part that all tools miss may be gone, and where a tool's
face went into the part there has to be a wall. A cut that fails says "made it wrong
without an error" and where. **Move the tool by 0.01 mm or turn it by a degree** and it
builds: the kernel fails where two surfaces touch along the line they should cross on.
What the check samples is points, 9 a face of the result and 4 a face of the part and of
each tool, so a flaw smaller than a face can still pass it.

### A union of pieces that do not touch each other kills the fuse that joins them

`pipe()` builds a tube as runs and bend arcs and unions them. Assembled with
every arc first and the straight runs afterwards, OCCT **hung** on a two-bend
route and **segfaulted** on a three-bend one; assembled in path order — run, arc,
run, arc — the same route builds in milliseconds.

The fold is pairwise. Arcs at different corners are disjoint solids, so fusing
them first produces a compound of separate lumps, and the boolean that finally
bridges them has to resolve every contact at once; fusing along the chain means
each step touches what is already there. **The rule:** when unioning a chain of
shapes, union them in the order they touch. Cheap to get right and expensive to
debug, because the failure is a SIGSEGV three operations later.

### A union that drops solids *(the domes build since 2026-12-30)*

Two domes 9 mm across (a revolved smootherstep, flat where it meets the floor)
unioned onto a plate 8.64 mm apart, so their feet overlap by 0.36 mm: the fuse
returned a watertight, valid plate with **one** dome, 1643.64 mm³ and 7 faces,
and raised no alert. 8.4 mm apart it builds both (1687.19 mm³, 8 faces), and
so does 8.0, 7 and 6; spheres at the same places always build. What matters is
two surfaces meeting at a grazing angle over a sliver of overlap, not the count:
a planter saucer with 48 such bumps, in rings whose neighbours sat 8.64 apart,
lost 19 of them, and a hex grid 8 apart lost the dish and came back as 15
separate bumps.

Nothing in the kernel's own reporting is enough to catch it. On the saucer the
boolean's history said no bump was deleted and `DumpWarnings` was empty; on the
hex grid one layer reported `BOPAlgo_AlertFaceBuilderUnusedEdges` and the rest
of the loss was silent. Unioning the bumps together first, one at a time, or
with a 0.3 mm vertical step at the foot lost them too.

So a union is checked on its result (`require_inputs_kept` in `backend.rs`):
every point of an input's faces is inside or on the union of it with
anything, and a 3 × 3 grid per input face is classified against the result at
1e-3 mm. A point outside, and more than that from the result (see the next
entry), refuses the union, naming the inputs lost and any alert the kernel
raised. With a blend the check reads the boolean before the
blend, which may take material off a convex seam. It costs 150 ms of 2.1 s on
the twisted planter's 38-input saucer and 20 ms on 48 spheres, paid once per
build.

The two domes build since the kernel ends an arc of a crossing where it crosses itself
(`vendor/occt-sys/patches/0035`): both at each of 15 distances from 7.5 to 9.1 mm, of which
five were refused before. `eval/cases/union-grazing-domes.json` holds them.

Only a point that could be off the result is classified. A face of an input
that is itself a face of the result (`IsSame`) has every point on it, and so
has a point inside a face of the result on the same surface, where a boolean
leaves what it kept of a face it split (`Shape_face_grid_off`); the next entry
counts both as kept whatever the classifier says. One classifier serves every
input. On a keycap's union of a 55-section loft with its wheels and mirrors
that leaves 82 of 642 points, 64 of them buried inside the result, and those
are what the check still costs: 1.2 s, 15 ms a point, each a ray that crosses
the boxes of the skin's section rings and runs `Extrema_ExtCC` against every
one. Classifying a buried point against the other inputs instead would be
cheap and is not the same check: a void the kernel left where two inputs
overlap is inside both.

### A union that leaves two pieces inside each other *(fixed 2026-12-30)*

Two equal ellipsoids that mirror each other, as equal ones turned about one point
do, touch at two points on the line where they cross, and that line crosses
itself there. The kernel lost the line at those points. Of 65 such pairs 31 were
refused, and 21 came back as two whole solids inside each other: watertight, with the
overlap counted twice, 2 to 14% too much volume, and reported as 2 separate pieces.
Two turned a quarter about their own middle came back as one body 17% too heavy.

The kernel now ends every arc on the exact point (`vendor/occt-sys/patches/0035`), and
783 of 785 pairs are right to 0.002%. `union-ellipsoids-round-a-point`,
`union-two-equal-ellipsoids` and `union-crossed-ellipsoids` in `eval/cases/` hold them.

A small squashed sphere on a large one, their seams 0.25 mm apart, came back uncut
the same way: the piece of the crossing between the two seams was never walked. It is
now, and `union-ellipsoid-on-an-ellipsoid` holds it.

A union whose separate solids still share material is refused, naming a point in both.
Turn one of the two by a degree, make it a few percent larger, or stop them short of
each other inside a third body.

### A correct solid can mesh as a closed fragment of itself

A model building a unicorn over MCP (2026-09-14) reported that "unions lost the
body" while the report said built and watertight. Reproduced, the union is not
the defect:

```js
union(sphere(10), sphere(10).rotate("x", 90))
```

The fuse returns **4188.79 mm³ exactly** (`BRepGProp`), already one face, and
`BRepCheck` calls it valid. `BRepMesh` then triangulated that face as 198
triangles enclosing **727.70 mm³**, a 10 × 20 × 20 closed fragment: watertight,
one body. Every number the report shows is read off the mesh, as are the
preview and the STL, so all of them described the sliver; only a STEP export
was right.

The common factor is an operand unioned with a rotated or mirrored copy of
itself, so both share one curved surface with different parameterisations —
which a figurine does every time a copy lands on the original. It is three
defects, each in a representation rather than the geometry:

| union with its copy | before | cause | after |
|---|---|---|---|
| `sphere(10)` turned 90° about X, or also moved | closed fragment, 727.70 mm³ | copy's seam left on the face as an INTERNAL wire; BRepMesh meshes only the region it cuts off | 4188.79 mm³ B-rep, mesh 4182.71 mm³ — plain `sphere(10)`'s |
| `sphere(10)` turned 37° or 89° about X | open mesh (4 / 2 edges) | same | same |
| `cylinder(5,20)` turned 45° about Z | open mesh, B-rep 523.60 mm³ | a pass of ours before the merge, gone since, dropped a seam pcurve the other half of the split side still used — pcurves are per surface, not per face | 1570.80 mm³, 3 faces, mesh = plain cylinder's |
| `torus(10,2)` turned 30° about Z | "a mesh with no vertices" | `UnifySameDomain` welds the halves into one face with no wires; BRepMesh skips it | 789.57 mm³ B-rep, mesh 786.57 |

The fixes are in the vendored crates (see their PARCAD-CHANGES.md): after every
unify, `parcad_tidy_faces` drops INTERNAL edges and rebuilds a wireless face
with its natural bounds. `AllowInternalEdges(false)` does not strip existing
internal edges; it only stops the unifier making new ones. Measured over
sphere, cylinder, torus and cone, each unioned with itself turned 30/45/89/90/120/180°
about X, Y and Z and mirrored in each plane: all 84 build and pass both
backstops. In the corpus only `tangent-blend` moved — two internal imprint
lines on its side walls gone, 50 edges to 48, volume unchanged.
`ShapeFix_Shape` also rebounds the torus but leaves the sphere's internal wire;
`ShapeUpgrade_ShapeDivideClosed` makes the sphere BRepCheck-invalid; a finer
angular deflection meshes the same fragment.

The worker keeps three backstops behind this: a mesh that does not close; a
face the mesher left untriangulated; and a closed mesh whose enclosed volume
differs from the solid's by more than `2 · area · deflection`, the most a
tessellation within that deflection can account for. Each names the fix for a
cause not yet repaired: overlap the operands by 0.01 mm instead of letting a
copy coincide. `eval/cases/coincident-*-union*.json` hold the four rows down.

Two guards were tried first and taken out because the defect never reached
them: a union volume floor (result ≥ larger operand) and a volume check across
`UnifySameDomain`. Both read the exact B-rep, which was never wrong.

## Blends, fillets, chamfers and shells

### A blended union of face-touching solids is refused — it used to kill the kernel

Two solids that meet *exactly* on a plane — a hub standing on a flange face, a
gusset landing on a plate — cannot be blended at any radius: the seam has no
corner for a fillet to roll along, and OCCT raises instead of building. That
raise used to escape the bridge and take the worker with it (`SIGABRT`, blamed on
the radius); the fillet boundary now catches it, and the refusal names the
tangency, the overlap workaround, and — probed, not guessed — that no smaller
radius built either. Overlap the solids: bury the hub a few millimetres into the
plate, or blend two solids and union the third on unblended.
`examples/flange.js` and `examples/motor-mount.js` carry the workaround with a
comment; docs/DSL_GAPS.md §4 has the full table of shapes that trigger it.
`eval/cases/refuse-tangent-blend-union.json` pins the refusal, keyed on the
sentence our tangency detection writes, so it also goes red if an OCCT upgrade
rewords the raise that detection reads.

### A boss that pokes out of the far face gives the blend a second seam

A boss placed on the plate's *underside* plane rather than its top passes through
and stands out of the far face by exactly the depth it was meant to be buried:
the union then has two seams, the intended one on top and one round a stub
underneath, and a fillet cannot reach further along the stub than the stub goes.
That is the real ceiling behind a table this entry once carried — 1.88 mm on a
2 mm stub, 3.88 mm on 4 mm — and it reads convincingly as "the blend must be
smaller than the overlap". It is not: with the boss ending *inside* the plate
there is one seam and the radius does not depend on the depth at all, a Ø12 cone
buried 0.5, 1 or 2 mm into a 6 mm plate taking a 4 mm blend every time.

The tell was the bounding box: the part measured 45.08 mm tall and its lowest z
was −5.5, and nobody read the low end because the height matched a plausible sum
— read both ends. And a refusal that names a radius on a seam you did not intend
is telling you about the seam, not the radius. `examples/plate-stand.js` carried
the stubs for one commit; its pegs are now on the top face and buried 3 mm.

### A blend that ends on a face it is tangent to — fixed, and worth knowing anyway

The sibling of the case above, and the origin of a vendored kernel patch. A boss
standing on a plate exactly as wide as itself puts the blend's end against a face
it touches without crossing; stock OpenCASCADE returns `IsDone() == true` and a
solid that will not close. Found rebuilding a Fusion 360 part
(`reference/retainer.js`, gitignored with the export it was measured against):
**22 open edges**, and it looked right in the viewport, exported and measured.

**The trigger is tangency, not the curved seam and not the run-off.** Sweeping
the clearance between a boss and the plate's side walls, on a 20 mm version of
the same shape — every row measured, `blend: 2` throughout, current kernel:

| clearance | result |
|---|---|
| 0 (tangent) | valid, watertight — **fixed** by `vendor/occt-sys/patches/0001-tangent-pinch-corner.patch` |
| 1e-9, 1e-7 | valid, watertight — same fix (the union still builds the tangency vertex here) |
| 3.8e-5 .. 1e-4 | valid, watertight — always was |
| 3e-4 .. 2e-3 | refused, naming a measured fallback (0.25 mm builds at 3e-4, 1.82 mm at 2e-3); a caught SIGABRT before the boundary learned to catch |
| 3e-3 .. 1.999 | valid, watertight — the fillet runs 1.5 mm off the plate and is trimmed |
| 2.0 (= the radius) | invalid, refused by the validity gate (unchanged) |
| 2.001 and up | valid, watertight |

The fillet's width at angle θ is bounded by the plate's side plane, at radial
distance `R/|cos θ|` from the boss axis; at the tangency that equals `R` exactly,
so the strip pinches to zero width. It still has a valid topology — the toroidal
face trimmed by the wall plane, ending at an ordinary vertex where the trim curve
meets the inner contact circle at a finite angle. OCCT's own walking already
computed those points, then its generic corner code threw them away and filled
the corner with a GeomPlate patch; the patch replaces that corner treatment for
this configuration and nothing else. On the 20 mm shape the blend now adds
47.50 mm³ of fillet against the 5.17 the broken cap added, inside an exact
20 × 40 × 30 box, and the full retainer measures 143829.66 mm³ against the
reference B-rep's 143825.6.

**Open edges alone are not a success criterion.** At radius >= 3 this operation
once destroyed 23% of the retainer's volume *while reducing* the open-edge count.
Check volume too — that is why `check_blend` pairs containment with
`BRepCheck_Analyzer`, and why the worker refuses any welded mesh with an open
edge as a backstop that does not depend on knowing the cause. The face-touching
family above is a different defect, still refused rather than fixed
(docs/DSL_GAPS.md §4). `eval/cases/tangent-blend.json` and
`eval/cases/tangent-blend-retainer.json` hold the fix down;
`eval/cases/blend-runs-off-the-edge.json` remains the control proving overrun was
never the problem.

### A chamfer with unequal legs is measured, because a chain takes its first edge's legs

`.chamfer(1.2, { face: "-z", other: 0.4 })` is `BRepFilletAPI_MakeChamfer`'s
own `Add(Dis1, Dis2, E, F)`: `Dis1` on face `F`. `Add` grows a contour from
`E` along every edge that meets it without a corner, and a later `Add` for an
edge that contour already holds is skipped without a word
(`if (!Contains(E) && myEFMap.Contains(E))` in `ChFi3d_ChBuilder::Add`). So
along a chain the first edge handed over decides which side the first
distance lies on, and an edge whose named face is on the other side of the
chain would come out with its legs traded, a valid solid of nearly the right
volume: on the corpus plate the traded bevel differs by 0.40 mm³ in 11,754.

So the legs are read off the result before the part is returned
(`ChamferSides::measured` in `backend.rs`): for each treated edge, the least
distance from the edge to the rail its bevel shares with what each of its two
faces became, and for `angle` the turn between the bevel and the first face.
A leg more than a micron off, or an angle more than 0.01° off, is refused
with both numbers, and the probes below a failed size are held to the same.
The least distance and not the rail's ends, because past a reflex corner of
the outline a rail runs on beyond the end of its edge.

Two things found building it. The faces a history hands back (`Generated`,
`Modified`) do not carry the side the solid wears them on: the first reading
of a 30° bevel was 150°, until the normals were taken on the result's own
faces, found by identity. And an edge names its face the way a selector's
`adjacentTo` does, by the outward normal at the edge's start, or by tag;
exactly one of the two faces must match, and `refuse-chamfer-face-on-no-edge`
holds the refusal that says which selector keeps the edges that qualify.

### A smooth takes more wall than the fillet of its radius

`smooth(4)` looks as round as `fillet(4)` and starts further out: 1.53 × the radius
from a square edge, 6.12 mm where the fillet starts at 4. A curve that eases in needs
that room. So a side with both its edges smoothed has to be at least 3.06 times
the radius wide, and a part that took `fillet(4)` may refuse `smooth(4)`; the
refusal gives the distance and the largest radius that built. On other edges the
distance is 1.53 × r × tan(turn / 2): 10.6 mm for r = 4 where the walls meet at
60°, 3.53 mm where they meet at 120°. `smooth(4, { reach: 1.25 })` starts at 5 mm
and bends more tightly where it begins.

### A smoothed three-edge corner is not even tangent

`smooth()` is a fillet with a different cross-section, built inside
OpenCASCADE's own fillet machinery (`vendor/occt-sys/patches/0006`), so every
part of a fillet it does not change is inherited, the corner construction
included. Where two smoothed edges meet at a vertex the two blends are
intersected, which is right. Where three meet, `ChFi3d` fills the corner with
its generic plate patch, and against curvature-continuous blends that patch
measures 2.8° off tangent with a curvature jump of 12.9/mm, on a solid
`BRepCheck` calls valid: the circular case's spherical corner, by contrast,
meets its cylinders at 8.5e-7°. The harness that measured it is described in
the patch's header.

So the kernel is not asked: `backend.rs` counts the selected edges at each
vertex before building and refuses a `smooth()` whose edges meet three or more
at a corner, naming the corner and the count, and says to `fillet()` those. The
same reasoning removed `.vertices().smooth()` from the language, since every
corner vertex of a solid is such a corner. After every `smooth()` that does
build, the angle and the step in normal curvature between each blend and the
face it was rolled on are measured along every rail, and the build is refused
above 0.05° or 1 % of 1/R; the number is the reply's `curvature_jump_per_mm`.
A G2 corner patch, an n-sided patch with curvature constraints, is the open
item in docs/NEXT.md.

### A sharp shell loses parts a round one builds, and builds a few it cannot

`shell(t, { corners: "sharp" })` shrinks the part with `GeomAbs_Intersection`
joins instead of `GeomAbs_Arc`, so an inside corner of the cavity stays square,
as Fusion's Shell leaves it. Where it builds it is exact: the L block of
`eval/cases/shell-sharp-corners.json` holds 958.000 mm³ to the digit, where the
round default leaves 956.283, 0.18 % apart, which is more than the corpus
tolerates, so a Fusion shell recreated here needs the sharp join to hit its
volume. Measured over every corpus and seed part shelled by 1 mm on 2026-12-30
(`crates/parcad-occt/examples/shell_corners.rs`, one process per part and
join): of 380 scripts, 81 are several bodies and 59 do not build unshelled; of
the 240 left, 82 shell both ways, 37 only round, 5 only sharp (`clevis`,
`doll-chair`, `fillet-past-a-hole`, `slot-nicks-boss`, `smooth-bar-root`), 107
neither, and 9 stop the kernel or run past 60 s with one join or the other,
the walled lofts of splines among them. Nearly all of the 37 have a fillet or a
chamfer that ends on another edge: crossing every pair of offset faces, which
the kernel does since that day, gave round 32 parts and sharp 8.
Where both build, sharp leaves up to 0.71 % more material, the square inside
corners, and takes the same time (medians 63 against 77 ms). Where only one
builds, the other's offset mostly fails to close: a round of the wall's radius
has no room on a fillet or a step narrower than the wall, and an intersection
join runs two faces past each other where a round would have turned. So round
stays the default; a step or fillet narrower than the wall takes
`corners: "sharp"`, and a turned wall is `revolve`'s `wall`.

## Selecting edges

### `adjacentTo: { faceNormal }` also matches a hole's own wall

A rim edge borders two faces: the flat face it sits in, and the cylindrical wall
of the hole. The wall answers to axis-aligned normals, so both end rims of a bore
drilled along X match `adjacentTo: { faceNormal: "+z" }`. On a part with
cross-drillings — `examples/manifold-block.js` — the "opens onto the top face"
query silently picked up two extra rims. Use `at: { z: "max" }` there; the
face-normal form is fine when every hole is drilled along one axis.

### `role: "hole"` does not match a conical opening

A countersink rim is an inner boundary of the top face by any reading, and
`role: "hole"` drops it — `cover-plate.js` selects on `curve` and position
instead. Related to the D-bore case in docs/DSL_GAPS.md §6: the term matches a
narrower thing than its name suggests.

### `generatedBy` names the cut, not the tool

Lineage records the boolean node's tag, so `blank.cut(grooves, shaftBore, grub)`
gives all three tools one name and `generatedBy: "bore"` — the tool's own tag —
matches nothing at all. `timing-pulley.js` asked for `{ generatedBy: "machined",
curve: "circle", role: "hole", at: { z: "min" } }` and passed `expect({ count: 1
})` only because the twenty groove rims beside the bore rim were split into open
arcs by coplanar face splits, and `role: "hole"` wants a closed circle. The
backend now merges those faces (`unified`, in `backend.rs`), the arcs close, and
the same query matches 21 — the assertion had been resting on how fragmented the
topology happened to be. Cut in one tagged step per feature, as `knurled-knob.js`
does, and the name means something.

That merge moves counts elsewhere too, always downward: the D-bore lead-in in
`knurled-knob.js` used to select five arc fragments and now selects the two
curves they always described. A count over fragments is a count over how the
kernel happened to split a face — assert over features.

## Leaning walls and curved surfaces

### A round that runs along the part came out as flat strips

A loaf, a train carriage or a chest lid keeps one outline along its whole length.
Stacked as `loft` sections up z, its round top is one flat strip per section, and
with `smooth` it bulges out of them and is refused. Draw the outline seen from the
end once, width by height, with a real arc, and extrude it along the length:

```js
const endView = [[-20, 0], [20, 0], [21, 28], { through: [0, 42] }, [-21, 28]];
return extrude(endView, 90, { on: "YZ" }); // drawn in y and z, so it lies along x and stands on z = 0
```

That is 90 × 42 × 42 mm in 6 faces, its top one arc. Four ruled sections of the same
loaf made 14 faces, up to 2.28 mm off the smooth curve through them. Cut a sloping
nose or fillet a rounded end afterwards. `loft` is for an outline that changes all
the way: a hull, a vase, a square that becomes a circle.

### A sideways inset of a leaning wall is thinner than the inset

Stepping a section inward by `t` in its own plane makes a wall `t · cos φ`
thick, square to a surface leaning `φ` from vertical. The fitted lamp shade
built as outer sections minus sections stepped in by 1.6 mm measured 1.211 mm
at its thinnest in `measure_wall_thickness` (kind `wall`, not a rim artifact),
and a horizontal inset of one sloped section measured 1.387 mm. `loft(...,
{ wall })` steps by `t / cos φ` from the built outside, so its `loft_wall_mm`
is the wall square to the surface. It now steps along the outside's surface
normal rather than sideways, with the height solved so floors and rims stay
level: the sideways step needed `t / cos φ`, which refused anything within
14° of flat, and a bowl or a dome was impossible to wall.

### A thickened surface's rim leans

`thicken` closes the wall at a free edge with a face along the surface's
normals there, so the rim of a shade whose wall leans is not flat: a flared
shade stood 0.155 mm below its lowest section on a line, and `stands_on` read
0 mm². A print bed needs the flat ring, which is a cut: a slab off each end,
`shade.thicken(t).cut(slab.at(0, 0, rim - 10), ...)`.

### The volume integral misreads a wavy B-spline wall

`Shape::signed_volume` — `BRepGProp::VolumeProperties` with the adaptive
`Eps` — is the reference the mesh backstop compares every mesh with, and on a
wall extruded from a wiggly B-spline it is the number that is wrong. Measured
on a 120-point circle of radius 20 with ±0.15 mm of noise on every point,
extruded 10 (the true disc is 12566 mm³), against the area the curve's own
dense samples enclose by Green's theorem:

| curve through the points | samples × 10 | mesh at 0.01 mm | B-rep, eps 1e-7 | B-rep, eps 1e-10 |
|---|---|---|---|---|
| `{ fit }` at 0.2 mm, 35 poles | 12568.9 | 12564.1 | 12666.6 | within the allowance |
| `{ spline }` (interpolating), 123 poles | — | 12571.3 | 12828.3 | 11947.7 |

The mesh sits where a chord tessellation should, 0.04 % under; the integral
is 0.8 % high on the fit and 2 % high on the interpolant, and *5 % low* on
the same interpolant when asked for more precision — not converging, moving.
Nor is waviness needed: a 36-point cam fitted to 19 poles at 0.05 mm and
extruded 8 read 13045 mm³ against a mesh of 12662 and samples of 12666, and
the field suite's first model spent eleven refused calls on it. The surface
is the culprit, not the curve — `MakePrism` sweeps a B-spline edge into a
`Geom_SurfaceOfLinearExtrusion`, and the same cam as a ruled loft between the
section at its two heights (a `Geom_BSplineSurface` of the same shape) reads
12663.5. So `Op::Extrude` now sweeps every curved outline as that ruled loft
and keeps `MakePrism` for polygons; the three curved extrusions in the corpus
kept their volumes to the recorded digits and mesh in a fifth of the
triangles.
`BRepGProp::SurfaceProperties` has the same trouble one dimension down: on
the planar face a lamp section's fitted curve bounds (131 poles) it read
8488 mm² where the curve's samples enclose 8835, and the inset guard built
on it refused a good inset for "growing". Faces from arcs, planes and smooth
fits of few poles integrate to the last digit, which is why the corpus never
saw it; the backstop's refusal on such a part is a false alarm that reads as
a missing surface, and its message now says so. That was the fixed-order
rule: the adaptive one a reply's area has been read from since 2026-10-13
reads a 331-pole fitted cap to a millionth of Green's theorem over its
samples. Extrusions no longer make the surface it misreads, and the inset
guard measures both its areas by Green's theorem over dense samples of the
wires instead. A sweep along a straight path still can. Fit the curve at
a looser tolerance, or smooth the points, and the integral settles. `eps`
stays 1e-7.

## Printing

### Threads: how an end is finished

Squared off, a thread's 30° flank meets the flat at a knife edge, and the print
check fails every size. `chamfer` on `threadedRod` and `threadedHole` takes a
45° cone off that end (`ThreadEnd` in `graph.rs`), which leaves 75° there. The
cone stops `P/16` inside the root, or `P/16` past a hole's major diameter: on
the root itself it would meet the core along the end's own edge.

**It is an option, and square stays the default.** CadQuery's and build123d's
`IsoThread`, BOSL2's `threaded_rod` and FreeCAD's threaded rod finish an end
unasked, and ISO 4753 draws the chamfered one down to the minor diameter. But
parcad's commonest rod is a bolt with a head on one end, and there the cone is a
groove at the joint: on an M8 with 0.2 mm of clearance, 29.1 mm² in place of
36.9. Nothing in the reply would say so, and every saved part would change. A
square free end fails loudly, and the failure names the option.

**The countersunk cutter's cones are part of its core**, one turned solid the
tooth is fused to once. Two other constructions were measured:

| construction | result |
|---|---|
| each cone fused onto the threaded core | the cutter right to 2e-5, and every through hole it cut left a surface that did not close |
| one turned core, its seam at +X | left-handed, whole turns, both ends open: 1–38% wrong at every one of 15 sizes, caught by the volume gate |
| one turned core, its seam at −X | 1050 of 1050 rods and nuts, M2 to M40 × 3, 1 to 13.7 turns, both hands |

The tooth's faces join at +X once a turn, so a seam there runs through the same
points.

**A tooth is not a thin wall.** Its flanks enclose 60° less the lead angle, a
hair under the 60° from which the thickness sweep reads an edge, so every
thread under M10 failed the print check on its own crest, √3·P/8 across.
`ThreadReading::Tooth` marks that reading, and `ToothCrest` in `print.rs` judges
it by how much of the tooth stands narrower than the 0.3 mm floor: nothing said
where the crest is wider, flagged while at least half the tooth is laid, failed
past that. M4 × 0.7 loses 0.184 of 0.379 mm and is flagged; M3 × 0.5 loses 0.206
of 0.271 and fails.

### A press fit is drawn 0.1 mm a side whatever its size

Models draw a pin pressed into a printed hole by one absolute rule, 0.05 to
0.1 mm a side, so a Ø5 dowel in a Ø4.8 bore stretches the bore's edge 4 %
(δ/r), past what most filaments take once, while a bearing seat at the
same 0.1 mm stretches under 1 %. A printer also makes holes smaller than
drawn, by 0.12 to 0.5 mm on desktop machines, which only the user's own
printer can say. `press_fit` in the verdicts says this for a closed bore
in a printed body past 1.65 % (the lowest strain any datasheet read
allows): ask the user how much smaller their holes print and which
filament it is, with the datasheet's strain and its URL, and write them as
`brief: { holesPrintSmallerByMm, material: { name, strainAtYieldPct, source
} }`; or offer a slit from the bore to the edge (no ring, nothing to
stretch), a looser bore, or a coupon of three bores. `fitsTestPrinted:
true` is the user's word that a print settled it. Never invent the
strain: the note quotes it as stated, with its source.

### A slicer's hole compensation opens a hole by twice its setting

Cura's Hole Horizontal Expansion and Orca's and Bambu Studio's X-Y hole
compensation offset each hole's outline by the value, so the diameter moves
by twice it (Bambu's wiki says so; Cura's and Orca's code offsets the
polygon). Bambu's applies only to closed paths, so a hole lying on its side,
whose layers are open there, is not compensated; PrusaSlicer has only XY size
compensation, which moves the outside too. A coupon printed through the
user's profile measures printer and slicer together, which is what
`holeFits` should hold. The risk is a later change of the slicer setting:
then the brief's numbers no longer hold, and ParCAD cannot see it. The
`holes_note` says so beside calibrated holes: print `holeCoupon()` again
rather than add the two.

### A stepped bridge is cut where the ceiling says

`.bridgeHoles()` is given no hole and no pocket. `stepped.rs` reads the built
solid: a ceiling is a plane facing squarely against the print direction, above
the bed, with a loop inside it; a hole is stepped when probes 0.01 mm either
side of each of its edges find air inside and material outside, half a layer,
a layer and a half and two layers up. A boss, a dimple, a flared hole and a
roof under two layers thick are left as drawn. The strands run along one of the
ceiling's own straight edges, the way that leaves least hanging with the holes
filled in and then the way that bridges shortest. What it cost to get right:

- **The slot stopped 0.005 mm short of a round wall.** An edge sampler puts no
  corner at the far point of a circle and one either side of it, a rounding
  apart along the slot. `band_run` read the zero-width gap between them as the
  end of the ceiling: a 0.0013 mm² crescent of ceiling stayed, nine faces faced
  down instead of eight, and the volume was 3e-4 mm³ off its closed form. Stops
  within 1e-9 are one stop now, and the kernel tests hold the volume to
  1e-6 mm³ so the next such crescent is not read as integration noise.
- **The check could not see a step holding the layer above.** `held_edges`
  probed 0.3 mm below a ceiling's edge, deeper than a layer, so the slot's roof
  read as held by nothing. It probes 0.05 mm below. The whole corpus measured
  the same before and after.
- **A square tangent to its hole builds.** The Fusion add-in this follows
  widens its strips by 1 µm to stay off the tangency; here the tangent cut is
  valid and exact, so the square is the hole's own box.
- **The corners of the square still hang a little, and the reply says so.**
  Each is held on two sides, and the strand measure leaves a fifth of it
  hanging, the tips against the hole: 0.1 mm² a corner round a Ø3.4 hole, on
  strands 0.4 mm long.

`Bridge::stepped_mm2` is the same hanging measure with the steppable holes
filled in, which is what the fix sentence quotes: "`.bridgeHoles()` leaves
15.2 mm² of that ceiling hanging" on `eval/scripts/board-foot.js`, and the
stepped part measures 15.1. It costs 15 ms a hole to build (27 → 321 ms on a
plate with twenty counterbores), and the print measure has eight faces to read
where it had one (107 → 381 ms).

**The fix is a choice put to the user, and the order is by what it costs
them.** A turn that leaves nothing facing down changes no geometry and is read
first; then the step, a turn that leaves less, two bodies split at the
ceiling, a redraw, support. The sentence opens "before changing the part,
offer the user the choice of these with your pick, each one built and
measured, not guessed". What it took a model to find (docs/PERCEPTION.md,
§27):

- **A trick in the reply is the one variant a model builds.** Before the step
  existed 7 trials of 8 built two or more redraws of their own; with it, 8 of
  8 built the step and 3 built anything else. "Build at least two of these"
  did not move that in three wordings.
- **A way out with no number gets one made up, or is not built.** "Two bodies,
  each printed flat side down" came back as "leaves 0 mm² hanging" from 3
  trials of 8 that never built it; it measures 3.7. So the split is measured
  like the turn and the step (`Overhang::split`): the largest overhanging
  face, when it is a flat ceiling no bridge carries whole, is where the body
  is cut, and what would still face down is everything that does now less
  what lies in that plane, which becomes the upper body's bed. It is offered
  only when the cut leaves one solid each side and the upper one stands on a
  tenth of its footprint; a plate on three posts is four pieces and gets
  "split it where it overhangs". With "which leaves 3.7 mm² facing down" in
  the sentence 7 trials of 8 offered the split with that figure, 5 built it
  and none guessed. It costs two booleans: 43 ms on a plate with twenty
  counterbores (107 → 150 ms), nothing where the largest ceiling bridges
  whole.
- **"Leaves none hanging" was a promise the part did not keep.** With every
  hole stepped `stepped_mm2` is 0 and the stepped part measures 0.4 mm², the
  corners of the square. The sentence says "leaves only the steps' corners".
- **Facing down was read as hanging.** A stepped roof faces down on every
  step, so the part stays `flagged` with the area it had, and 4 trials of 18
  that built the step told the user it "still leaves 24.07 mm² hanging". The
  flag now ends "all of it ceilings bridged from wall to wall but for 0.4 mm²
  that hangs" when every face that faces down is a bridge: of 5 trials that
  built the step after that none said 24.07 and 3 quote 0.4.

### A teardrop is cut where the solid says

`.teardropHoles()` is given no hole either. `teardrop.rs` reads the built
solid: a hole is a cylinder seen from inside, its axis one radius along the
face's outward normal from every point of it, lying square to the way up.
Faces on one axis with one radius and touching stretches are one hole. It is
pointed when probes 0.01 mm either side of its circle find air inside at every
one of seven stations along it and material outside the whole roof, 45° each
side of its top, at one or more; where another hole crosses it the roof is
gone and the teardrop runs on through, which is what manifold-block's two
galleries need. The tool is the whole outline, the 270° arc under the hole as
well as the point, so its cylinder coincides with the hole's and the only
tangency, side to circle, is inside one extruded wire. What it cost:

- **`Face::normal_at` is not a unit vector.** It is the surface's derivative
  cross product, as long as the radius on a cylinder; the axis it placed was
  2.25 mm off and no hole was found.
- **The volume integral of the merged bore reads 1.6e-5 mm³ off.** Printed up
  -y the cut is exact before `UnifySameDomain` and 1.6e-5 mm³ off after it,
  with the merged 270° face's area exact to 1e-14 and its edges on the circle
  to 2e-15: BRepGProp's error on that face, not the geometry. The kernel test
  holds the volume to 1e-4 mm³.
- **A flat's middle touches the circle,** so probing along it for material
  over the hole found air at the tangent point and called every roof too thin.
  The probes run up the sides only, each from its tangent point.
- **A compound of tools that cross cuts two solids.** The print check measures
  the teardrop it offers on the solid it would build, and one cut with every
  tool in a compound took 145153 mm³ from manifold-block where one cut a hole
  took 144875, in two pieces: its galleries cross, and so do their teardrops.
  The tools are fused first, then cut once.
- **What it costs.** A cold `evaluate_part` on shaft-coupler, eight holes on
  their side, went from 308 to 396 ms (median of six, under a load of 6.5),
  and on manifold-block from 273 to 383. The first build cut one tool at a
  time and probed seven stations each, and cost twice that; what is left is
  `BRepClass3d` classifying points near the bores, 2 to 20 ms a hole, and the
  one boolean. Only a body with a hole's roof among its overhangs pays it, once
  per shape: the worker keeps the reading.
- **`on` filters what the solid says; it does not say where the holes are.**
  `.teardropHoles({ on: "axle_bore" })` finds every hole the same way and
  keeps those a face of which carries the tag, the cutter's tag followed
  through the cuts. So the seats beside the bore stay round wherever they
  are cut, whatever the order of cut and call. A hole on its side the tag names is never skipped quietly:
  one too near the surface for the point is refused, offering `flat`, and
  so is one with no whole roof. Under `on` the tool is cut carrying the
  hole's tags, so the pointed sides are the hole's too, for `print_check`,
  `tag_extents` and an edge query's `on`. A plain call tags nothing new: a
  check or a selector saved on the cutter's tag reads what it always did.
  `Op` takes unknown fields without a word, so an older host would have
  read `on` as nothing and pointed every hole: the graph requires
  `teardrop-holes-on`, which an older host refuses by name.
  `bridgeHoles({ on })` is the same, naming a hole by its wall or the
  ceiling round it; a named hole sharing a slot with one `on` leaves out is
  refused, the slot running through both.
- **The offer is measured per tag, at most four.** Each tag nearest a hole
  is its own cut and mesh, on the solid `{ on }` would build, so the figure
  a model quotes for "the seats stay round" is the seats' own roofs. The
  four are the tags whose holes have the most roof facing down. A tag whose
  hole is too thin for the point, or has no whole roof, is not offered,
  since that call is refused; one tag on every hole is that tag's call
  alone, one measurement.
  A cold `evaluate_part` on manifold-block, two tags, went from 244 to 304
  ms (median of five, under a load of 15), the keel from 28 to 38, and
  shaft-coupler, one tag on all eight holes, did not move. Subtracting each
  hole's roof from the figure for every hole would cost nothing and be
  wrong wherever teardrops cross, as manifold-block's do.

**A plane at 45° is not an overhang.**
The check counted a face "at or under" 45°, so a pointed hole measured 2r of
side per mm where its roof had been r·π/2, more than before, and a flag on it
offered "split it or plan support" for faces drawn at 45° to print. A plane
within 1e-6° of the threshold is on it now and counts for nothing. A curved
face's triangle is a chord, and a chord whose ends sit either side of 45°
reads 45° exactly while half the surface under it is past the threshold; on
the hinged box's knuckle bores that was 34.2 mm². So the tie was given to
planes only, told by the mesher's three normals at a triangle's corners being
one, and a curved face stayed on its chords until the next paragraph.
chamfer-through-a-tray-wall faced down on its
eight 45° chamfers and nothing else: 970.5 mm² and a 1999.176 mm³ support
prism became 0. That support figure had stood as the sign that a body in
pieces describes every face; `every_meshed_face_is_described_in_its_own_body`
in `serve.rs` holds that fix itself.

**A cone on the angle read half overhanging** *(fixed 2026-12-06)*. Left to
its chords, a cone has no lean of its own: a 45° chamfer round a boss is
triangles that read 44.3° and 45.7° by turns, so the check reported the half
that read under, 64.499 mm² of 128.8, and flagged the part, where the same
chamfer along a straight edge passed. Of the 36 seed parts 12 carried such a
cone and five were flagged for nothing else. The lean is now the surface's
own at each corner of a triangle, from the mesher's normals (`leans` in
`overhang.rs`), and a triangle is cut where that lean crosses the angle
(`under`), for the body, the turn, the split and the teardrop alike. A plane
keeps its chord, which is exact. One tie covers both and is 1e-4°, because
the mesher keeps its normals in single precision: a plane drawn at 40° read
40.0000013° from them. What moved, against closed forms:

- all-but-the-uprights, four bed fillets: 80.344 to 90.182 of 90.308 mm²;
- hinge-bracket, the pin bore's roof: 60.029 to 62.173 of 3.3 × π/2 × 12 =
  62.204;
- hinged-box's base, three bores and the groove's 16: 220.943 to 203.865 of
  204.03.

Each is now a chord under its surface, 0.05 to 0.15 %, where it had been 2
to 12 % off either way. chamfer-round-bed-rim holds the cone at nothing
facing down. A bed relief shallower than the angle, 0.4 up over 1.2 across,
is still overhang by this measure, on a round rim as on a straight one
(docs/NEXT.md, "A bed-edge relief is flagged like any overhang").

### A split is measured piece by piece

The overhang flag offers to cut a body at the plane of its largest ceiling,
and since 2026-12-06 the cut may leave several pieces a side. `cut_at` in
`overhang.rs` takes the body's intersection with a slab under the plane and
one over it, lists each side's solids (`Shape::solids`), meshes every one and
measures it as a body printing on its own bed: what faces down, what it
stands on, its extents. The offer is made when no volume is lost, there are
six pieces or fewer, each stands on a tenth of its own footprint, and together
they leave half or less of what faced down. It carries what it costs: the
area the upper pieces rest on the lower ones by, which is what has to be
glued or screwed, and the smallest piece. `print.rs` withholds it when that
piece is under the 0.8 mm a wall is held to.

`.splitAt(height)` and `.pieces(n)` are the same cut as operations, because a
body returned in several solids is `failed` and an offer nobody can build is
words. `Op::SplitAt` keeps one side of the plane, `Op::Piece` one solid of a
shape in `of` pieces, in order of their centres along x, then y, then z;
asked for another count it refuses and names the count.

A cut across the bed's own plane can follow a line that locks, `.splitAt(at, {
up: "x", seam: "puzzle" })`. That line is cut through the whole of a part, not
through its cut face alone: a region only as wide as the face gave a dog's head
and tail, which stand wider than its waist, to the wrong half in three pieces
(docs/ARCHITECTURE.md, "A seam is the user's line").

What the rules came from, over 288 bodies of the corpus and the examples
(2026-12-05, read with a hook in the measure that is not kept;
`examples/split_survey.rs` lists the offers that remain):

- **37 bodies have a flat ceiling no bridge carries as their largest
  overhang.** With one solid each side the per-piece figure equals what the
  old rule read off the uncut body, on every one of them.
- **Five more are offered now.** Four leave nothing facing down: coin-cups
  (1 + 2), key-box-shades' glasses (2 + 1), stands-on-stubs (3 + 1) and
  voxel-bonsai's pot (4 + 1). Cubism-tree's canopy (2 + 1) leaves 571 of
  1555 mm².
- **A piece that does not stand ends the offer:** a car's wheels, a blade
  under a shade, a shell's five ribs. Past six pieces the cut is taking an
  assembly apart: a plate stand's 14 and 18 pegs, a coin holder's 13 tubes.
- **Half or less, or nothing.** Three splits offered before left more than
  half facing down, timing-pulley 129.7 of 251.1 mm², and are not offered
  now. A share of the ceiling was tried as the threshold first and dropped:
  the joint's area says the same thing in a number the user can weigh.
- **What it costs.** 3 to 13 ms on a body with such a ceiling (median of
  five cold `evaluate_part`, under a load of 9): 205 to 217 on a 1859 mm³
  stem cut in three, 95 to 103 on coin-cups, 56 to 59 on board-foot; nothing
  on a part without one.

**The offer names what its cut leaves thin.** A cut can leave a knife edge
where it meets a chamfer, or a skin where a counterbore stops 0.1 mm over the
plane, and a split built from an offer that said neither turned `flagged`
into `failed`. `thinned` in `overhang.rs` reads each piece the way
`measure_wall_thickness` reads a built one: `edge_wedges` along the cut
face's boundary for an edge with under 60° of material, `close_pairs` for a
face within a millimetre of the cut face with material between the two. The
sentence gives each with its place, "the cut leaves a knife edge at [-4.371,
-13.3, 3] and a 0.1 mm skin at [0.813, -8.423, 3], to blunt and to open or
thicken", and leaves out a skin of the 0.8 mm a wall is held to or more.

- **It says what the check then says.** On the part this was written for, a
  stem outside the corpus whose pocket roof hung 108 mm², the offered split
  builds in three bodies that leave 55.4 mm² facing down, as offered, and
  `print_check` fails them on a 0 mm edge at that same point and a 0.1 mm
  wall. cover-plate's offer names a knife edge at [22.316, 0, 0], where its
  spigot meets the plane at 0°; built, the under piece fails on a feather
  there.
- **Of 25 splits offered over the corpus and the examples, one carries a
  knife edge and three a skin:** cover-plate; board-foot-bridged 0.2 mm, the
  steps' own layer; voxel-bonsai's pad 0.5; key-box-shades' glasses 0.904,
  which is not named.
- **What it costs.** 14 ms more on the stem (215 to 229, median of five,
  load 4) and 1 to 4 on board-foot, coin-cups and the doll's chair, on a cut
  that is otherwise offered and nowhere else.

Not print-tested.

### A sharp corner drawn in an outline failed the print check as a grazing cut *(fixed 2026-12-13)*

A plain five-pointed star, raised lettering with an M or a 2 in it, and engraved
lettering with almost any letter all failed the print check, so export and save
were refused: every point narrower than 60° is a *feather*, material thinning to
0 mm, and a feather was always read as a cut that grazed a feature. Engraved
`PUMP 2` failed twice more, on readings inside the sliver of plate the M's
notch leaves (a 0.145 mm "wall", and a ball under its foot that touched the
floor at 24°).

A slicer prints such a point as drawn, and stops where it narrows under its
line: nothing comes loose and no two spaces join. So the worker now tells a
corner one outline drew from two features that met (`ThicknessSample::corner`):
- *one outline*: some chain of makers from the face to the root is the same
  for both faces (`one_outline` in `perceive/corners.rs`). The first maker alone is not
  enough — two copies of one star cutter share it, and the wedge of plate
  where their pockets cross is an accident (it still fails).
- *a straight edge along an axis*, the seam's sharp stretch, or for a sliver
  whose sides do not meet, the cross product of its two contacts' normals.
- *a point*: the width across, square to the edge, read by lines
  (`RayCaster`) — for a feather from its seam to where it reaches
  `CORNER_TIP_WIDTH_MM` (0.3, the print check's floor), for a sliver walked
  both ways until it ends in a point one way and widens to the floor the
  other (`drawn_tips`); a web widens both ways and is not one. Any other
  reading within 0.3 mm of a tip's narrow stretch, seen along its edge, is
  that tip.

The print check flags such a corner, all of a body's in one line, when its
edge runs the way the body prints (within 1°) and the point lost is at most
`CORNER_MAX_TIP_MM`, 1 mm (`corner_in_plan` in
`print/drawn.rs`). Measured after: the
star, raised `PUMP 2` and engraved Latin, Cyrillic and digits all flagged;
still failed: a hole breaking 0.3 mm through a side (two makers), a drawn 6°
spike (3 mm of point lost), the star lying on its side (edges across the
layers), a 0.2 mm fin (a wall), and the crossing pockets of two copies.
`eval/cases/drawn-corner-tip` holds the point to its closed form, 0.15 / tan 20°
= 0.4121 mm for a 40° corner; `grazing-cut-is-not-drawn` and
`engraved-notch-is-drawn` hold the two sides of the rule.

### A colour running out failed the print check as a wall of 0 mm *(fixed 2026-12-20)*

Each body's walls were judged alone. In a picture printed in colours a wing
ends in a point against the back, and that read as material thinning to 0 mm:
12 of 19 bird drawings laid on a coaster failed, and a failed part has no 3MF.
The nozzle lays the other colour there, so the print is whole.

Judging a `printedTogether` fused into one body would answer it, and the kernel
refused 6 of 36 such fuses. So `perceive/beside.rs` asks of each thin place:
going out of one of its two sides, and never into air, is there room for a line
in another body of the object within 0.6 mm? `ThicknessSample::beside` names
that body and how thick it is there, looked for up to 0.8 mm. The print check
(`in_object` in `print/drawn.rs`) passes a place from 0.3 to 0.8 mm beside 0.8,
flags one under 0.3 mm beside 0.3 or more, and judges any other as before. A
`wall` check counts a place as thick as what is beside it.

What keeps real defects failing, each found by a part that slipped through:
- *a side, and not a foot.* A fin has its plate under it. The look out starts
  0.1 mm clear of the side's rims, and a knife edge is asked all along.
- *another colour, and not its own*, which is round the corner of any wall's root.
- *no air on the way*, past 0.06 mm; a slicer closes 0.098 mm itself.
- *a colour that gets printed.* A piece thin throughout, over 1 mm long, is
  never excused: none of it would be laid.

One body exported alone is judged alone (`Door::writing`): its file has no other
colour to fill in.

`eval/cases/colours-run-out`, `thin-beside-a-colour` and `edge-half-carried` hold
the two sides. A
colour 0.2 mm high all over, which a printer does lay as one layer, still fails.

`Object::inside_by_face` is why the worst of them costs 0.15 s and not 20: a
face says which side of the boundary a point is on, and the solid itself,
0.46 ms a question, is asked only where none can. They agreed on 35 831 points.

## Text and drawings

### An engraved glyph costs the kernel tens of milliseconds

Text is the font's quadratic outlines built exactly, a few faces a glyph,
and each is cut and then measured like any face. 48 labels of a few glyphs
each took 34 s through evaluate_part, against 0.2 s for the 42 holes they
labelled. `holeCoupon` engraves one number per column, shared by the
upright and the side trial, and one name per hole: about 40 glyphs a hole.
A part that labels many features engraves fewer, larger words.

### A drawing is settled first

`svg()` used to build each colour as its shapes cut by every later shape over
them. The kernel refuses, or quietly loses, such a cut wherever two outlines
lie on each other, and drawn art is full of that: a beak that ends exactly on a
circle's rim, a border drawn twice with coordinates rounded to a hundredth.
Two more things in drawn art are no solid at all: a colour that touches itself
at a single point, and a tip whose two edges leave the corner the same way.

Since 2026-12-20 `app/src/svg-regions.ts` makes the drawing one map first, and
each colour is extruded from its own regions, with no cut between colours:
- every curve is split where it meets another; corners, crossings and the ends
  of shared runs within 0.01 mm of each other become one place, and two pieces
  between the same places become one border. Neighbours take the very same
  curve, so they touch and never interfere;
- the regions are walked over what is left, each asked once which shape is on
  top of it;
- a tip or a notch is squared off where it is 0.02 mm wide, a colour that comes
  to one place twice is parted there, and a seam under 0.05 mm wide is dropped;
- a run of straight edges that turns by less than 0.0003 rad is put on one
  line. The kernel welds faces that turn by less than 0.0001 and then reports
  the union as having lost one.

Moving a border for one colour and not its neighbour is the mistake to avoid:
half a micron of overlap reads as two bodies interfering. Every move is made on
the shared piece, before any colour takes it.

Looked at first: `path-bool` 1.0.5 (TypeScript) and `linesweeper` 0.5.0 (Rust)
both cut curved outlines, quickly and correctly, but keep outlines a few
microns apart as two, and leave points and tips as drawn. Through the same
kernel they built 7 and 3 of 17 bird drawings whole; this builds all 17.

### A control on a corner read as a crossing *(fixed 2026-12-20)*

Editors write a smooth corner as a cubic whose first control lies on the corner
itself. Such a curve sets off so slowly that, halved until its neighbour's
pieces are under the resolution, the piece after the corner's starts on the
corner to the last bit, and `section_crossing` took the two for a contact. Only
some coordinates do it. A contact within the resolution of a shared corner is
now that corner.

## Slicers

### Bambu Studio 02.08.02 calls every plain 3MF "invalid config"

Bambu Studio 02.08.02.60 and .61 open any 3MF that carries no Bambu project
config behind a modal, "The 3mf file has invalid config, load geometry data
only": ours, Fusion 360's, the 3MF Consortium's own samples
([bambulab/BambuStudio#11927](https://github.com/bambulab/BambuStudio/issues/11927)).
`check_project_config` in their `Plater.cpp` failed any config without
`nozzle_diameter`, and a core-spec 3MF has no config at all. The geometry loads
intact; the dialog is the only effect. Upstream fixed the check in `926a61e`
and turned the dialog into a toast in `2ba84fc`, both in 02.08.03.66 and later.

Don't silence it by writing `Metadata/project_settings.config`. That is
Bambu's undocumented project format, which `threemf.rs` stays out of on
purpose, and a non-empty config is one Bambu goes on to load as settings.

### How slicers read a 3MF's colours and objects

Measured 2026-12-19 on three coloured bodies in one `printedTogether` and a
lid beside them, from `export_part`:

- **Bambu Studio 02.09.02.65** asks to "simplify colours", reads all four,
  maps each to a filament slot, and loads two objects: the tag of three
  parts in their places, and the lid.
- **OrcaSlicer 2.5.4** loads the same two objects and a filament per colour,
  but colours a whole object only: `bbs_3mf.cpp` keeps one colour per
  `m:colorgroup`, the last, and sets an object's extruder from its `pid`, so
  parts come in uncoloured. Hence a group per colour in `threemf.rs`; one
  group of four gave every object the fourth.

Both drop each build item to the bed alone, so stacked colours must be one
object of parts. Per-part colour in Orca would need Bambu's
`model_settings.config`, which `threemf.rs` stays out of (above).
