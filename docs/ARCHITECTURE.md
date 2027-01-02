# Architecture

Written for maintainers and coding agents working on this codebase, not as an
introduction to CAD.

## The intent graph is the only contract

`crates/parcad-core/src/graph.rs` defines a `Doc`: an arena of `Node`s, a
`root`, and units (always `"mm"`). Nothing in it knows how a shape is computed.
That is the whole design.

```
  script (TS)  ──build()──>  Doc (JSON)  ──occt lower──>  TopoDS_Shape  ──┬──> mesh ──> renders, regions, STL
                                                                        ├──> edges, STEP
                                                                        └──> probes, thickness, tag extents
```

Consequences worth internalising:

- **Primitives are centred on the origin.** Placement is a separate `Translate`
  node. This makes symmetry the default.
- **Tags and selectors, never indices.** A `tag` on a node is the anchor for
  named regions. For exact edge operations, a directional selector such as
  `>Z and >Y and |X` is resolved against the current B-rep; it is not an OCCT
  edge number. A tag resolves to a *set of faces* — the faces of the tagged
  node's result, followed through every later boolean (intersection
  included), blend, fillet, chamfer and rigid motion by the kernel's own
  history, and lost through offset and shell, which hand none on. This avoids
  pretending that a transient topology index can survive a model edit.
- **A node's meaning can differ per backend and that is allowed** — but it must
  be documented. See "blend" below.

### A graph says what it needs

The graph and the host that builds it are often different builds: the editor
bundle of a source tree posting to an installed app, `tools/run.ts` output
handed to a released CLI, a worker from `PARCAD_OCCT_WORKER`. Parcad 0.0.6 read
a part with a rounded section corner as `the graph is not valid: invalid type:
map, expected an array of length 2`, which took half an hour to trace to the
version. So:

- **`requires` lists the features a graph uses that an older host cannot
  read**, each as `{ feature, after, what }`, stamped by `build()` in
  `app/src/dsl/features.ts` from `GRAPH_FEATURES`. Only features a graph actually uses
  are listed, and only features newer than the version that started reading
  `requires` exist at all.
- **A host refuses an id it does not know, in the writer's words**:
  `crates/parcad-core/src/envelope.rs`, `parse_doc`, used by every transport,
  the CLI and the corpus, and by the worker for its own copy. "This part uses
  sections with rounded corners, arcs or splines, which needs a parcad released
  after 0.0.6. This host is parcad …: update it, or point the client at a newer
  host."
- **Everything else that fails to read names the node, the field and the
  fix** — an unknown op, a missing field, a value of the wrong shape — and a
  field no slot reads is refused rather than dropped: serde ignored
  `"chamfer": 1` on a cylinder and built a plain one, which is how a newer
  host's optional field would have arrived at an older one. A selector's query
  object is held to the same rule key by key (`check_query_shape` in
  `selectors.rs`, and `queryShapeError` in the editor, in the same words), and
  an error inside a treatment's flattened `selector` or `vertices` carries its
  own field name, because serde reads that field last and no probe can find it.

**Features, not a schema number.** A version integer would say *that* a host
is too old, never *what* it lacks; it would lock every new graph out of an old
host, including the many that use nothing new; and it would have to be bumped
by hand, where the source tree already carries a version (0.0.6) that does not
describe what it can read. A feature id is exact, and its entry carries the
words and the release a host that has never heard of it needs to print. The
reverse direction is free while features are only added: a graph with no
`requires` is an older writer's and reads as it always did. A feature whose
meaning ever changes gets a new id, and the host can refuse the old one with
its own words.

**What already-shipped hosts do:** 0.0.6 and earlier ignore `requires`, so they
still fail with serde's text on the first entry they cannot parse, and still
silently drop a field they have no slot for. Nothing can change that
retroactively; every host from this one on fails by name. 0.0.7 and earlier
also drop an unknown key inside a selector's query, so a new query key is a
graph feature too. `GRAPH_FEATURES`'s
`after` is the last release that cannot read a feature — a fact at the time it
is written, not a guess at the next version number.

Adding a graph feature is a row in `GRAPH_FEATURES` and an id in
`envelope::FEATURES`; `every_graph_feature_is_stamped_and_read` in
`parcad-host` fails until both exist and a script that uses the feature stamps
it. `eval/cases/graph-states-what-it-needs.json` pins what one part stamps.

### A part may be several bodies, and they stay several

A script that returns an object of shapes — `return { base, lid }` — builds a
graph whose root is `Op::Bodies`, a list of `{ name, child }` over each body's
own subgraph. That op is the root or nothing: `Doc::topo_order` refuses one
anywhere else, because a boolean or a treatment over the group would have to
fuse the bodies to mean anything, and "these stay separate" is the one thing
the op says. Nothing joins, mates or constrains one body to another; each sits
where its script placed it, which is the cheap end of multi-body and all of it
that exists. Joints, assembly hierarchy and instancing across parts are out by
decision, in [OP_ROADMAP.md](OP_ROADMAP.md).

The B-rep worker builds each body with the same `build_node` a one-solid part
uses, meshes and checks each one on its own — a body whose mesh does not close
is refused naming the body — and concatenates the meshes into one reply, with
each body's run of triangles recorded in `Success::bodies`. Host-side,
`parcad_occt::measure_bodies` cuts that run back out and measures it with the
code that measures a whole part, so a body's volume and the part's are the same
kind of number and the bodies sum to the part; the same function serves the
app's snapshot (`named_bodies`) and the eval corpus. Every pair is measured on
the exact solids with `fit_between`, the measurement behind `check_fit`, and
reported as `between_bodies`: `clear` by a clearance, `touching` over a
contact area in so many patches, or `interfering` by a shared volume and the
depth one reaches into the other — a clip drawn through the body it clips onto
is a design error the number states outright. Two bodies whose enclosing
boxes are apart share no volume, so that pair goes straight to the distance
and skips the boolean that would have said so. The verdict alone is not the
answer either way: a volume is not a depth, and `touching` is the same word
for a seated face and a corner (docs/PERCEPTION.md §20). STEP writes
each body as a product of its own, its solids under the body's name and in its
material's colour, placed in one assembly (`opencascade::step::write_step`); 3MF writes each body's welded
triangles as its own named object, so a slicer can place the halves apart
(`parcad_occt::body_meshes`, `parcad_core::threemf`); STL writes every body's
triangles into one file, and `export_part`'s `body` picks one body out by
rebuilding the graph with that body as the root.

The part-level `bodies` count keeps its meaning — free-standing closed pieces
of the whole mesh, one for a part — and for a part in named bodies it should
equal their number. Which of those pieces is an *accident* is a per-body
question: each `named_bodies` entry carries `pieces`, one when that body is
intact, which is what separates a union that quietly left a body in two from a
second body that was meant. Tags, `on:`/`between:` queries and directional
extrema all resolve inside the body being built and never across two, by
construction: a body never enters another body's lineage, and a treatment
cannot take the group as its child.

Region maps, `tag_extents`, `probe_part` and `measure_wall_thickness` run
body by body: a crossing, a point and a thin spot each name the `body` they
are in.

**A group is a name over bodies, and nothing built reads it.** An object
inside the returned one, `return { base, display: { ring, glass } }`, groups
the bodies in it, to any depth. Each body keeps its own name, unique over the
part, and carries the groups it is in as `NamedBody::group` (the `body-groups`
feature), so a part grouped or not is the same solids, the same files and the
same print. What it changes is what a reader handles at once: one row to fold,
hide or light in the window's tree and the chat viewer (`app/src/body-tree.ts`),
one name for a tool's `bodies`, and one name in a check. A name is a body's or
one group's and never both, so a check that says it means one thing. `clear`,
`clearOf`, `moves` and `sameInEvery` read every body of a group: one check, which
fails once, at its worst pair (`Check::pairs`, `judge_pairs`). A contact, an
overlap and a motion are between two bodies, and refuse a group by listing what
is in it. A group has no frame and moves nothing.

**A composable `group({ ... })` moves several unfused bodies as one unit.**
When a sub-assembly must be rotated, placed onto a tilted frame by its combined
bounds (`.in(frame, "bottom")`), or mated by a shared anchor (`.mate()`),
`group({ pcb, usb })` emits `Op::Group` and `Op::GroupMember` (the
`composable-groups` feature). Rigid transforms (`translate`, `rotate`, `mirror`,
`scale`, `place`) and `define_anchor` apply to every member in lockstep while
keeping their solids unfused, with distinct materials, marks (`.bought()`,
`.made()`, `.printedUp()`, `.reference()`), lineage, and checks intact.
Single-solid ops (`.fillet()`, `.chamfer()`, `.shell()`, booleans) refuse a
group by naming its members and pointing to `.body("name")`. When returned
under a key (`return { tray, board }`), `build()` expands its members via
`Op::GroupMember` under `NamedBody::group: ["board"]`, so it automatically
acts as a return-tree group in the UI and checks too.

**A part carries its own checks, and the verdict is read first.** A script
may return `checks: [...]` beside its bodies, `return { bodies: { base, lid },
checks }` — `{ clear: ["top", "stacks"],
atLeast: 0.2, why }`, `{ interferes }`, `{ touching }`, `{ wall: { min },
ignore, on }`, `{ size: { max } }`, `{ standsOn: { atLeast } }`, `{ bodies }`,
`{ watertight }` — and `build()` stamps the list on the graph as a top-level
key beside `requires` (`Doc::checks`, gated by `envelope.rs` and the
`part-checks` feature id, validated against the part's body and tag names in
`Doc::topo_order`). `Doc::brief` rides beside it the same way — what the part
is *for*, from `brief: { envelope, budgetCm3, ... }` beside the bodies
— and is judged on every build by `parcad_evaluation::brief`, whose verdict
is in every solid reply whether a script declares one or not. A brief is
never a door: a part is over its envelope for most of the time it is being
designed (docs/PERCEPTION.md §21). A check lives in the graph and not in a tool argument so
that it travels with the part: the coin-holder session
([COIN_HOLDER_REVIEW.md](COIN_HOLDER_REVIEW.md), B2) kept its checks in
throwaway scripts and shipped a version they had never run against. It is
judged in `service::evaluate`, after every build, by
`parcad_evaluation::checks::judge` over the snapshot the build produced —
`between_bodies` for the pair checks, the snapshot's size, bed contact, piece
count and closure for the rest, and the thickness sweep at the check's own
threshold for `wall` — and the verdict is the snapshot's **first** field
(`checks: { verdict, passed, failed }`), which is why `serde_json` keeps
struct order here (`preserve_order`): the first thing in a reply's text is
the thing a model reads. `evaluate_part` never refuses over a failed check;
`export_part`, `save_project` and a saving `edit_part` go through one door
(`service::Door`) that refuses unless `allow_failing: "<reason>"` opens it,
and the reason is echoed in the reply. The window's own save is not gated:
the person saving can see the red line in the report.

**`print_check` is the second verdict, judged in the same place and read
through the same door.** Two parts shipped as STLs with defects the thickness
sweep finds at once, because the sweep was a tool a model had to remember
(PERCEPTION.md, "The print-check round"). So `service::evaluate` judges `parcad_evaluation::print::
judge` right after the author's checks, on every build whether or not anyone
asked: the sweep at 2000 samples and the 0.8 mm process minimum on the build
the worker keeps (every feather and every wall between two faces that do not
meet is certain at any count), plus the `collisions` the build carries — for
each cut, what it took from every tagged feature of its base besides the one
it took the most from, measured in `backend.rs`'s cut arm on the exact solids
by intersecting the removed material with each feature's own solid, which the
lineage now carries (`EdgeLineage::solids_by_source`) and moves with every
transform. Under 0.3 mm nothing prints and the verdict is `failed`; a wall
between that and 0.8 mm, and every collision, is `flagged`. The snapshot's
first fields are the two verdicts (`Verdicts`, flattened): `checks` keeps its
place first, and `print_check` moves ahead of it only when it alone fails, so
whichever fails is the first thing in the reply and when both fail both are
named at the top. `Door` reads both slots and refuses a `failed` print_check
the way it refuses a failed check, through the one `allow_failing` argument;
a flag passes the door and is listed. `evaluate_part` never refuses.

Overhang is the third thing `print_check` reads, and it is measured per body
in the orientation the body prints, never the part's: `.printedUp("-z")` on
the shape a returned object names lands on `NamedBody::printed_up` (feature
id `print-orientation`, a unit vector, refused on a reference), the way
`.reference()` does, and a body that declares nothing prints as drawn, +z.
The worker (`parcad_occt::overhang`) reads each solid body's mesh face by
face against that axis: a face's angle to the bed is exact on a plane and
sampled on a curved face's triangles, faces under 45° that are not on
the bed sum to `unsupported_mm2`, the bed and the footprint are taken in the
same orientation (which is why the coin holder's assembled top plate no
longer reads 0.4 % on ten stubs), a planar ceiling whose neighbours reach
what lies beneath it on two sides is a `bridge` with its span and drop, and
the support prism — every overhanging face extruded to the bed, fused, the
body cut out, clipped above the bed — is one exact volume, built only when
every overhanging face is a plane (forty NURBS prisms fused took a thread
past its budget). It is reported,
never judged: a face exactly at 45° is listed, and a body with any
unsupported area is a `flagged` finding naming its orientation, its worst
face and its bridges. Reference bodies and surfaces are not measured.

A body that is not printed is not measured as one either.
`.made(sheet(18))` and `.bought("...")` land on `NamedBody::made` and
`bought` (feature id `body-process`). The worker skips its overhang, and the
host's `print::judge` holds it to its process (`Holding`):

- **Bought:** nothing is judged, because the shape stands in for a catalogue
  part.
- **Sheet:**
  - It has no bed, no overhang and no FDM wall band.
  - A wall under `floor_mm` still fails, and so does a feather sharper than
    a saw's 45° bevel. A 45° rip or a 40° mitre (a 50° wedge) is a cut, not a
    defect.
  - A sheet body in several pieces is flagged.

`prints_on` is judged on the printed bodies alone, each by itself, and the
reply's `not_printed` line names the rest. docs/SHEET_GOODS.md is the larger design
this is the first step of.

Pieces are the fourth, and the first a reader meets. A body whose mesh is
several free-standing pieces (`Tessellation::pieces`, the same walk that
counts `bodies`) has each piece listed with its bounds, volume and height
above the body's bed in the orientation the overhang uses —
`print::pieces`, host-side, walked only when the snapshot's counts say a body
is split. The one shape a script returns unnamed, in several pieces, is
`failed`: a plate stand whose slots cut its base into strips exported with
`bodies: 9` beside `print_check: passed`. A named body in several is
`flagged`, because a name is how a script means several — the control box's
seven caps. A piece that starts above its body's bed is `failed` either way;
a slicer prints it in mid-air.

**The orientation is measured in, not exported.** A save used to also write
`print/<body>.3mf` beside `part.js`, each body turned onto its print face,
and the window offered the same as an export. That is removed, deliberately:
every slicer orients and arranges for its own bed — OrcaSlicer and Bambu
Studio score candidate orientations off the mesh, PrusaSlicer has Place on
Face — and one of the 28 parts in `examples/` declares `.printedUp()` at
all, so for the rest those files were the 3MF export split per body and
dropped to z = 0, which is the first thing a slicer does on import. What is
ours is upstream of the mesh: the overhang, the wall and the collisions are
measured on the exact solid in the orientation the part declares, and handed
to whoever is authoring it. `export_part` with `open: true` is the one call
that ends a session in the user's slicer.

**A reference body is measured and drawn, and is not the part.** The bodies
a check talks about — a stack of coins, a tipped coin at a mouth — are marked
`.reference()` on the shape the returned object names (`NamedBody::reference`,
feature id `reference-bodies`; a method rather than a list, for the reasons in
its doc comment). The worker builds a reference like any body, measures it
alone and against every other body, and its faces wear
`Material::reference()`, a translucent blue the window draws as it draws any
material and an agent's render draws at the same opacity whether or not a
view asked for materials. Everything that says what the *part* is leaves it out:
`BuiltPart::shape` (so `check_fit` and the compound), the STEP file, `Success::
part_indices` (so `measure_brep`, STL, 3MF and the corpus read the same
triangles), `Assembled`'s topology and kinds (so `faces`, `edges` and `kind`),
`describe`'s volume, watertightness and centroid, and `perceive::bodies_of`
(so a probe or a thickness sweep never reads material inside a coin). What
keeps it: `named_bodies` (with `reference: true`), `between_bodies` and the
window's mesh. The
corpus case `reference-stack` pins `bodies: 1` and the tray's volume beside
a `clear` check against the stack that passes.

A rendered view is framed on the part alone — `Evaluated::bounds` is the
snapshot's, so the frame, the ruler and a section's default plane never
widen to a reference. That came from one picture: a 300 mm wall returned
beside the 36 mm bracket that mounts on it framed every view, and sat between
the iso camera and the bracket, so the render was a blue square under a
100 mm rule.

The rasteriser depth-tests a reference against the part in a layer of its
own (`Surface::reference_bodies`, `GeometryBuffer::front` and `behind`,
with `TriangleOwners` saying which bodies those are for the host, the CLI and
the corpus alike) and draws it as the window does, see-through blue at
`Material::reference()`'s opacity: hidden where it is behind the part, laid
over it where it is in front, and over the nearest other reference behind
it, so a wall between the camera and the bracket still lets the bracket
through and a plant in front of a wall does not take the wall's colour. The part's own pixel stays in `image` under a
reference, so tag regions, `model_point` and the cut fraction read the part
alone. Until 2026-11-10 a reference was drawn behind the part whatever the
depth said, and pots standing on a shelf read as buried under it.

Each such view says what it did — `framed_on`, `references_out_of_view`
(measured off the pixels, so a reference the frame cut off entirely is named
rather than inferred missing) and `framing` — and a part with no reference
gets none of the three. The window, which frames on the snapshot's bounds and
draws a reference as translucent blue, needed none of this.

**`note()` is the one channel out of the sandbox, and it says what it is.**
A script computes real engineering — mouth widths, tilt angles, pin
positions — and none of it was visible in any reply, so one session encoded
a string's length into a body's Y coordinate to read it back
([COIN_HOLDER_REVIEW.md](COIN_HOLDER_REVIEW.md), §2.6). `note(label, value)`
collects in `dsl.ts`, the runner hands the notes over beside the graph
(`__parcadTakeNotes`, in `script.rs`'s runner and `engine.ts` alike), and
`Script::notes` lands on the snapshot as `notes: { source: "from the script,
not measured", values, dropped }`. The `source` line is the feature: a note is
a requested value, the exact thing "report measured values, not requested
ones" warns about, and the reply segregates it so a model cannot quote one as
a measurement without saying so. Capped at 40 notes and 2000 characters in
the sandbox, with the excess counted, so it cannot carry the script back out.

### `blend` is a boolean, then a fillet

A `blend` is "do the boolean, then fillet the edges the boolean created": no
bulge, a true rolling-ball fillet, and the seam's faces carry the lineage of
the faces the edge lay between. The other defensible reading of "round this
join by 6 mm" — a smooth-minimum of two distance fields, which bulges by
roughly `k/4` — was what the deleted implicit backend built, and the reason
renders once depicted a part 3 mm wider than the one measured. There is one
reading now, and everything a user or an agent sees or measures is it.

### Selected edge and corner treatments are exact-only

`shape.edges(">Z and >Y and |X").fillet(2)` is a B-rep operation: `>Z` and `<Z`
select edges whose centres are at a global directional extreme, `|X` restricts
the result to straight edges parallel to X, terms combine with `and`, and a
selector that finds nothing is rejected rather than silently falling back to an
array position. Selection is on the kernel's logical edges, never on mesh
vertices that happen to be nearby.

`shape.vertices(">X and >Y and >Z").fillet(2)` selects the single corner at those
three extrema. The 3D OCCT builder accepts edges, not a vertex, so the backend
expands that vertex to its exact incident edge set just before construction — the
source intent stays a corner while the builder does its real rolling-ball corner
construction. Vertex selectors support only extrema at present: their Boolean
provenance has not yet been made durable.

Object selectors express topology facts that directional extrema cannot. The
bracket's
`shape.edges({ curve: "circle", role: "hole", adjacentTo: { faceNormal: "+z" } })`
selects every closed circular inner loop bordering an upward-facing face, keeping
the four upper hole rims coupled to their geometry as holes move or multiply
while excluding lower rims, outside bosses and open blend arcs.

Every selectable edge also knows the angle its two faces make, read from the
face's outward normal and the edge's direction of travel in that face's wire:
`dihedral: "convex"` is an outside corner — "break every edge" —
`"concave"` an inside one, `"smooth"` no corner at all, the boundary an
earlier fillet left. A seam is no selectable edge; see "Edges are the kernel's,
not inferred". `parallel: "z"` is the object form
of `|Z`, and `longerThan` keeps a sliver out of a cosmetic pass. **A fillet or
chamfer leaves smooth edges out unless asked for them by name**: a rolling
ball has nothing to build on where two faces already meet tangent, and
selecting one was the commonest way a cosmetic pass failed, with a message
that named only a count. Every treatment failure and every `expect` mismatch
now lists the edges it means, shortest first — position, length, curve kind,
corner — which is what turns a bisection into an edit.

A query can also say *where* to look. `on: "lip"` keeps only edges bounding a
face of that feature, and with `on` the `at` extrema are measured among the
feature's own edges rather than the document's, so `{ on: "cup", at: { z:
"max" } }` is the cup's top rim wherever the rest of the part reaches.
`between: ["arm", "hub"]` keeps edges with one face from each: the seam, and
only the seam, after the union that made it. Both read the face lineage
described under tags above; a name with no live faces is refused with the
names that have some. A face merged from two features at a coplanar join
carries both names, so `on` reaches across such a join; the boundary the
merge erased is not one a name can keep.

### Why a plain edge index is the wrong foundation

`op#3.edge[2]` is an ordering convention, not an identity: a Boolean, a fillet or
a parameter edit can split, merge, delete or reorder the output edges under it.
Not a quirk of this kernel — Fusion's `BRepEdge.tempId` is documented as valid
only while the owning body is unmodified, and Onshape answers it the way this
project does, with provenance (`qCreatedBy(featureId, EntityType.EDGE)`). `>X`
has the same problem in a smaller way: it means "whatever is rightmost in the
current result", an identity only when rightmost is genuinely the design
intent.

- [CadQuery selectors](https://cadquery.readthedocs.io/en/stable/selectors.html)
- [Fusion temporary edge IDs](https://help.autodesk.com/cloudhelp/ENU/Fusion-360-API/files/BRepEdge_tempId.htm)
- [Onshape FeatureScript query examples](https://cad.onshape.com/FsDoc/library.html)
- [OpenCascade topology naming and evolution](https://dev.opencascade.org/doc/refman/html/_t_naming_8hxx.html)

### Selector strength is intentional

No one selector kind is universally strongest: each encodes a different kind of
design intent. An authored reference should say why an entity matters, not where
it happened to land in a kernel-owned list.

| kind | example | use it when | stability |
|---|---|---|---|
| spatial | `>X and |Z` | the intent is truly "the rightmost vertical edge" | relative to the whole current part |
| topology | `{ curve: "circle", role: "hole", adjacentTo: { faceNormal: "+z" } }` | the intent is a class of feature such as upper hole rims | relative to the current topology |
| provenance | `{ generatedBy: "mount_holes", curve: "circle", role: "hole" }` | the intent is specifically an entity produced by a named Boolean operation | carried through later exact Booleans; refused after unsupported history |
| corner vertex | `>X and >Y and >Z` | the intent is every incident edge at one outer corner | relative to the current part; no Boolean vertex lineage yet |
| ordinal *(planned, fragile)* | `{ generatedBy: "mount_holes", orderBy: "radius", nth: 1 }` | a deliberately ordered tie-break is really part of the intent | changes if the result set changes |
| viewport ID | `edge@42` or `vertex@13` | inspect, hover, debug, or copy a selector suggestion | one evaluation only; never script input |
| target-preview ID | `target@3.0` or `target-vertex@3.0` | show the exact pre-treatment target under an editor cursor | one preview request only; never script input |
| treatment history | `edge@42 → .fillet(…)` | click a final curve generated by an exact fillet/chamfer to focus its source call | one evaluation only; never script input |
| face makers | `faces[7].made_by` | go from a face to the calls that made it, and from a call to its faces | one evaluation only; never script input |

The source-facing reference is therefore a **named operation tag**, combined with
a topology query and an optional cardinality assertion:

```js
drilled.edges({
  generatedBy: "mount_holes",
  curve: "circle",
  role: "hole",
  adjacentTo: { faceNormal: "+z" },
}).expect({ count: 4 }).fillet(0.8);
```

`expect({ count })` validates the selector result in the exact backend before the
operation changes the solid. `generatedBy` follows created Boolean section edges
plus OCCT's modified and deleted edge relations through union and difference;
other topology-changing operations clear that relation and an attempted lookup
fails rather than guessing. A raw ordinal remains an escape hatch only: it must
be explicitly sorted, visually marked fragile, and never replace a semantic or
provenance reference.

### Source-to-viewport target preview

Placing the editor caret anywhere in a treatment's selector, expectation, or
method call (`.fillet`, `.chamfer`, `.smooth`) asks the isolated
worker to resolve that node's target against its **input** B-rep, and draws those
exact curves in gold over the finished part; a `vertices(...)` target also draws
the selected corner point. Against the input, because a treatment usually
consumes or replaces its input edges and highlighting final `edge@…` values would
suggest a false correspondence. The preview follows parent translations,
rotations and scales, repeats when a graph node is reused, and is strictly
diagnostic: source selectors remain the authored reference, `target@…` and
`target-vertex@…` are ephemeral inspection IDs.

The editor takes a treatment's source range from its parsed syntax — it does not
persist the location in the intent graph or infer it from `Error.stack`, whose
format varies between browser JavaScript and Tauri's WebKit runtime.

### Which nodes made a face

Every evaluation says, for each face of the finished part, which graph nodes
made it: `FaceSummary::made_by`, one chain per maker. A chain starts at the
node that made the face (a primitive, or the fillet or chamfer that generated
a blend) and lists every op applied to it since, each an input of the next,
up to the root of the face's body. Node ids are the graph's own, so the
editor's map from node to script line turns a chain into the calls behind a
face.

It is read off each operation's own history, the way a tag's faces are, but
as one record for the whole shape (`FaceMakers` in `backend.rs`) that every
node seals as it finishes: what a child's faces became keeps their chains,
and a face no history accounts for was made by the node that returned it.
That is exact for a fillet's blend and honest for an op that keeps no
history: an offset made every face it returns, and a shell made its cavity
while the outside stays the child's. A face merged from several makers'
faces lists each of them, so a reader never gets one maker where there were
two. A cache hit reports the ids of the document that hit it, and every
corpus case is held to the rule that each chain is a path of inputs ending
at its body's root (`protocol::made_by_faults`). docs/DEV_GOTCHAS.md, "Which
node made a face is not a tag per node", has what it cost to find out.

The window reads it against each node's creation stack (`app/src/provenance.ts`):
a face's story is its first maker's chain, told one script line per step, and a
line that is the body of a helper called from more than one place gives way to
its caller, because it cannot say which of them the face came from. ⌘ over the
part lights the face's feature and scrolls the editor to the line that made it;
⌘-click pins the face, moves the caret there and numbers the story in the
gutter and on the scrollbar, and ⌘-click again steps up it; the pointer over a
line lights what that line made. All of it is in the code and on the faces
themselves: nothing floats over the part or rides the cursor. The marks name
lines of the build that made them, so an edit clears them until the next one.

### Edge treatments are a feature family, not an edge-selector trick

The current API applies a treatment to an **edge-set or corner-vertex target**:

```js
shape.edges({ generatedBy: "mount_holes", role: "hole" })
  .fillet(0.8);
shape.edges("|Z").smooth(4);
shape.edges(">Z and >Y and |X").chamfer(1.0);
shape.vertices(">X and >Y and >Z").fillet(1.0);
```

Selection (`edges(...)` or `vertices(...)`) is intentionally separate from the
geometric recipe: selectors say *what* changes; the treatment says *how*.

| source operation | exact support | extensible recipe |
|---|---|---|
| `.fillet(radius)` | tangent (G1), rolling-ball | setback, variable/chord/asymmetric size laws |
| `.chamfer(distance)` | equal distance, or unequal legs with the face the distance lies on named (`{ face, other }`, `{ face, angle }`), both legs measured on the result; planar corner | miter and blend corners |
| `.smooth(radius)` | curvature-continuous (G2) between two faces, measured, with a `reach`; refused where three meet | a G2 corner patch |

In the graph both are a `fillet` node, whose recipe says `continuity: "tangent"`
(G1) or `"curvature"` (G2). The fillet `corner` describes
how several selected edges are solved at a shared vertex: `"rollingBall"` or
`"setback"`. Chamfers independently have `"chamfer"`, `"miter"` and `"blend"`
corner policies. Unsupported but valid recipes are rejected by the exact backend
rather than being accepted and ignored.

The G2 blend is a section law inside OpenCASCADE's own fillet machinery
(`vendor/occt-sys/patches/0006`): a Bezier between the rolling ball's contact
lines whose curvature at each contact point is the face's own and starts with no
rate of change. It is a phone's corner: it eases in, runs along an arc, and eases
out. `smooth(r)` is as round as `fillet(r)`: its middle is the middle of that
fillet's arc. It starts `reach` times further out, 1.53 unless the script
says otherwise, by rolling a ball of 1.53 r, and that room is what lets the
curvature climb once, hold still and fall once. Started where the arc starts, a G2
section has to climb to 1.31/r, sag to 0.84/r and climb again, which shows as two
bands in a reflection; that is what `smooth()` built until 2027-01-01, and a part saved
before then changes when it is built again. 1.53 is where a phone's corner starts,
which people ask for by name; `smooth()` passes within 0.4 % of r of that corner,
0.014 mm at r = 4, and its arc bends 1.073/r on a square edge where the phone's
bends 1.074/r. The phone's is three curves with a short straight between them, and
this is one, so nothing shows where they would join. It stays one hill to
within 0.6 % from 15° to 172° between the faces. After building,
`backend.rs` measures the angle and the step in normal curvature between every blend and the face it was rolled on, along every rail,
and refuses anything that is not tangent or steps by more than 1 % of 1/R; the
number is the reply's `curvature_jump_per_mm`. Where three or more smoothed
edges meet, the kernel's corner patch is 2.8° off tangent, so that selection is
refused before the kernel is asked. research_notes/g2-blend.md has the prior
art and the measurements.

`.smooth()` is the one way to write it that `read_docs` and the editor show, so a
model has nothing to choose between. `.squircle()` and a fillet's
`continuity: "curvature"` still build, for the scripts that say them.

Keeping the target separate leaves further targets as first-class additions
shared by every treatment rather than special forms of `EdgeSelector`: edge sets
and corner vertices today, and a planned full round, which replaces a centre face
with a transition between two side-face sets.

## One kernel, and what the second one left behind

For most of this project's life there were two backends: an implicit one —
every op lowered to a signed distance function, evaluated and meshed by
[fidget](https://github.com/mkeeter/fidget) — and the exact one. The implicit
path was *total*, it always returned something, and that was its undoing: it
refused every edge treatment, loft, sweep and helix by name (33 of 41 parts
in a real project folder), read `blend` as a different shape, dropped fillets
from every probe and wall-thickness answer and called the result an upper
bound. Once probes, rays, thickness, tag extents and renders all ran on the
exact solid and the field suite read them SOUND, `sdf.rs`, fidget and the
`implicit` half of every eval case were deleted (`2c08506d`).

What stayed in `parcad-core` from that side is the part that never depended on
a field: the rasteriser and its section capping (`render.rs`), the region
colouring (`tags.rs`), mesh statistics and STL (`mesh.rs`), and the ambient
occlusion pass (`occlusion.rs`, ported from fidget and MPL-2.0 for that reason
— NOTICE.md). Everything geometric lives in `parcad-occt`, behind the worker.

`parcad_occt::evaluate` is allowed to refuse, and the CLI's `--brep` and
`--depth` still parse and say they do nothing.

## The B-rep kernel runs in a child process

`crates/parcad-occt/src/host.rs` is the reason this crate is split in half.

OCCT signals failure by throwing `Standard_Failure`, which the fillet boundary
catches in C++ — the vendored wrapper's `ParcadEdgeTreatment::build` — returning
the kernel's own words and turning every known abort into a refusal. What no
catch helps with: OCCT can also segfault on degenerate input and spin for minutes
on a pathological fillet, and `catch_unwind` covers neither. So the worker is a
separate binary, and every outcome — including the ones OCCT expresses by killing
the process — comes back as an `OcctError` variant:

- `Rejected` — the kernel understood and said no. Actionable.
- `Crashed` — it died. `stage` is the last **breadcrumb** the worker printed to
  stderr before going down, which is the only evidence of what killed it.
- `TimedOut` — still running past the deadline (default 20 s).
- `Host` — we couldn't start it or couldn't read its reply.

For an agent that will routinely ask for a fillet larger than the material can
take, this is the difference between a bad answer and a dead session.

**The reply travels via a temp file, not stdout.** OCCT writes progress banners
to stdout — the STEP writer alone emits hundreds of kilobytes — so stdout is a
channel we neither control nor can parse. The worker announces each reply with
an `@reply <path>` line on stderr, beside its breadcrumbs.

### One worker serves many requests

A worker used to be started per request and exit with its reply. It now
serves: started once, kept in a pool of at most two while idle (a window and
an agent are two callers at once; a third is kept apart for the work a window
does behind the part on screen, `on_a_worker_aside`), and handed request after request as
`Frame`s, one per line of stdin. A worker that crashes or is killed at the
deadline leaves the pool; the next request starts a fresh one, and the
supervision is what it was — `host.rs`'s tests still drive a shim that hangs
and one that dies, plus one that answers twice and one that dies between
answers.

Which idle worker takes a request matters as much as what it holds: the one
whose cache was last filled from the same document, else the one used last
(`Worker::take`). The pool used to hand out the oldest, which sent a part's
requests to two workers in turn once anything had started a second — a
thumbnail is enough — and each built and measured again what the other held
(docs/DEV_GOTCHAS.md, "The oldest idle worker took every other request").

What the worker keeps between requests is a **build cache**
(`backend::BuildCache`): every subtree it built, keyed by what the subtree is
— its ops and tags with child indices blanked, and its children's keys — and
by the translation pushed down into it. An edit rebuilds the nodes it changed
and the operations above them; a probe or a thickness sweep of the part just
built builds nothing; an evaluate of an unchanged part is its mesh alone. A hit
counts as a use of everything beneath it, and what the last few documents have
not touched is dropped: eight of them while the worker holds under 256 MB, two
past that. It is documents that are counted, so a probe or another step of a
sweep ages nothing. A leaf the backend builds at the origin and then moves into
place — a revolve, an extrusion, a loft, a sweep, a torus, a thread — is kept
at the origin as well, and the same leaf anywhere else, or moved by an edit,
is that build moved (`moved_from_origin`): the same solid moved the same way,
so a repeated letter or a patterned boss is built once. Anything above a leaf
stays keyed by where it stands, since a boolean computed at another place is
not the same numbers. The keys are remembered by node id for one document, so a request
that builds two — `check_fit` — builds the second under keys of its own, and a
node of any other document is built without the cache (docs/DEV_GOTCHAS.md). Measured on `examples/plate-stand.js`, whose blended union is
2.7 s of its 3.2 s build: the same part again 475 ms, a ray probe 122 ms,
and a change to the slot chamfer at the root 697 ms against 3.2 s cold. An
edit to a peg still costs the blend above it, which is where the time is. A
cached build answers an edited graph exactly as a fresh worker does — status,
volume, topology and every tag extent, measured on five example parts each
edited at the root, edited at a leaf, and unchanged.

Beside the build cache the worker keeps what it **measured**
(`serve::MeasureCache`): each body's mesh, checks, face and edge report and
overhang, and each pair's fit, under the body's build key. A build that hits
every node used to mesh, check and describe every body again and measure every
pair again, which on a part in 25 bodies was all of the time: a colour change
cost 9.5 s of kernel and now costs 49 ms, and a change to one body re-measures
that body and the 24 pairs it is in, 8.5 s to 1.4 s (release worker under
`taskpolicy -c utility`, medians of three). Three things keep a kept
measurement honest. It answers only for the shape it was measured on
(`TopoDS_Shape::IsSame`), because the mesh is on that shape and tag extents,
the fit and an export read it there; a body the build cache dropped and built
again is measured again. What the request says and the body does not is never
kept: a face's tags and material, and which treatment made an edge, are
applied to every reply from the part just built, so a renumbered document
names the new node. And an `uncached` request builds in a cache of its own, so
a thumbnail neither reads these nor ages them. Proven the way the build cache
was: for a 25-body assembly and a one-body keycap, the same graph and two
edits of each answered by a warm worker and by a fresh one, compared field by
field with the timings left out (the differences found are in
docs/DEV_GOTCHAS.md, "A warm worker and a fresh one differ in the thirteenth
digit, and in which of two equal clearances they name", and are the build
cache's own).

A motion check is kept the same way, one unit at a time. A `turns` or
`slides` check is its moving body against each body it names, and a
mechanism's check each pair it names; a clearance pair whose moving body
travels more than `SPAN_MM` (60 mm, read off the body's box) is cut into
equal spans of its range. Each unit (`motion::Pair`) is swept on its own
with a budget of its own, so what it measures is its two shapes' and its
span's alone. The worker keeps each unit's sweep under the two bodies' build
keys and the motion (`MeasureCache::motions`), on the shapes it swept, and
sweeps the units it does not hold side by side (`par::map_with`), longest
first by what each took last time. Every body a sweep reads is meshed afresh
on a copy of its own (`Shape::bare_copy`, kept with the rest), so its pieces
never depend on the mesh a window or an export left on it; each unit then
works on `Shape::private_copy`s of those, because a depth reading is a boolean,
which may widen tolerances on its arguments in place. The check is folded from
its units in the order it names them, and the first that hits or cannot be
held decides it; a unit after that one is stopped at its next measurement.

Two shortcuts keep a sweep off the kernel where the kernel has nothing to add.
**A face the turn carries onto itself** (`motion/round.rs`: a surface of
revolution about the axis, bounded only by circles about it) is measured once
for the whole turn, on either side of the pair; before, a ring round a round
holder was posed until its budget ran out, since a gap that never changes leaves
every step's bound the same distance short. **The meshes choose what is
measured** (`motion/nearby.rs`): a mesh lies within `STRAY_MM` of its face, so a
step the meshes hold is not posed, and one they do not is posed against only the
pieces that could be nearest. A kernel distance past what the meshes allow is
measured again against every piece. Neither changes a number: every distance
reported is still the kernel's. In 340 000 steps of the corpus's motion checks and
a 66-body desk controller's 77 pairs, each measured both ways, no reading differed
by 1e-7 mm.

A request of motion units has a soft deadline and a hard one
(`MotionsWithin`): units not in by the soft one are left for the next request,
except the first one not yet in, which goes on to the hard one, nine tenths of
the request's time, so the worker answers before its host stops it and keeps
what it swept. Until every unit is in, no check that moves a body passes:
the snapshot says so in `measuring`, the MCP reply opens with
`still_to_measure` (`motion_pairs_left`, and to call again, or to raise
`timeout_s` when a request finished no unit), and the door refuses an export as it
does for body pairs.

A check fails as soon as one unit does, though, since nothing the others measure
could save it. A unit that fails its check ends the request after as long again as it
took to find, two seconds at the least (`motion::Failing`), so a check of a few
seconds is still read whole and always names the same pair. What the units that were
in say is folded into `motions_so_far`, and the judge makes a failing
`ChecksReport` of it whose `so_far` says how many units it rests on and how many
checks have no verdict: the door refuses with it, a variant counts as failing by it.
It is never kept with the build, so the next request measures on and can only make
it worse; a corpus run, which has no deadline, reads every unit. The window, which
shows its last checks until the new ones are whole, does not show it yet.

A tool call starts its units in three quarters of its kernel
time; the window steps two seconds at a time, giving the one unit it always
finishes the most this host allows. On a 56-body desk controller with 22
motion checks (iterate worker under `taskpolicy -c utility`, load 13 to 19),
before spans and deadlines, an edit to one key went from 152 s to 2.5 s and
the part opened cold from 180 s to 110 s, every reply the old one byte for
byte, as for every corpus part with a motion or mechanism check. Spans and a
mesh of the sweep's own moved two corpus readings in their last digits, within
the 0.005 mm (`LOCATE_MM`) a sweep locates a pose to, and made the window, a tool call
and the corpus agree on them, which a body's earlier mesh had kept apart.

Workers and the host's own few builds in memory end with the process, so a build
is also **kept on disk** (`crates/parcad-host/src/disk_cache.rs`): the mesh, what
was measured of it, and the verdicts reached, up to 512 MB or 128 parts, the
oldest dropped first. A part opened again after a restart is drawn from there
without the kernel. An entry is found by the graph, the fineness of its mesh, and
the two programs that made it — a digest of every source the host judges with
(`build.rs`), and of the worker binary itself, so a rebuilt OpenCASCADE, or a
print check worded anew, is never answered from before. Nothing of a hosted
account is kept there, because its folder expires and is deleted whole: a hosted
server keeps more of them in memory instead, by weight (`service/builds.rs`,
docs/HOSTING.md, "Sizing"). No worker
holds a part read back, so the window has one build it in the background
(`service/warm.rs`) for the first edit to find. `PARCAD_BUILD_CACHE_DIR` moves the
folder, and set empty turns it off.

The process floor — spawn, request, reply file — was never the cost: 11 ms
warm on the smallest part. The tag extents and face report added to every
reply are, at 14 ms on the bracket and 123 ms on the plate stand, and both
are computed once per body rather than once per tag.

### Movements

A part moves on one drive (`mechanism: { lever, slider }`) or in several named
ways (`mechanism: { "left key": { key0, keel0, puck0 }, ring: {...} }`), and
the graph says which: `Doc::mechanism` or `Doc::movements`, read together
through `Doc::linkages`. The name is data in a list rather than a second level
inside `mechanism` so that a host from before it refuses the graph by its
`named-movements` stamp and an older viewer, handed a snapshot, finds no
`mechanism` and draws no slider.

**A movement is measured with everything outside it as drawn.** A `moves` check
is read over each movement that moves one of its bodies, a report each with the
movement's name, and fails once, at the worst. That is what a slider shows, and
the product of every drive with every other is not a sweep that finishes. It is
also why no body is in two movements (its pose would be the sum of two drives
and neither sweep's) and why a `pushes` pair split across two is refused: one
body pushes another on one drive. The kernel is asked per movement, and
`Linkage::name` never reaches it, so an edit to one key sweeps nothing of the
others and a new name sweeps nothing at all.

**One set of rules says how they play**, in the window and in a chat:
`Movements` in `app/src/movements.ts` (what a rebuild keeps, what stopping
does) under `ui/movement-rows.tsx`, a row beneath the part and never over it.
Up to two movements get a row each; more share one row and a switch, because
twelve sliders under a chat's part left it half the height. In the window
`app/src/standing.ts` poses the bodies, there since the Print view stands the
same bodies on the bed.

### Built side by side

A part's bodies are built on threads of their own, and so are the heavy shapes
one body joins (`backend/ahead.rs`, on the threads of `threads.rs`). Nothing the
request's answer is made from moved: the threads only fill the build cache, and
the code that answers on one thread then runs as it always did and finds
everything built.

- **What may share a thread.** OpenCASCADE is safe on two threads only while no
  shape is reached from both. Pieces of the script that have any subtree in
  common are therefore one group, built in script order on one thread from a
  cache of its own, and the caches are joined at the end. So no shape, and no
  maker chain (`Rc`), is ever in two threads' hands.
- **One shape returned many times** is such a group: a folding fan is one stick
  turned 25 times. It is built once, and then its bodies are drawn on several
  threads too, those that hold any topology in common on one
  (`Shape::held_at`), since that is where a mesh is written.
- **When it is skipped.** Fewer than two groups with enough work and fewer than
  two bodies to draw, a machine of one core, or a browser tab.
- **Small parts.** A thread takes the next piece when it is done with one, so
  many small bodies share a few threads. Of 76 parts with several bodies, 34
  were drawn at least a tenth sooner than one body at a time and none later.
- **How many threads.** At most twice the cores at every level together, each
  with an 8 MB stack a hosted worker's cap counts whole. Where the system
  refuses one, the threads that did start do its work, or the one that asked does.
- **The body pairs** are measured on the same threads once every body is built
  (`serve/pairs.rs`), and a breadcrumb names the pair it is about.
- **A refusal** is the one the script meets first, whichever thread met its own
  first, in the same words. A piece after a refused one is given up.
- **A crash** names the operation it was in. Each thread writes its own
  breadcrumbs, but a dead process cannot say which thread killed it, so the host
  asks again with `one_at_a_time`, inside the same deadline, and reports what
  that says; where the time runs out first, it reports the crash.
- **The kernel's own leftovers.** About twenty file-level variables in
  OpenCASCADE were shared by every thread; patch 0020 gives each thread its own.
- **Memory.** glibc gives every thread a pool that keeps what the thread freed,
  and threads that share one wait for it. So a worker has a pool a core, and no
  more than its cap has 256 MB for (`resident::share_pools`). It had two from
  0.0.78 to 0.0.90, for a cap of 1.25 GB, and six cores then built no sooner
  than three: docs/DEV_GOTCHAS.md, "Two memory pools".

What holds it to the same answer: `examples/side_by_side.rs` builds graphs
beside each other and compares each reply with the one built alone (389 graphs,
none that differs only beside others), and the same tool built with
ThreadSanitizer finds nothing shared between two groups. An 85 MB reply for a
rocket engine of 4,777 faces is the same bytes both ways.

On a 14-core Mac that engine's first open went from 18.4 s to 5.8 s. With four
cores and a hosted worker's cap, 25.9 s to 14 s; a radial aircraft engine of
8,891 faces, whose bodies are quicker to build than to mesh, 13.6 s to 9.1 s.
The fan, built and drawn on the Mac: 0.39 s to 0.16 s.

**The bodies are shown as they are finished.** The thread that built a body
meshes it, writes the mesh to a file and says so on stderr (`DRAWN`), and the
host keeps it under the name the window gave its evaluation
(`service/arriving.rs`). The window asks `GET /api/arriving/{name}/{seen}`, which
waits until there is something new, and draws each over the part's last picture
(`app/src/arriving.ts`). For the two to agree the picture says what box it was
framed on (`parcad:framed` in the PNG). Only a part's first draw does this: an
edit keeps the last good part on screen. Nothing on these bodies is measured or
can be picked, and the whole part replaces them.

### The feature split

`parcad-occt` builds by default as *just the host half* — no C++ at all. The
`kernel` feature pulls in `opencascade` and enables `backend.rs` and the worker
binary. The app and CLI depend on it with default features, so an everyday
`cargo build` never touches OpenCASCADE. `tools/build-worker.sh` builds the
worker and drops it beside every application binary, which is where
`host::worker_path()` looks (override with `PARCAD_OCCT_WORKER`).

## Post-condition verification instead of an allow-list

OCCT's `offset_surface` will happily return a **valid-looking but wrong** solid:
it silently drops bodies on booleans, and `offset_surface(+3)` can hand back an
inside-out shape whose next offset then runs backwards. None of this raises.

`backend.rs` therefore checks its own work. Offsetting by `d` must move every
bounding-box extreme by exactly `d` — `offset_slip()` measures the violation and
the operation refuses above `SLIP_TOLERANCE_MM` (0.05), naming the millimetre
error. This turns a class of silent wrongness into a loud refusal, which is
strictly better than an allow-list of "shapes we think are safe".

Fillet and chamfer get the same treatment through `growth_slip()`, one-sided. A
fillet removes material at a convex edge and fills a concave one; a chamfer only
cuts. Neither can move a bounding-box extreme outward, whatever the shape or the
selection, so the result must fit inside the solid it started from. Without this,
`box(10,10,10).edges(">Z").fillet(8)` returned a 14.95 × 14.10 × 10.54 mm shape
and no error — a radius that does not fit produces a wrong answer rather than a
refusal. At radius 5 the same call reports not-done, which the caught boundary
turns into a refusal naming the largest radius measured to build; both outcomes
are in the eval corpus, because they are different failures.

Two lowerings exist for the same reason:

- **`Offset` of a cuboid** is lowered as *grow + fillet all 12 edges to r*. That
  is not an approximation of a Minkowski sum — for a box it **is** the Minkowski
  sum, exactly, and it avoids `offset_surface` entirely.
- **`Shell`** is `solid − solid.offset_surface(−t)`. The wrapper's `hollow()`
  needs a face to open and produced a *shrunken solid* rather than a hollow one
  (measured: 64×39×22 became a solid 60×35×18 with six faces).

### Work is skipped on a proof, never on a sample

The same kernel that is checked afterwards is also the slow part, and the
ways of making it faster split cleanly in two. Some leave out a computation
whose answer is already known: the answer is then the one the kernel would
have given, and a build's reply is the same bytes. Others change what the
kernel computes (a finer polyhedron, a face split before a boolean, fewer
starting points for a search) and every intersection curve moves in its last
digits, when it does not move further. Only the first kind is taken.

"Already known" means proven. Two shapes whose enclosing boxes are apart share
no volume (`Reach`, `Shape_bounds_enclosing`). An edge proven clear of a face
has no intersection with it for a boolean to look for (occt-sys patch 0009,
`IntTools_Apart.hxx`). A loft proven inside its sections' extent does not
bulge out of it (`Shape_proven_within`). A point inside a face of a union's
result is on that result (`Shape_face_grid_off`). Each proof encloses geometry
in boxes that are certain to hold it, control points and analytic bounds, and
answers "not proven" for anything else, at which point the kernel is asked as
before. A box of sampled points proves nothing, which docs/DEV_GOTCHAS.md,
"`BRepBndLib::Add` does not enclose the shape", found out; and docs/DEV_GOTCHAS.md,
"An edge beside a B-spline face cost a boolean thousands of searches", has a
shortcut that looked like a proof and was not.

Work spread over cores is held to the same rule. A unit is handed to a thread
only when nothing it computes reads another unit's result, and the results are
combined in the order one thread would combine them: the faces of a thickness
sweep, of an integral, of a face description, the runs of a point
classification (kept only when the classifier says no run's answer rested on
the points before it, occt-sys patch 0010). docs/DEV_GOTCHAS.md, "A sweep reads one
shape from every core", has each and what it bought; "Body pairs are measured
side by side, each on copies of its own" has what the pairs rest on.

What this buys is measured on the part that asked for it, a car-shaped keycap
of two 55-section lofts and 26 recesses: 7.4 s of build to 4.8 s, and a
reply of 2.3 MB that is byte for byte the old one, timings apart. What it does not buy
is the rest: pairs that do meet, and the point-in-solid rays of
`require_inputs_kept`, cost what they did then.

## A walled loft, and lofts through fitted sections

A loft whose sections are each one closed `{ fit }` over the same number of
points is not handed to `ThruSections`. `skinned.rs` builds it as Piegl &
Tiller's *compatible skinning* (§10.3), with the arithmetic in
`parcad-core/src/skin.rs`:

- **One parameter per authored point, shared by every section** — each
  section's chord-length parameters, averaged — so point `i` is at the same
  `u` in every section and the author's pairing is the surface's.
- **One knot vector for every section.** Each is fitted by least squares on a
  *periodic* cubic (`PeriodicFit`): a closed outline has no seam to
  constrain, and with parameters and knots shared, one factorisation fits all
  of them. The knots follow the parameters (Piegl & Tiller eq. 9.69, closed),
  so every span holds the same number of points: uniform knots over points
  whose spacing varied 4:1 left spans empty long before the points ran out,
  and a pleated section that fits to 0.0007 mm was refused at 0.163. The span
  count is the fewest that holds every section's tolerance, measured point
  to curve, without a loop: doubling from 4, then halving the gap to the last
  count that fell short, up to the most the points allow. Nothing is unified
  or inserted afterwards. The periodic curve is handed to OCCT as the clamped
  cubic equal to it.
- **The surface interpolates each column of poles across the sections**, at
  `v` = the section's height scaled to [0, 1]. Interpolation reproduces a
  linear function, so height is exactly linear in `v`: every horizontal plane
  cuts the skin along one `v` iso-curve, and a floor or a rim is one.
- **The faces are made and sewn here** (`opencascade::skin::Skinner`): a band
  per stretch between sections, each on its own segment of the surface —
  split even when smooth, because the mesher took 102 s on one lamp skin as a
  single face and 18.7 s in bands, and segmented because a boolean's
  `UnifySameDomain` welds faces that share a surface back into one (docs/DEV_GOTCHAS.md)
  — and flat ends bounded by the skin's own iso-curves.

`loft(sections, { wall })` adds the inside, and the pairing is what it is for.
Two skins lofted independently through a section and its inset each bulge
their own way between sections: a 15-section lamp built as two smooth lofts
and a cut measured **0.001 mm** of wall in eight places. Here the inside is
fitted on the same parameters as the outside, on a refinement of its knots
(twice as many spans, and four or eight times when the wall measured below
misses — an offset turns tighter than its curve, at a convex tip by the whole
wall), through targets the backend computes from the *built outside*: at
several parameters between each pair of points and at rows between each pair
of sections, the point `t` along the outside's inward surface normal. Each
target is the offset of the outside at `(u, v')`, with `v'` solved so the
target lies at its row's height, so both skins keep height linear in `v` and
a floor or a rim is still one iso-curve of each; `u` is shared exactly, and
`v'` differs from the row's `v` by at most `t` of height. There is no limit
on lean: a bowl's floor 9° off flat walls like a vase's side. What the
geometry forbids is refused by name: where the profile bends tighter than
`t`, the inside's height stops rising with the outside's and would fold. Below
a closed end no rows are made — the inside starts at its floor — and at an
open end the outside is continued by its end span to be stepped from.
(A horizontal step of `t` is only `t · cos φ` thick square to a wall leaning
`φ`: the fitted lamp built that way measured 1.211 mm for 1.6.) The step is
then corrected twice by the wall it made, measured square to the outside at
each target's foot, and the result answers to one measurement:
`Skinner::measure_wall_reaching`, from a grid of points of the inside to the
nearest point of the outside, searched only within a knot span (or the `t`
of height the step can shift) of the *same* parameters — the matching
stretch of wall, never a ray that crosses the cavity. At an open end the foot
is held to the edge and the distance is taken along its normal, which is the
wall continued.

A ruled loft reports `facet_sag_mm`, how flat its facets are: the furthest
its walls lie from the smooth loft through the same sections, measured both
ways — on a skinned loft between the ruled and the smooth surface through
the same pole rows (`skin::facet_sag`, a Gauss-Newton foot from the same
parameters), otherwise between the `ThruSections` solid and the smooth one
OCCT builds through the same wires, from a grid on every face to the other's
boundary. Two sections have none: the smooth loft through them is the ruled
one. It is the number for what a person judged by eye: the owner saw faint
horizontal lines on a 768 px render of the 41-section ruled lamp, whose
shade measures 0.139 mm (its cavity 0.176 mm, which the part reports as the
larger), and none on the smooth lamp. `ruled-facet-sag` holds it to a closed
form.

A closed `{ fit }` section anywhere else — an extrusion, a revolve — is
fitted the same way, as a loft of one section (`skinned::fit_closed`), and
built as a B-spline edge with its deviation measured again on the edge.

Whether the skins cross themselves or each other is decided on their poles
before they are sewn (`skin_crossing`, docs/VALIDITY_CHECKS.md): height being
linear in `v` makes it a question about plane curves at each height, which
halving Bézier patches settles exactly in milliseconds, where the kernel's
self-intersection check spent 16 s on one pleated shade.

The measured range is reported as `loft_wall_mm`. Thinner than 95 % of `t`
anywhere is refused, naming where; thicker than `t` by more than 5 % or the
sections' own fit tolerance, whichever is more, is refused too, because a
smooth inside rounds a turn it cannot follow and the author allowed curves
that much slack. Ends are open by default — the wall ends in a flat ring, a
lampshade or a sleeve — and `bottom: "closed"` / `top: "closed"` put a floor
`t` thick there, cut from the inside at `v = t / height`. A wall takes only
fitted sections: corners and arcs have no points to step, and their inset is
already `inset()`. An open end on a wall that nearly lies flat is a knife
edge, since the ring is level: `walled-shallow-shade` (11° off flat) measures
a 0.098 mm feather at its rim.

Which way the solid faces is stated, not classified: the skinner is told the
outward direction at one point of the outside (`set_outward`), turns the
sewn solid to match and checks the face it presents there.
`BRepLib::OrientClosedSolid` shoots one ray from a face and trusts its
farthest crossing; through a pleated shell of dozens of walls 1.2 mm apart it
missed one and reversed a solid that was right, and every report read the
volume unsigned. A skinned loft is therefore not classified afterwards; every
other construction is (`facing_outward`), and the mesh backstop in `serve.rs`
refuses any closed mesh shell wound against its nesting, whatever built it
(docs/VALIDITY_CHECKS.md).

## Surfaces

A shape may be a *surface*: faces with no inside, and free edges — edges
bordered by one face — where it ends. The owner reversed the old "surface
modelling is out of scope" because some forms are only natural as surfaces: a
shade of separate blades has free edges, and a closed skin never can. What a
shape is, is measured rather than declared (`surfaces::kind_of`, from
`Shape::census`): no solid is a surface, a solid with no loose face is a solid,
and anything else is refused at the body as *mixed* — return the two as
separate bodies. `crates/parcad-occt/src/surfaces.rs` builds every surface op;
the OCCT half is `vendor/opencascade/include/surfacing.hxx`.

**Making one.** `surface_extrude`, `surface_revolve`, `surface_loft` and
`surface_sweep` take a *curve*: the same entries a section takes
(`section::resolve_curve`), open by default — from the first corner to the last,
nothing joining them — or closed. A surface's outward normal lies to the right
of its curve's direction of travel (seen from +Z for a loft or an extrusion,
in the profile plane for a sweep or a revolve), which is the outside of an
anticlockwise outline; every builder probes the built shell near the curve's
start and turns it over if it faces the other way, and refuses a shell the
kernel's checker rejects. `thicken`'s `out` and `in` are read against that
normal. A loft of curves that are each one `{ fit }` over the same number of
points is skinned like a fitted solid loft — one shared knot vector, one
parameter per point (`skin::PeriodicFit` closed, `open_fit::OpenFit` open) — and
cut into faces of at most 32 knot spans along u as well as at every curve,
each face its own segment of the surface: the mesher took 470 s on a pleated
shade in whole bands and 5 s in segments, and `UnifySameDomain` samples a
face's whole underlying surface for every neighbour it compares.

A smooth surface loft reaches past its curves where the shape it describes
turns or swells between them — its extreme lies between two curves, not on
one — so `graph::surface_loft_extent` widens the curves' box by the furthest
one curve's box moves from the next's, and the backend measures the built
surface against that box and refuses past it, naming the side.

**Editing one.** `patch` fills every closed loop the selected free edges make:
the exact plane where the loop is flat, otherwise `BRepOffsetAPI_MakeFilling`,
whose boundary's distance from the edges is measured and refused past the
mesher's 0.01 mm (`patch_gap_mm`). `stitch` sews at a tolerance the script
states and closes the result into a solid only when it has no free edge and is
one sheet — measured, with `solid: true` to refuse otherwise, listing the free
edges. `trim` splits with `BRepAlgoAPI_Splitter` and keeps the pieces on one
side of the tool: a plane's normal side, a solid's inside, a surface's front,
each piece classified at a point inside it; a tool that cuts nothing, keeps
everything or keeps nothing is refused. `split` keeps every piece.
`offset_surface` and `thicken` run `BRepOffset_MakeOffset` (skin mode, and
thickening), shell by shell; `thicken` "both" offsets the surface back by half
first. Before either builds, the surface is sampled on a grid in every face
and refused where the offset would fold: where the distance times the
curvature toward it reaches one, naming the radius. After, the wall is read
at every sample as the largest ball centred midway through it
(`NearestBoundary`): a wall built right reads its thickness; a fold of the
surface running into the wall reads thinner; a skin the kernel dropped reads
nothing. More than 1 % off anywhere is refused, and the range is
`thickened_mm`. Names follow each face through all of these by the kernel's
own history (`FaceHistory`, with the side walls a thickened edge makes
inheriting its face's names); `generatedBy` does not.

**What a surface reports.** No volume, watertightness, bed or print fit:
`kind: "surface"` and `surface` — area, free edges and their length, loops,
sheets. The worker's backstop for a surface is the one that fits it: the
mesh's own open edges must run as long as the free edges do, chords of them,
and no longer. Booleans, fillets, chamfers, offset and shell refuse a surface
operand naming `.thicken(t)`; `measure_wall_thickness` refuses a surface and
skips one in a mixed part; STL and 3MF refuse, STEP writes it. `probe_part`
never calls a point on a surface `material` and lists every place a ray
passes through one. Between a surface and another body `between_bodies`
reports `clear`, `touching` or `crossing`, the last when splitting the surface
by the other body cuts it.

## Meshing: weld before you measure

OCCT triangulates **face by face**, so every shared edge arrives as two
coincident vertex copies, and a perfectly closed solid then reports "NOT
watertight — 2238 bad edges". `Tessellation::weld(1e-3)` merges coincident
vertices and drops degenerate triangles; both the CLI and the app call it before
computing mass properties or stats.

## Edges are the kernel's, not inferred

The viewport draws OCCT's own edge curves rather than guessing creases in screen
space, and it draws the same edges a selector counts: both read
`backend::logical_edges()`, over `Shape::logical_edges` in the vendored crate.
Three kinds of kernel edge are the representation's rather than the part's, and
are no edge there:

- a *seam*, where a closed surface's parameterisation wraps and one face borders
  the edge on both sides. Without this every bore has a line down it; for the
  bracket it takes 77 curves down to 67;
- a *split*: two faces that meet with the same tangent plane and the same
  curvature along it — a loft's bands, a torus in two halves, the flank strips of
  a thread, a `smooth()` blend and the faces it runs into. "The same" is the
  tolerance `smooth()` is built to, well above a blend builder's round-off
  (docs/DEV_GOTCHAS.md, "A smooth blend drew half of its boundaries");
- a sphere's degenerate pole.

A fillet's boundary, where the faces are tangent and the curvature jumps, is an
edge. The reply marks it `tangent`, and a look draws it lighter than a crease.

And a vertex where only such an edge ends is no corner, so the two pieces of one
curve meeting there are one edge: a sphere's seam runs into the rim of a bead
fused onto it and used to halve that rim, for the viewer and for `expect({
count })` alike. "One curve" is decided exactly — the same kernel curve, or equal
lines or circles — and anything else stays apart.

## The app

### One application, two windows, and one with none

The capabilities and both hosts are `crates/parcad-host`, a crate with no
Tauri in it. `app/src-tauri` embeds it and adds a window and an IPC adapter;
`parcad serve` embeds it and adds nothing, which is what the Homebrew formula
runs as a service. The frontend reaches the router through an `Assets`
provider — Tauri's resolver in the app, a copy of `app/dist` compiled into the
CLI — so there is still exactly one frontend build and no host can serve a
different one. `parcad tools` and `parcad call` are then an MCP client of
whichever host is running: the CLI does not carry a second list of tools, it
asks `/mcp` for the one there is.


The desktop process hosts its own UI and API on `127.0.0.1:4242`
(`PARCAD_HTTP_PORT` to move it). A browser pointed at that port is not a reduced
build: it loads the same frontend bundle Tauri embeds and calls the same Rust
functions the webview calls, so there is no such thing as a browser-only
limitation to learn.

```
  webview  ──Tauri IPC──┐
                        ├──> crates/parcad-host/src/service.rs ──> core / OCCT worker
  browser  ──HTTP────────┘
```

`service.rs` owns every capability; `lib.rs` and `http.rs` are adapters that add
nothing. That split is load-bearing: the browser build was previously a frozen
`dev-geometry.json` fixture, and each capability the editor gated on `inTauri` —
editing, backend choice, exact target preview, both exports — was a difference
the user had to discover. The frontend now reaches the backend only through
`app/src/backend.ts`, which chooses a transport and nothing else.

There is also exactly one description of an evaluation. `service::evaluate`
builds an `EvaluationSnapshot` — size, bounds, mass, topology counts, mesh
quality, tags, treatments, unused nodes, the backend that measured it — and every
transport serialises that same value: MCP as the reply to `evaluate_part`, the
two windows as the `snapshot` field beside the mesh they draw. No transport, and
nothing above `backend.ts`, computes a measurement of its own. Both halves of
that rule have been broken — `mcp.rs` rebuilding the summary from raw graph JSON
and looking for `smooth` and `squircle` nodes, which have never been ops; the
editor assembling its own from a raw `PartReport`.

A window asks for that description in two steps, so a part is on screen once
it is meshed rather than once everything about it is measured. `evaluate`
with `measure_later` (`service::evaluate_first`) replies with the mesh, its
edges and faces, and a snapshot that holds the rest only where this build
already has it; `measuring` names what it does not. The worker drew that reply
alone (`Request::drawing`): each body tessellated, checked for a closed and
outward-facing mesh and its faces described, but not its exact volume and
area, the overhang, the tag extents or the body pairs — on a one-body keycap
those were 2.6 s after a 0.09 s mesh. `measure` (`service::measure_next`)
then does one more of them: the bodies finished on the worker that meshed
them, with the brief and the tag extents; up to a second of body pairs
(`fit_pairs`); the checks, which read both; the print check. Each is kept with
the build, and each reply is the snapshot as far as it goes. The window
(`measureRest` in `engine.ts`) calls it until `measuring` is empty, and the
last snapshot is the one `service::evaluate` returns, which is what a model's
`evaluate_part` still gets in one reply. Two consequences. The steps stay
inside the window's evaluation cycle: an edit meanwhile waits for the step in
flight, and a step that lands after it is dropped, since its numbers describe
the geometry that was. And the backstop that compares the mesh's volume with
the solid's runs in the first step after drawing, so a part it refuses has
been on screen for that long; the window then withdraws it with the refusal.
Measured cold on two parts from a user, release worker under `taskpolicy -c
utility`, medians of three interleaved with the build before: a 25-body
assembly is drawn after 3.1 s where it waited 11.4 s, and is measured whole by
12.3 s; a one-body lofted keycap is drawn after 18.8 s where it waited 29.4 s
on a busy machine, and is measured whole by 27.2 s.

`service::evaluate` itself is bounded the same way when its kernel budget is
short: it starts body pairs for three quarters of the budget at most and
replies with the rest named in `measuring`, the checks that read them
unjudged, and the next evaluate of the graph carries on from the pairs the
host holds. A model reads that as `still_to_measure` at the top of its reply,
and the door will not judge a part whose checks wait on pairs; docs/DEV_GOTCHAS.md,
"A server out of kernel time measures the rest of the pairs in the next call".

Three constraints on the HTTP half, each deliberate:

- **Loopback only.** The endpoint evaluates arbitrary intent graphs, which means
  spawning the OCCT worker. It is a local tool, never bound to a routable
  address.
- **No CORS headers.** Their absence *is* the access control: another origin can
  send a JSON POST but its preflight fails, so it can never read a reply.
- **No caller-supplied paths.** IPC writes an export where the desktop user
  pointed; HTTP returns bytes and the browser saves them. A path parameter on a
  socket is an arbitrary-write primitive.

The one honest difference left is where an export lands — a file on the desktop,
a download in the browser. Same bytes, same kernel; a property of the host, not
of the model.

### A third host: ParCAD web

`vite build --mode web` builds the same frontend as a static site, and
the host is in the tab: `parcad-host` itself, compiled to WebAssembly, in a Web
Worker, beside the kernel in another.

```
  webview   ──Tauri IPC──┐
  browser   ──HTTP───────┼──> service.rs ──> OCCT worker process ──┐
  agent     ──MCP────────┘                                         ├─ parcad_occt::serve
  web page  ──Web Worker──> service.rs ──> kernel Web Worker ───────┘
  agent ──MCP──> relay ──WebSocket─┘  (the same host, in the tab)
```

The tab mirrors the desktop's two processes. `crates/parcad-wasm-host` is the
host process: the routes `http.rs` serves (`page.rs` answers them over the same
`routes.rs` and `service.rs`), the MCP service `http.rs` mounts (rmcp's tower
service, driven on a current-thread tokio runtime), the QuickJS sandbox, and
`projects.rs` over a filesystem the page keeps in IndexedDB. `crates/parcad-wasm`
is the worker process: a request packet in, `parcad_occt::serve::run`, a reply
packet out (`parcad_occt::packet` — the JSON with the mesh as raw arrays, and
the files the request reads or writes carried by path, since the two modules do
not share a filesystem). `app/src/page/kernel.ts` supervises that worker the
way `host.rs` supervises a process: one request at a time, the last `@stage`
breadcrumb kept, a trap reported as a crash, a request past its deadline
stopped, and the next one on a fresh worker.

The one thing a tab cannot do is wait. A native host blocks on its worker; the
host module shares a thread with its worker's event loop, and only the page can
reach the kernel. So `parcad_occt::with_kernel` routes a request to `page.rs`,
which *pauses* the call: the request is kept under a ticket and the call unwinds
to where it started. The page runs the kernel, hands the answer back, and the
call runs again from the top, reaching the same request, which is now answered.
Scripts are cached and a call is a function of its input, so the second pass
costs little; the rule it imposes is that a call asks the kernel before it
writes anything (`save_project` builds for its verdicts first). An MCP request
that waits on the window — `set_script` with `wait_s` — is a future the host
keeps between calls, polled again once the page reports what it drew. The
desktop takes neither path: `page::active()` is false there, and a benchmark of
the MCP tools over `parcad serve` before and after measured the same medians.

The window reaches the tab's host the way it reaches a desktop one:
`backend.ts` hands `page/host.ts` the same route and request it would `fetch`
and reads the same `Response` back, so the project picker, the session, the
agent chip and the exports are the HTTP transport's code. Two things keep their
own path: an evaluation arrives with its mesh as typed arrays, and session
events arrive as worker messages rather than SSE.

An agent reaches the tab through the relay (`relay/README.md`): a Cloudflare
Worker that forwards each MCP request to the tab's socket and its answer back,
and keeps nothing. The tab opens that socket only when the visitor asks for a
link (`ui/agent-link.tsx`), under a key made in the browser that the link is
derived from.

A tab that has signed in to a hosted ParCAD is a fourth caller of the same
routes and no host at all: `backend.ts` sends each request to the server's edge
with the account's token (`account.ts`), the edge forwards it to the host's
`/api` as that account, and the tab loads neither WebAssembly module. Session
events are the host's SSE, read by `fetch` because `EventSource` carries no
bearer. Which of the two a page is, is read once as it loads; web/README.md,
"Signing in", has the rest.

Under `tauri dev` the UI comes from Vite on 1420, which proxies `/api` to the
app's port. That keeps every frontend call same-origin, which is what lets the
app ship no CORS configuration at all.

### A third caller: MCP

`/mcp` on the same port is the same application again, for a model rather than a
person. It reaches `service.rs` through the same functions, so a tool cannot do
something the UI cannot, or measure it differently.

```
  webview  ──Tauri IPC──┐
  browser  ──HTTP───────┼──> service.rs ──> core / OCCT worker
  agent    ──MCP────────┘
```

In ParCAD web the same server answers inside the tab, reached through the relay.

Two things are shaped by the caller being a model, both from CLAUDE.md and both
worth more here than anywhere else — a model cannot ask a follow-up question and
cannot look at the screen:

- **Measured values, never requested ones.** `evaluate_part` returns the
  deflection the mesher achieved, bounds taken from the geometry, and real face
  and edge counts, so nothing has to be inferred from the input.
- **Refusals name the fix.** The service layer's messages are passed through
  whole. A fillet that does not fit answers with the millimetres it overshot by
  and what to change, rather than "operation failed".

The window says whether that caller is there, because an agent reaches the same
`service.rs` and writes to the same project folder: the part being edited can be
replaced by a caller the user cannot see. `mcp.rs` records what it observes — a
request arrived, a client handshook and named itself, a session was closed — and
`service::mcp_status()` hands the same answer to both windows. Deliberately an
observation and not a claim: a client killed at the terminal never says goodbye,
so the status carries the age of the last request and drops a session quiet for
fifteen minutes rather than asserting a connection nobody has heard from. The
count is of *sessions* for the same reason — one client that reconnects opens a
second, and the endpoint cannot tell that from a second client.

Where a tool's script comes from is decided once, in `service::resolve_script`,
and every transport goes through it: `script` is the text sent whole, `project`
is a saved part read through `projects::read`, `"@session"` is the script on
the user's screen read through `session::get`, and `edits` are old/new
replacements applied in order to whichever of those was chosen — each `old`
must appear exactly once, or the call is refused with the count and the lines,
and nothing is built. Every measuring tool takes the three, so "what if the
wall were 1.2 mm" is one `evaluate_part { project, edits }` that writes nothing;
`edit_part` is the same resolution followed by a write — built and measured
first, then snapshotted and saved, or set on screen through `session::set_script`
so it lands in the window's undo history. Every reply names the text it
measured by `script_sha256`, twelve hex digits of the script after the edits,
and `edit_part` refuses when `expect_sha256` no longer matches what is there.
The build cache is keyed on the graph, so a `project` build of a part just
saved is a cache hit (`reused_build`). This exists because one session resent
241 KB of script to change a few lines at a time (docs/COIN_HOLDER_REVIEW.md, B1).

Selector work is where an agent needs the most help, so it gets two tools with no
UI equivalent: `check_selector` parses a term and returns the error *and* its
span without touching geometry, and `inspect_treatment_target` resolves a
fillet's input edges against the shape *before* that fillet runs — the same
question the editor's gold target preview answers, asked in text.

### The part inside a chat

A client that speaks MCP Apps shows `open_project`'s part in 3D beside the
call. The viewer hangs on the call that shows the user a finished part, not on
`evaluate_part`: a model builds a part in many drafts, some of which fail, and
a client draws a card for every call of a tool that names a view, whatever it
returned. The tool's `_meta.ui.resourceUri` names `ui://parcad/viewer/2`, which
`read_resource` answers with `viewer.html` from the same frontend build the
host serves (`vite.viewer.config.ts` inlines everything into that one file,
because the client's iframe may load nothing). The page is
`app/src/viewer/main.ts`, and the client hands it the call's result. For a
client that declares the viewer's media type, `open_project` builds the part
while it waits for the windows and puts it in the result's
`_meta["parcad/drawn"]` (`{ error }` under `parcad/viewer` when it did not
build), which reaches the page and not the model; `shown_in_chat` is true only
when the part went with it, and `not_in_chat` says why it did not. In a chat
that draws no MCP Apps, with no window showing the part, `markdown` is a picture
of it to paste in the reply, and `not_in_chat` says where the user can turn it. A part too
large for the reply leaves its reason under `parcad/apart`, which the page shows
if its own request for the part is lost too. The page draws that with the window's own `Viewport`. The
page used to fetch the mesh itself, through `view_part`, and Claude's Code tab
renders the page but forwards none of its tool calls: the card said "IPC not
available for MCP tool call" while the reply told the model the part was shown.
`view_part` is now the fallback for a result that arrives without its `_meta`
(a chat reloaded from history), keyed by the `name` the reply carries; a host
that will not forward the call gets a sentence on the card instead of its
error. The reply is written before the page exists, so the page itself tells
the model what the card showed — drew the part, or did not and why — through
`ui/update-model-context`, where the host declares it takes that. `view_part` is marked `visibility: ["app"]`, so a client keeps it from
the model; a part the model evaluated before saving it is already in the build
cache. A tab's host (ParCAD web) runs a kernel request by running the whole
call again, which would open the project twice, so there `open_project` sends
no mesh and the page asks `view_part`.

Where the card goes is the client's choice, and two clients have a pane beside
the chat that stays while the conversation scrolls. Claude puts a view that is
`fullscreen` there, and opens it there unasked for `preferredDisplayMode:
"fullscreen"` on the resource; Antigravity opens a tool with an `aux_pane`
entrypoint in a tab beside the chat and draws nothing in it. Both keys are each
client's own and sit in `crates/parcad-host/src/chat_viewer.rs`. Antigravity
reports that pane as `inline`, with no `containerDimensions`, for a frame
851 px tall (measured 2026-12-22), so the page fills a frame the host gives no
size and no `fullscreen` to expand into when it is taller than the page (`heightFixed` in `main.ts`), and frames
the part again whenever it starts or stops filling, once the frame stops
changing size: ChatGPT and Claude animate theirs open, and a part framed
halfway is cropped. `Viewport.look` fits to the pane as laid out, not as the
ResizeObserver last reported it, or a part opened straight into a side panel
is framed for the 400 px card it never was. That is not done in CSS:
the SDK measures the page at `max-content`, so a `100vh` body would report the
frame back as its height, and a host that pads the frame would grow it on
every report. Clients keep the page and the tool list for `TOOL_LIST_TTL_MS`,
a day, so a changed viewer is tested under a server name the client has not
seen.

The page is the window, in a smaller frame: the window's scene (`WORKBENCH`),
its Model and Print switch, and its section control, which is one component for
both (`ui/view-tools-panel.tsx`), so the two cannot drift. Bodies float on glass
over the part where the frame is 40rem wide, as a CAD program's browser does,
with what moves in a list of its own under them, a slider each. Below that width
both sit in a row under the part, one slider with a list to pick it from. A card
of 26rem or less that the chat can expand is for looking: the views, the pencil
and the section wait in a menu (`MoreMenu` in `viewer/controls.tsx`) until one is
taken. Expanded, or in a chat with no full screen, every control is out.

A page that fills its frame (`data-fill`) has no strips: the part runs to every
edge, and what stood under it floats over its foot (`#floor` in `viewer.html`).
ChatGPT lays its own message field over the foot of an expanded page and names it
in `openai/occludingRects`. `measureFloor` in `main.ts` lifts `#floor` above that
field, puts the size in the corner beside it where there is room, and has the
part framed in what is left uncovered (`Viewport.floorPx`).

In a card the strips around the part wear the chat's own colours from
`hostContext.styles` (`wearHostColours` in `main.ts`); the scene and the glass over it keep ours, or a light chat would put dark text
on dark glass.

A click pins the spot under it for the assistant: the exact point, and the
face, edge or corner it lands on, smallest first, as the window's hover picks
them. With the pencil taken, or Shift held, a drag draws instead of turning the
part: a loop marks the surface inside it, an open stroke the surface along it,
and a click adds a pin rather than replacing them. The pencil is a button under
the full screen one, for a phone and for whoever would never guess Shift; while
it is taken two fingers turn the part. A click off the part or Esc clears the
marks (`viewer/marks.ts`).

What is drawn is cut out of the part's own triangles, so it lies in the surface
itself wherever that bends or ends. The first version joined points sampled on
the surface with triangles of its own: they cut the corner under every rounding,
which showed as grey diamonds in the fill, and stopped short at each edge and
seam in teeth. Now the part is taken as it stood on screen (`Viewport.seenFrom`,
`viewer/mark-view.ts`): each triangle is cut to the loop, then by everything
that stood in front of it. On screen a flat triangle's `1 / depth` is even from
corner to corner, so each of those is a cut by a straight line, exact at any
slant. A line is every place seen within half its width of where it runs, in
millimetres on the surface (`viewer/mark-band.ts`), so it keeps that width, turns
over an edge and crosses a seam between two bodies without a gap, and breaks
only where the surface behind is farther away. Each piece hangs on the body it
lies on (`Viewport.overlay`), so it turns with the part, moves with a motion and
is cut by a section. The three are pure numbers, tested in bun: what a loop
covers is held to the loop's own area on screen, with no gap and nothing twice.

The marks reach the model through `ui/update-model-context`, numbered as the
viewer numbers them (`viewer/mark-words.ts`): a pin's point in the part's own
frame and the `face@N` or `edge@N` under it, an area's extent and the faces it
covers, by the numbers `list_entities` gives, together with what the page drew,
since a host keeps only the latest context. An area's words carry its shape as
well: where a stroke starts and ends, and points round a loop's outline. Where
the host takes images and an area is drawn, a picture goes too, and it is the
renderer's own view of the part, not a screenshot of the viewer: the viewer
sends the marks' points and the side it was looking from (`view_part` with
`marks`), and `marked_view.rs` draws them into the agent's high-contrast render
with the ruler, only where the depth buffer shows them (`parcad_core::overlay`,
from `View::Toward`). Tried once per variant on small models, the text alone
found every mark once it carried the shape, so the picture is a second witness
whose worth is not measured yet; a two-view sheet added tokens and doubt.
ChatGPT takes the text only.

The open viewer stays live. It calls `watch_part` with the project's digest it
drew, and the host holds the call until the project is saved again
(`part_watch.rs`, woken from `projects::counted_save`) or 12 seconds pass, then
the viewer redraws in place with the view, section and hidden bodies kept. Such
a wait takes no slot, rate or total. It is a tool of its own, both arguments
required, because it must never be mistaken for a build ("A chat drops an
argument its tool does not list", docs/DEV_GOTCHAS.md). The viewer lets go of it while the page
is out of sight, so a write's reply can say truly whether a view is open in
that client (`chat_view`): one that is redraws by itself, and with none the
model opens the part again, one card where one was lost. They go with the user's next message;
the page says so under the part.

What people do in the viewer is counted (`viewer/tally.ts`): one number a day
per thing from the closed set `chat_viewer::TALLIED`, per chat from a closed
set of its own, sent every 15 seconds of use and when the card closes as
`view_part`'s `tally`, and kept in the server's daily totals beside the calls
(`parcad stats`, "viewer"). Nothing else leaves the page that way. It rides on
`view_part` rather than a tool of its own because a tool costs every model that
lists the server's tools what it reads: the field's schema is one bare object.

The mesh goes through the client, not a socket, so its size matters. It
travels as a walk over its triangles (`mesh_walk.rs` writes it,
`app/src/viewer/mesh.ts` reads it), and the rest of the window's reply (edges,
faces, the snapshot) as JSON; both are zstd in base64. Each kernel face is
walked from triangle to neighbour, as Rossignac's Edgebreaker does: the reader
repeats the walk, so a triangle costs one step, and a vertex only its distance
from where the triangle behind it would be mirrored to. Coordinates are held to
14 bits of the part's extent, 0.006 mm on the planter, inside the mesher's own
0.01, and normals to 10 bits a side of an octahedron. The triangles stay in runs
by face, which is what the viewport picks and colours by. The planter's whole
reply is 159 KB against 397 KB as Draco, the bracket's 18 against 32, and no part
measured came out heavier; it is written in about 20 ms.
`mesh_read.rs` reads it too, for the pictures the check of shared parts draws.
`eval/viewer-mesh.json` holds the writer and both readers to each other.

**A part too heavy for the reply goes at a glance first** (`PackedFor`
in `viewer_pack.rs`, `MeshFor::Glance` in the worker), as Onshape shows an
assembly: every body meshed on a bare copy at a thousandth of its diagonal, at
most 0.5 mm. That is what the mesher is asked, not what it measured, so the page
quotes no number. The page draws that, asks `view_part` for the
whole mesh and swaps it in under the same view (`sharpen` in `main.ts`). Ten
different planters beside the 66-body part, 1.3 million triangles, are 1.1 MB
whole and 685 KB at a glance. Over 1.5 million triangles, or 300 000 where the
page reads Draco, the glance is all there is, and the line under the part says
"simplified view": the pleated shade, 3.2 million, is 287 KB. Only
a part whose glance is over the limit too is refused.

**Only what the page reads goes beside the mesh** (`parcad-mesh/4`,
`DrawnHeader` in `viewer_pack.rs`). A reply holds 768 KiB, and a 66-body part
with 79 000 triangles came to 988: a third of it was the points of its edges as
JSON, and the rest of the header was the window's whole snapshot. The edges now
stand on the mesh's own grid as second differences, and the part is 435 KB. It
is also sent before its motions are swept: `evaluate_to_play` gives the checks
two seconds, since that part's 158 swept pairs took longer than the minute the
viewer has, and drawing it takes seven.

**A photo's scene goes as corners, not triangles** (`parcad-photo/2`,
`crates/parcad-photo/src/wire.rs`, read by `unpack` in `photo-tracer.ts`). The
buffers the shader binds say each corner some six times and each box of the tree
twice, so they are written as one list of corners, pointers back to it, and how
many triangles each node holds; the page works the rest out. The same part went
from 21.6 MB to 3.2, the planter from 9.4 to 1.8. `eval/viewer-photo.json` holds
the two sides to each other. A scene over 3 MiB goes to a chat in pieces
(`in_pieces.rs`, `viewer/pieces.ts`), since Claude's app holds back a
reply over 4. A part over 400 000 triangles is photographed at a glance
(`photo_scene.rs`): the 1.3 million above would be 13.7 MB in five pieces.

**A chat may drop a panel's page at any moment.** Claude's app throws the page
away when the person looks at another chat and loads a new one when they are
back; an answer on its way is lost with it, and a page loaded out of sight can be
told it is hidden and never that it is back. So a piece that does not come in
30 s is asked for again and the others are kept; the page looks again each second
whether it is seen (`viewer/sight.ts`); and it remembers in `sessionStorage` that
the part was in Photo (`viewer/left-as.ts`), where the chat gives its pages
storage.

**ParCAD web traces the same photo with the same code.** `photo-tracer.ts` runs
the shader for the chat's page and for the window (`photo-here.ts`), and
`photo_scene.rs` sets the scene for both: by `view_part` in a chat, by
`POST /api/photo/scene` for a window, which the host in a tab answers too. A
host whose own renderer follows the camera is asked first (`offered().live`), so
the desktop is as it was. A hosted server only sets the scene, counted as a build, and keeps the last
three; the tracing is the visitor's. Without WebGPU a
signed-in window keeps the still photo in Export.

**Draco still goes to pages from before 0.0.74.** ChatGPT serves the page its
directory last reviewed, and any client may keep a page for a day. `view_part`
returns the walk to a page that asks for `parcad-mesh/3` and Draco to one that
names no format. open_project's reply carries Draco to ChatGPT under
`parcad/viewer`, and `parcad-mesh/4` to everyone else under `parcad/drawn`, where
an older page finds nothing and asks `view_part`. `draco-core` can go once ChatGPT
has reviewed a page that reads the walk.

`viewer.html` is 1.50 MB of plain text with its names kept and its lines short
(0.37 MB where something on the way gzips it, which this host does not). Claude's
directory refused the connector twice over this page: it wants each page under
2048 KB, all of them together under 2 MB, no payment form, and code that is not
scrambled, and it does not say which it found. So the build fails on a page past
1.95 MB, on a word for a payment, and on a long run of packed data. Three things
had to go: three's Draco decoder, 500 KB of compiled code nobody can read; the
names of card and bank formats, which zod loads with its messages; and the pay
button Tailwind tells Safari by. The page that was accepted was named by one
tool, `open_project`; `my_parts` names it too since 2026-12-25, at the same
address. Whether the directory adds a page up per address or per tool is not
known: per tool, this one is over the 2 MB, so if the page is refused again, look
there first. The same scanner takes a `tools/list` under 120 KB, which
`TOOL_LIST_WIRE_BUDGET_CHARS` holds, and it judges the list and the page it last
read: read the tools again in the directory's editor before resubmitting.

To try it without a chat client, run the reference host from
`modelcontextprotocol/ext-apps` (`examples/basic-host`, `SERVERS=...`) against
a `parcad serve` on a spare port. It connects from the browser, and `/mcp`
sends no CORS headers, so put a proxy that adds them in between.

### My parts

`my_parts` shows a person their saved parts as a page of the chat, and a press
opens one in 3D in the same page. The tool's `openai/ui` entrypoint of type
`global` puts it in ChatGPT's sidebar and on Claude's Artifacts page, where it
can be pinned. Claude gives an entry there only to connectors its directory calls
Verified and to ones added by address: ours is a Community listing, so in Claude
the page is opened by asking for one's parts in a chat. Both call it with `{}`.
Claude opens only a tool its model may call as well, so it carries no
`visibility`: a model asked for the list calls it and gets a count and the last
few names, and the listing itself goes to the page in `_meta["parcad/parts"]`.

ChatGPT and Codex list the tool with an icon of its own (`menu-icon.svg`), a dark
line drawing marked `openai/iconStyle: monochrome` as OpenAI's own example does:
without one the sidebar shows the app's logo, greyed and inverted, among line
icons. Claude would take that icon before our mark and draws no SVG, so it is not
listed there. The entry's name is the tool's title, one for everybody: ChatGPT
has no way to translate it.

The page is the viewer's (`viewer.html`): `main.ts` shows the list or the part,
`viewer/parts-page.tsx` draws the list, and `viewer/parts-list.ts` decides what
is on it and in what order, tested without a page. A listing is
`projects::tree`, as the window's picker reads it, and `projects.ts` searches
both. `listing.ts` is what the two lists share: folders one goes into and back
out of, and the parts ParCAD ships as one folder, Examples, after the person's
own folders. A folder shows up to four of its parts' pictures on a tray
(`FolderCover`). An example folder's path starts with `:examples/`, since a copy
of an example is saved under the example's own path. Recent comes first, then
folders and parts; a person with no parts yet gets the sign-in's three requests,
ready to send, and a few examples laid out. The button to the list is over
every part in the place of a home button, small in the chat and expanded alike,
and finds the list as it was left.

The page reads what it needs through `parts_page`, kept to pages by
`visibility: ["app"]`: the listing again on the way back, and pictures twelve at a time as
their tiles come near the screen, as JPEGs at a tile's size, about 9 KB each. A
tile is keyed by what its picture was drawn from, so a part saved since asks for
a new one, and one with no picture shows its initials.

While a tile with no picture, or one whose picture is of the part before it
changed, is on the screen, the page has the server draw the part (`view_part`'s
`draw`, `parts_page::draw`, and `card-drawing.ts` for whose turn it is), from
the top of the screen down: four in the first call and up to twelve in the next,
for each call is one of the account's builds in a minute. Each part is given 2 s
of the kernel; one that needs more waits for all the others and is then given
10 s alone. A tile scrolled away gives up its place, and opening a part stops the
drawing. Drawing is no use of the part, whose expiry stays where it was
(`storage::unused`), and no call in the totals, and it ends when half the
account's build time for the day or month is spent.

Pictures are the ones the window's picker keeps (`preview.png`, keyed to the
script). A hosted account's parts were often never opened in a window and had
none, so the server draws one itself (`parcad_core::render::card`, in the window's
colours and from its angle) when a chat saves, edits or opens a part, from the
build that call made: `parts_page::picture_saved` and `picture_opened`. A save and
an edit draw the part as it opens, whichever variant was measured, from the build
still kept of it. A part last saved before 0.0.82 gets its picture when its tile
is first seen. The picture is kept under a look number of the server's own, so a
window that opens the part draws its own over it, and the server leaves a
window's alone. The examples of a hosted server belong to no account and have
nowhere to keep one: the release draws them once (`parcad draw-examples`) into
`.previews/` beside the parts.

The page, a part in it and the controls over the part are in fourteen languages,
and the page carries only English. `words-en.ts` is the list of what they say and
the measure of the others: files of `viewer/languages/`, compiled into the host
(`words.rs`). The page asks for the person's once it knows them
(`parts_page { words }`, `viewer/speaking.ts`): the chat's own language
(`hostContext.locale`, `openai.locale`), else the browser's. Claude is in English
for whoever's language it lacks, so there the browser is asked. So a language
adds nothing to a page near its limit, and a new or a mended one reaches the pages
chats already keep, which ChatGPT renews only at its review.

A list is data, since a page may run nothing it was sent: `{0}` stands for a value,
and a word with plural forms takes the one its number asks for, by the browser's
`Intl`. A word a list lacks is said in English. Until the words are there the page
draws and says nothing, 1.5 s at most, so that no English turns into another
language in front of the person; claude.ai answers such a call in 0.2 to 0.6 s
(measured 2026-12-26). What is on screen is kept as what was meant (`Said`), so
words that come later still replace the English. English stays what the model reads,
the names people gave, and what the server says when it refuses. The window shares
the controls and never picks another language.

ChatGPT serves a page as its directory last reviewed it, by address, so a page
that reads a new kind of reply needs a new address: `VIEWER_URI` is numbered, and
the last one is still answered, with today's page. A new tool there waits for that
review too.

### A photo for a person

`photograph_part`, the window's photo view and `POST /api/photo` path trace a
built part for someone to keep or share; `evaluate_part`'s views stay the
pictures that measure. There are two renderers and one description of a photo.
`parcad-photo-gpu` is ours: a compute shader (`trace.wgsl`) over wgpu, so Metal,
Vulkan or DirectX 12. `parcad-photo` is OSPRay, on the processor. Both draw the
same `scene::Stage` and the same surfaces, both clean the picture with Open
Image Denoise, and a caller sees neither: it hands `parcad_photo::Photo` to
`develop` and reads a PNG.

`crates/parcad-photo` is split like `parcad-occt`. By default it is the host
half: describe a `Photo`, start a renderer, read its PNG back from a file the
host chose. The `gpu` feature lets the host start `parcad-photo-gpu` at all;
`gpu-renderer` and `renderer` build the two programs. A renderer is a child
process for the kernel's reason, that a native library or a graphics driver that
crashes costs one process, and it is not the worker: the host already holds the
built mesh, so a photo needs no new worker request.

The graphics card is asked first, unless the user chose the processor in the
photo panel. That choice is the host's (`.photo.json` beside the parts), so the
window and `photograph_part` follow the same one. When the card is missing or
its renderer fails, `develop` takes the photo on the processor and says why in
`fell_back`, which the panel and the tool's reply both show.

| | graphics card | processor |
|---|---|---|
| Mac, Linux | `parcad-photo-gpu` | `parcad-photo` (OSPRay) |
| Windows | `parcad-photo-gpu` | the same program on Windows' own software card (WARP) |
| hosted server | none, compiled out | `parcad-photo`, at half the box's cores |

OSPRay has never been built on Windows here, and the shader needs no build of
its own, which is why Windows has the one program. What has been run by hand:
Metal on an M4 Pro, and Vulkan on Linux through Mesa's software card, whose
picture is OSPRay's to 4.7 of 255 in as many seconds. No NVIDIA, AMD or Intel
card has been tried, and DirectX 12 not at all: the shader translates to HLSL and
the program compiles for Windows. `release.yml` takes a photo from the archives of
all three systems before a release exists.

A card that draws in software is refused as a graphics card, or a Linux machine
with Mesa and no card would never reach OSPRay.

`crates/parcad-host/src/photo.rs` splits the build into bodies, leaves
references out, and dresses each: the script's `.material()` as it stands, a
material the request names over it, else the window's body colour in matte
PLA. What a scene and a material look like is `parcad_photo::scene`, plain
numbers with tests: a generated surrounding turned with the camera, a long lens
framed on the projected box, and Khronos PBR Neutral to tone map so a plastic
keeps its colour.

#### The photo view follows the camera

In the window the photo is the third view beside Model and Print. It keeps one
renderer running per window (`parcad-photo-gpu --live`, `live.rs`), which holds
the part on the card and answers each look with the picture so far: a turning
part gets a small quick frame, a still one refines to 128 samples and then
stops. `live_photo.rs` seats at most four windows and gives a renderer up after
a minute with nobody looking. On the processor there is nothing fast enough to
follow a hand, so the view takes one still once the camera rests.

The picture lies over the model's own canvas, which keeps the camera and the
pointer, so turning the part is one gesture in every view. A hosted server has
no such view; its window keeps the still photo.

#### Printed layers are a texture of normals

`layer_lines` shows the 0.2 mm lines of a print on plastic bodies. Nothing is
added to the mesh. `layers.rs` makes one table of beads that both tracers read:
a bead turns the normal, and the light draws the line. Walls get the layers
along each body's way up, faces that lie flat get the outline and the straight
fill (`flats.rs`), and `edges.rs` turns the normals over a narrow strip beside
each sharp edge, since a nozzle leaves none. A line too fine for its pixels
becomes a duller gloss instead, or the denoiser smears it into scratches.

#### What the renderers weigh

On an Apple silicon Mac, installed: 23 MB of libraries, 1.0 MB for
`parcad-photo` and 6.3 MB for `parcad-photo-gpu`: the app grows from 109 to
139 MB, its download from 43 to 57 MB. The Linux libraries are 16 MB on ARM.
Three things keep it there, all in `tools/build-photo.sh`:

- Open Image Denoise carries 49 MB of networks, 24 of them. A photo with its
  albedo and normals uses one, and a turning part a smaller one. It is built with
  none, and those two are 2.5 MB of files beside it that `denoise.rs` hands over.
- OSPRay is built without its own denoiser, which would bring them back.
- The libraries lose the names of what is inside them, 4 MB.

At 1280 × 720 on an M4 Pro with other builds running, a knob of 5 000 triangles
takes 0.9 s on either renderer at 4 samples, building excluded. What the card
buys is the final photo: 64 samples in 0.7 to 1.1 s, where OSPRay takes 9 to 19 s
for 32.

A bundled Mac app keeps the libraries in `Resources/ospray`, outside the folder
of its programs. Signed ad hoc, as CI signs it, its hardened runtime refuses them
("different Team IDs"), so `tauri.photo.conf.json` adds the entitlement that
allows it; a Developer ID signature covers both and goes without.

#### Intel's prebuilt OSPRay is not ours to ship

OSPRay, Embree, Open Image Denoise, Open VKL, rkcommon and oneTBB are
Apache-2.0 as source. The binary release on OSPRay's GitHub page is not: its `LICENSE.txt`
is Intel's "Binary Software License Agreement", which allows redistribution
only under an end-user agreement protecting Intel, with an indemnity, and
forbids linking it so that it "becomes subject to the license requirements of
Reciprocal Open Source Software" and making it "available for the use or
benefit of third parties". The first prototype used it, which is internal
use and allowed; shipping it in an AGPL archive, or serving accounts with it,
is not. `tools/build-photo.sh` therefore builds everything from source: Open
Image Denoise by itself, the rest with
OSPRay's superbuild, with each `BUILD_*_FROM_SOURCE` on — the superbuild's
defaults download Intel's prebuilt Embree, Open Image Denoise, Open VKL and
oneTBB. Open VKL is built though no photo draws a volume: without it OSPRay
3.2's ISA list comes out empty and falls back to AVX2 alone, which ISPC
refuses on ARM.

#### OSPRay's defaults that cost a photo

Each found by a picture that came out wrong, and each now set or measured in
`crates/parcad-photo`:

- **A `plane`'s coefficients put it at z = d**, not at ax + by + cz + d = 0:
  `-lo.z` laid the floor on the part's top face, which then showed only as a
  ghost.
- **An HDRI map's row 0 is the nadir.** Written top row first, the studio's
  overhead box lit the underside of the floor, and every flat metal top
  reflected black.
- **The principled material's `ior` defaults to 1**, which gives a dielectric
  no reflection at all, and **`specular` weighs a metal's reflection and a
  clear body's transmission too**: at the 0.5 a plastic wants, every metal came
  out grey and a clear PETG half-dark.
- **A flat top seen from 22° up reflects what is 22° up behind the part**, not
  the overhead box: the generated studio puts a lit panel there and turns with
  the camera (`scene::environment`).
- **A texture is averaged into smaller copies on load**, which drew a wall of
  layer lines as a plain one: `disableMipMapGeneration` is set, and the table
  carries its own copies, whose lost lines come back as roughness.

#### A photo's dark wedges

Dark wedges ran along flat faces in the graphics card's photos and in none of
OSPRay's. They were the kernel's long needle triangles. The shader places a hit
from its distances along two sides of the triangle, and a needle's two long sides
are nearly one line, so at 32 bits the point landed below the surface and the
next ray hit the face it had just left. `from_the_widest_corner` in `gpu.rs`
starts each triangle at the corner opposite its longest side, which leaves the
two sides that are measured along as far apart as the triangle allows.

#### Two programs built by one cargo command link each other's libraries

`cargo build --bin parcad-photo --bin parcad-photo-gpu --features
renderer,gpu-renderer` gives both programs every feature, so the one for the
graphics card links OSPRay too and will not start where OSPRay is broken, which
is when it is needed. `tools/build-photo.sh` builds them one at a time.

A failure like that is also easy to miss: a processor renderer that cannot load
its libraries is answered by the graphics card, and the photo looks right. Read
`fell_back` in the reply, as `release.yml` does with the processor chosen.

#### The floor thins out before its horizon

The floor was one endless plane, and a ray over its far edge got a flat
background. The default lens sees 9° above its axis, so a camera at 9° or lower
had that edge in frame: a light line along the top of a studio photo. Matching
the two tones was not enough, because the soft boxes light nothing behind
themselves and the floor went dark a few radii behind the part.

`scene::Backdrop` is a photographer's paper sweep instead. The floor's opacity
falls to nothing a few radii out, and behind it a backplate fixed to the frame
runs from the lit floor's tone to a darker top edge. Those tones were measured
on the default view of the old endless floor, which is why that view did not
change and a low one now has the same falloff. What the sweep cannot do by
itself is show in a reflection, since a backplate is only for the camera: the
studio's environment carries its tones in the 20° under the horizon, without
which steel and clear walls went black. Outdoors keeps the endless floor and
its real horizon.

### Scripts from a model run in QuickJS

The editor builds a graph with `new Function` in the webview, which is fine for a
script a human typed. It is not fine for one a model wrote: that code would run
in the page, with the Tauri bridge and the user's session in reach.

`script.rs` therefore evaluates agent-authored scripts in an embedded QuickJS
realm with no host functions at all. There is no `fetch`, `require`, filesystem,
or console to remove — `quickjs-libc` is not linked and nothing adds them back.
What QuickJS *can* still do is never return or allocate without bound, so a
counted work budget and a 64 MB cap turn both into ordinary refusals. The
budget counts interpreter steps, not seconds, so a part builds or is refused
identically on any machine under any load; a script raises it for itself with
`scriptBudget(n)`, so every route that builds the part agrees. DEV_GOTCHAS.md has
the measurements. See ROADMAP.md for what this closed and what it did not.

The DSL those scripts run against is `app/src/dsl.ts`, bundled into the binary by
`build.rs` at compile time. Not a committed copy: a generated artifact that is
checked in does not fail when its source changes under it, and a stale one here
would tell an agent that an operation exists which the kernel no longer has.

### A fourth caller: a hosted server

`parcad serve --hosted` is the same host, bound where it is told, serving many
accounts at once: an app's agent service calling `/mcp` and `/api` with a
bearer token per user, and remote MCP connectors reaching it by URL.
docs/HOSTING.md holds what was measured and decided; this is the shape of the
code.

**A tenant is an id and a root** (`tenant.rs`), and it is ambient. The service,
`projects`, `session` and the caches take no tenant argument: `projects::dir()`
answers `tenant::current().root`, and because every path in `projects.rs` is
joined onto that one call, bundles, `.history`, `.trash`, `.seeded` and
`.exports` are per account by construction. The live session, the build and
script caches and the MCP activity record key on the id. The desktop, the CLI,
`parcad mcp` and the tab set nothing and run as `local`, which reads
`PARCAD_PROJECTS_DIR` and `PARCAD_EXPORT_DIR` exactly as before.

**Where the tenant enters.** One middleware in `http.rs`, `authenticate`,
resolves the request's `Authorization: Bearer` through `tenant::Accounts` — a
file of `<id> <sha256>` lines, every line compared in constant time — and then
does two things, because the two kinds of handler behind it run on different
tasks. The `/api` handlers run inside the middleware's own future, so it wraps
`next.run(request)` in `tenant::scoped`, a tokio task-local. rmcp serves every
`/mcp` request on a task it spawns, which no task-local reaches, so the tenant
also rides on the request's extensions, and a hand-written `call_tool` reads it
off the `http::request::Parts` rmcp hands each handler and enters it around the
tool body. The design had the task-local alone; it did not survive contact with
rmcp.

**The one rule.** A task-local does not cross `spawn_blocking`. Both
`blocking()` helpers capture `tenant::current()` before spawning and re-enter it
inside with `tenant::scope`, an RAII scope that puts the thread's previous
tenant back, panic included, because the pool reuses threads. In a hosted
process (`tenant::require()`) a request that reaches the service outside every
scope panics naming that rule rather than falling through to `local`, which
would put one account's files in the operator's folder. DEV_GOTCHAS.md has the
entry.

**What is shared on purpose.** The worker pool and each worker's own build
cache: a worker reads only the scratch paths the host chose, a hit under one
account of another's subtree is the same deterministic solid, and a process per
tenant would have needed a worker broker to cap total kernel concurrency at
all (HOSTING.md measured both shapes). What is bounded instead is the
account, in `limits.rs`: every call is admitted once, at the transport seam
(`Parcad::call_tool`, `http::admitted`), and holds its call slot, its build
slots and the server's (`--builds N`) from its script to its reply, the
blocking thread included through `tenant::handoff()`; `service::budget` clamps
`timeout_s` to the account's kernel and script limits; a refusal is a tool
result naming when to call again or to tell the user. `service::kernel` only
checks that a hosted call holds a build slot. Each worker is started under a
memory cap and first for the OOM killer (`parcad_occt::WorkerLimits`).
HOSTING.md, "Limits" and "Storage", has the numbers.

**What hosted mode refuses**, each at the capability in `service.rs` and
naming the fix: opening a part in an editor, opening an export in a slicer,
revealing a file, `probe_step_export` of a path on the server's own disk, and
a symlink inside an account's root that points outside it. Replies show paths
relative to the account's root through `tenant::shown`, so an account never
sees the server's layout. There is no UI: a browser cannot send a bearer.

### Projects are files, not fixtures

`projects.rs` owns one directory — `~/Library/Application Support/parcad` (the platform's
data folder; docs/DEV_GOTCHAS.md says why not Documents), or `PARCAD_PROJECTS_DIR`
— shared by all three local callers; a hosted account has one of its own
under the tenants folder, as the previous section says. The parts that ship are *seeded* into it on first
run and are then ordinary projects: editable, renamable, deletable. Seeding only
ever adds what is missing, so a part the user deletes stays deleted. A hosted
account is seeded with nothing: the shipped parts are listed beside its own,
read-only, from the one folder on the server, and a save under one's name makes
a copy of its own (`Tenant::shipped`, `projects::locate`).

One project is a `.parcad` folder:

```text
~/Library/Application Support/parcad/
├─ Mounts/                  an ordinary folder; projects nest
│  ├─ Bracket.parcad/       one project
│  │  ├─ part.js            the source every build runs
│  │  ├─ lib.js             a module part.js imports; any .js beside it is source too
│  │  ├─ parcad.json        title, tags, and the bodies the window hides
│  │  ├─ README.md          what the part is, from measured values
│  │  ├─ preview.png        the picker's thumbnail, keyed to the script it shows
│  │  └─ Label.ttf          a font its text() names: an input, like part.js
│  └─ motor-mount.js        a loose script is a project too
└─ .trash/                  where a removed project goes
```

The extension is on the *folder* so a bare `ls` says what each entry is without
descending into it — the layout exists to be read by an agent that landed in the
directory. Nothing is registered as a macOS package: hiding the innards from
Finder would also hide them from the readers this format is for.

**The `.js` files are the source of truth; everything beside them is derived.** Deleting
the README or the preview loses nothing — the next save rewrites them from the
report the app just measured, naming which kernel measured it. Nothing is cached:
a stored report is a stale measurement that looks fresh, which is precisely the
confident wrong answer the rest of this codebase refuses.

`parcad.json` holds what a person set rather than what was measured: the title,
the tags, and which bodies the window hides when it opens the part. Hiding is
kept there rather than in `part.js` because it is how the part is looked at,
not what it is: written into the script, a glance inside would make a saved
part unsaved and race an agent editing the same file, and every build,
measurement and render still has every body. A loose `.js` has no folder, so
the window keeps its hidden bodies in the browser instead.

A font beside `part.js` is the one other input: `text(…, { font: "Label.ttf" })`
reads it from the folder of the part laying the text out — an imported part's
own, not its importer's — so a project folder copied elsewhere carries its
letters. The host reads it in Rust (`crates/parcad-font`) into a table of the
shape `app/src/glyphs.ts` has; the sandbox calls that through `readFont`, the
window and ParCAD web through `/api/font`, `tools/run.ts` through the
`parcad-font` binary, so the three build the same letters. A script's cached
build is keyed by its part as well as its source, and kept only while each font
it read has the same bytes.

The thumbnail is the one derived file that says what it was derived from:
`preview.png` carries the digest of the `part.js` it shows in a `tEXt` chunk,
as the freedesktop thumbnail standard does with a file's mtime, and the listing
reports each part's current digest beside it. Whichever window is open redraws
the stale ones (`app/src/thumbnails.ts`) — one at a time, only while nobody is
typing or building, with the viewport's own scene off screen, from a mesh the
host built in the script sandbox with neither build cache touched. The open
part is the exception: when the viewport is showing a build of exactly the
script on disk (`engine.heldBuild`, by the same digest), its picture is drawn
from that, where a second worker used to build the whole part again just as
the user started editing it. So an edit
from an agent, git or another editor is redrawn without anything watching the
folder, and the host refuses a picture of a script that has changed since.

A loose `foo.js` stays a project, so an agent or a person can drop a file in
without ceremony; the picker offers to convert one, which is the only thing that
ever changes a project's form. Removal is a move into `.trash`, not an unlink:
these are the user's own files, and the thing standing between one and a mis-click
is a dialog they have already learned to dismiss.

This is why the picker reads the folder over the API instead of globbing
`examples/` at build time: an "example" a user cannot open, change and save back
is a different kind of object from the part they are about to make, and the
difference is invisible until they try. It also gives an agent somewhere to put
its work — `save_project` writes to the folder the picker lists, so a part
written over MCP is one reload away from being on screen.

**The window hands `part.js` to an editor rather than opening it itself.** The
titlebar's pencil runs `PARCAD_EDITOR` when it is set — a command with its own
arguments, `cursor` or `code -g` — and otherwise the first of `cursor`, `code`,
`code-insiders`, `windsurf`, `zed`, `subl`, `mate` it finds on PATH, falling back
to macOS `open -t`, Windows `notepad` or `xdg-open`. Deliberately *not* the
system's handler for `.js`, which is the obvious implementation: on the machine
this was written on that handler is Google Chrome, and on Windows it is Windows
Script Host, which would *run* the part instead of showing it. The reply names
the command that was used, because an editor found on PATH is a guess until it is
named. `service::open_in_editor`.

A command is looked for by the platform's own rule, and the file found is the one
that runs (`service/editor/command.rs`). On Windows that rule is PATHEXT: VS Code and
Cursor install a shell script `code` beside `code.cmd`, and only the second is a
program there. A `.cmd` is started without the terminal window Windows would give
it, so an editor that runs *in* a terminal is named in `PARCAD_EDITOR` by its
`.exe`.

A project name is a path *inside that folder* and nothing else. `safe()` splits on
`/` and refuses a segment that is empty, starts with a dot, carries a `.js` or
`.parcad` extension, or is not exactly one path component — because two of the
three callers are a socket and a model. It refuses rather than sanitising:
correcting a name toward a valid one is a guess about what the caller meant, and
that guess is what a traversal bug is made of. `app/src/projects.ts` repeats the
check so the picker can mark a bad name on the keystroke that types it, the same
arrangement as the selector grammar — `safe()` is the copy that has to be right.

- `app/src/dsl.ts` is the authoring layer and lives in TypeScript, not Rust.
  That's what lets `tools/run.ts` (bun) and the webview run *the same* DSL and
  hand the same JSON to the same core.
- `app/src/viewport.ts` draws the solid with `MeshStandardMaterial`, the
  kernel's own edge lines and a silhouette outline pass. A second look — smooth
  Lambert shading with a triangle overlay and no edges — is still in the file
  for geometry that arrives without edge curves, which nothing now sends; the
  kernel toggle that used to ask for it is gone.
- Timings the app reports include serialising the geometry across whichever
  transport asked — the Tauri IPC bridge or the HTTP host — which for the bracket
  (~12 000 triangles + 67 edge curves) is a real fraction of the total.

### A project in several files

A part may keep shared code in modules beside `part.js`, read with the
syntax every model already knows: `export function mkSlab(…)` in `lib.js`,
`import { mkSlab } from "./lib.js"` in part.js. `part.js` stays the entry,
the one file that ends in `return`.

No runner can run an ES module inside a build. The window's `import()` is
asynchronous and a build is not; the sandbox and the window hand the DSL to a
part as function parameters, never as globals, so a real module would not
see `box`; and a module may not `return`, which a part must. So every file
is rewritten as the function body a part already runs as
(`app/src/modules.ts`): acorn parses it, each `import` becomes a `const`
binding to what the imported file exported, all of them on the file's first
line, as ES modules hoist them; each `export` keyword is blanked; a module's
last line hands its exports to `__parcadModuleExports`. Every replacement
keeps the line breaks it replaces, so a line of the rewritten text is the
same line of the file, and an error names the file and its line. Sucrase's
`imports` transform does the same job with live bindings, and was measured
and turned down: it drops every declarator after the first in
`export const a = 1, b = 2`, and makes the rest globals.

`__parcadImport` in `dsl.ts` runs each file once a build, in the project of
the part whose code imports it, and checks every name the import asks for
against what the file exported before any of them is used: "./lib.js has no
export mkSlb; did you mean mkSlab?", at the import's line. Bindings are
copies taken when the imported file has finished, which is what ES modules
give whenever there is no cycle — and cycles are refused, naming the chain,
as KCL refuses them: a project's files form layers, each importing only files
below it. A cycle with ES modules' live bindings works until one file reads
another's constant before it is set, and then it is an `undefined` that turns
into a NaN deep in a body, which is the confident wrong answer this codebase
refuses.

QuickJS names every `new Function` frame `<input>` and ignores
`//# sourceURL`, so its runner compiles each file through a native that
evaluates `(function (names) { body })` under the file's own name
(`script.rs`'s `compile`); the window and bun use `new Function` with a
`sourceURL`. Every runner then reads a frame as `parcad-file:<part>/<file>`,
and `__parcadFailure` words a failure the same way everywhere: "the script
threw at line 4 of lib.js", then "called from line 3 of part.js". acorn
costs 110 ms for a 100 KB file in QuickJS and 9 ms in the window, so the
sandbox keeps each file's rewrite by a digest of its text (`BODIES`) and
loads the acorn bundle only on a miss; a part that imports nothing never
loads it at all. A script's build cache re-reads every file it imported
before it is reused, the way it already re-read imported parts and fonts.

The host keeps the files together: a snapshot holds every file and a restore
puts them all back, and the digest a thumbnail is keyed to covers every file
(`projects::digest`), so an edit to a library is never invisible to them. A
project of one file keeps its script's own digest, so its thumbnail did not
go stale for this. `read_project` gives a project in several files an
outline instead of its whole text — each file, its imports, and each
module's exports as `signature :line` with the first sentence of its comment,
each file's functions in turn within about 3.5K characters — and returns one
file, numbered lines of one, or one export by name. The window shows a tab per
file, each with an editor state of its own (`app/src/project-files.ts`), and
its language service compiles every file of the project, so an import of a
name a module does not export is marked as it is typed.

### On the bed

A part is drawn once, assembled, and printed in pieces. `print_layout.rs` works
out the second from the first: a piece is a body alone, or the bodies of one
`printedTogether`, or bodies drawn to print in place (no way up of their own,
clear of each other, boxes reaching into each other, starting on one plane, as
a hinge laid open does; a cap on its jar starts higher and comes apart). Each
is turned by its `.printedUp()` and measured against the bed by itself.

The window's Print view, a chat's, the 3MF and `prints_on` read that one
answer, so none of them can say something else. It is not a variant: a
variant is another part, with checks of its own, and this is another look at
whichever is on screen.

Where a piece stands on the bed is for looking at. Bambu Studio 02 reads the
file, keeps each piece's turn and places the pieces itself, so nothing here
packs tightly. It is laid out as a careful person would (`print_layout/`):

- `outline.rs` turns each piece on the bed until its straight sides run along
  the bed's. A piece with none lies in its smallest box, a round one as it is.
- `arrange.rs` turns alike pieces to lie alike, a mirrored pair with the same
  end back, and stands them side by side in the script's order. Every piece goes
  in rows about the middle of the bed, the tallest row at the back.
- A part already drawn as it prints is not moved at all, unless the bed takes it
  only turned square: a 200 mm plate drawn at 45° is 283 mm across.

A way up is the author's. A lay-flat export was built and removed in September
2026 (8c448582) because it did what a slicer does and few parts say which way up
a piece goes. What a slicer cannot know is that way up, and that is what the file
now carries.

A piece with no `.printedUp()` is stood as drawn. Where that leaves nothing flat
on the bed (`drawn.rs`, where a loft's straight side counts as flat and the kernel
calls it a spline), it is laid on the largest flat side the bed takes, in the
Print view and in the 3MF: a ring standing on its rim is no way to print it. That
choice is never passed off as the author's. `print_check` flags `on_edge`, and asks
the model for the `.printedUp()` with each flat side written out as the call that
rests it there; the export names the pieces laid for want of one. It is a problem for
the model to settle, so the view says nothing over or under the part, and the window
lists it in Problems. What hangs of such a piece is not judged until it has a way up.
A `.printedUp()` that leaves an edge down is the author's word: it stands so and is
flagged, unless the user prints with supports. Bodies printed in place are never
laid or asked for a way up: they are drawn as they print, and one given a way of its
own comes apart from the rest.

The side people see goes on the bed. It prints smooth there, and supports mark
the side over it.

The bed is the one `brief: { printer }` gives, or 256 mm when nobody has said.
The size is the user's to state, `{ name, bed: [x, y, z] }`; the table of common
printers in `printers.rs` only saves looking one up, is the one place that knows
any of them, and a name it does not hold leaves the brief `unjudged` with the
question to ask. `jointGapMm` beside it is the room two printed pieces need on
that printer. Every joint reads it as the graph is built, so the graph carries
the sizes it came to and no copy of the number.
A piece it does not take is the print check's first flag, with the plane to
cut it at; a cut only makes a piece smaller, so that needs no build. Overhang
is a flag until `brief: { supports: true }`, the user's word, turns it into a
line saying how much support the piece takes.

### A seam is the user's line

A piece too long for the bed is cut along a line that locks: `splitAt(at, { up:
"x", seam })`, where `seam` is the script's own open curve of section entries,
`[out, across]`, or the name of a ready-made one, `"puzzle"` or `"dovetail"`.

Three parts, kept apart so that a new joint changes one of them:

| part | where | what it knows |
|---|---|---|
| cut along a line | `Op::SplitAt`'s `seam` | a line, a gap, the way the walls run |
| fit a line to a face | `Sized` beside it | how wide a face it was drawn for, and how often to repeat it |
| the ready-made lines | `READY_SEAMS` in `app/src/dsl/seams.ts` | what a puzzle and a dovetail look like |

A new ready-made shape is one entry in that table and one in `eval/seams.json`,
which holds the DSL and the core to the same lines. The kernel and the graph
know none of the names, so no saved script and no graph version moves. A seam
is an option of the cut and never a kind of object: a peg, a screw or a magnet
is geometry the script draws on the halves, not another option of `splitAt`.

- **The line** is `crates/parcad-core/src/seam.rs`. A sized one is fitted to the
  cut face the kernel measured, which no script can know: a knob to about 55
  mm, and one of its own for every separate stretch of face, as on a frame's
  two posts. A puzzle is one smooth curve from side to side.
- **The cut** is `under_the_seam` in `backend/ops/treatments.rs`. The seam's
  walls run the way the part prints, so both halves lie flat and the knob is
  printed in the plane of the layers. A cut lying on the bed has no such way
  and is refused. The gap, 0.2 mm unless the script says, comes off one side,
  stepped in close round the line (DEV_GOTCHAS, "A seam's gap is stepped near its line").
- **The lock** is measured on the finished bodies (`parcad-occt`'s `seam.rs`),
  never read off the line: a hole beside the seam or a chamfer over it can
  free what the line held. Both are sliced at three heights and the outlines
  pulled apart every 10° and along every side of the seam. The least overlap on
  the loosest way is what the plastic would have to give; from 0.3 mm the
  joint locks. A slanted tab holds a pull along x and slides off along its own
  sides, and a test of one direction passed it.
  A `slides` check with `catches` asks the same of the two whole solids, one
  direction at a time, at 5 to 9 s each on a puzzle and a direction for every
  half degree of its curve; the outlines look over all of them in 0.3 s. The
  two agree at the loosest way: 2.549 mm against 2.555 on a puzzle, 1.910
  against 1.912 on a dovetail, and both let the slanted tab go. A test holds
  the last two.
- **The reply** is the `joints` verdict (`parcad-evaluation`'s `joints.rs`),
  one sentence a joint. It flags and never refuses: a seam to be glued is a
  fair thing to want.

How much load a neck carries is not measured, and the reply says so. No seam
has been printed yet.

### Pins, numbers and pieces that drop in

Three more ways to put printed pieces together, each a graph op that says what
is wanted and leaves the place to the solid the kernel has:

| what a script writes | the ops | what the kernel finds |
|---|---|---|
| `.splitAt(150, { pins: 2 })` | `SplitAt`'s `pins`, one `Pin` a pin | where the pins stand, and how large |
| `.splitAt(150, { mark: true })` | `Mark` on each side | a flat place for the number, and its size |
| `dropIn({ body, coat })` | `PocketFor` in the body, `StepIn` on the piece | the outline both share |

- **A place** comes from `crates/parcad-occt/src/room.rs`: the solid is sliced
  at every height the thing reaches, and a place is good where every slice has
  material round it. Pins stand well inside the edge and as far apart as that
  lets them. Both sides of a cut and each pin ask the same question of the same
  uncut shape, so they agree without the graph carrying an answer; the last
  answer is kept, and the whole of each hole is measured inside the solid
  before it is cut.
- **A pin** prints lying down, its layers along it, so bending does not peel
  them: `lying` is in the graph, and a pin's body says it as its `printedUp`.
  The ready outline has eight sides and lies on one. Its hole ends in a point,
  because a flat roof sags onto the pin; an outline of the script's own gets a
  flat end, since no one point suits every outline.
- **A number** goes on the cut face, which the join hides. A seam's cut is seen
  from above, so there it goes on the side that lies on the bed, near the seam.
  `mark: true` counts in the order the script cuts, an imported part's own
  cuts included, and a script run again counts from the start.
- **A piece that drops in** is stepped in from its walls, and its pocket is its
  outline taken straight from its foot to its top. Cut with the piece itself, a
  rounded top edge closed the pocket over it, which the measurement caught.
- **The reply** is the same `joints` verdict. Pins are read from the distances
  between bodies; a dropped-in piece is lifted out along `up` and must run into
  nothing (`crates/parcad-occt/src/dropped_in.rs`). Neither holds by itself, and
  the verdict says glue does.

The gap of all of them is `brief: { jointGapMm }`, as a seam's is (`jointGap` in
`app/src/dsl/seams.ts`). None has been printed yet.

### A part in several variants

`partParams(defaults, { variants, refuse })` declares the forms a part is made
in, each a name and the parameters it overrides. A default that is a function is
worked out from the others, whichever variant is built. The script works every
variant out on every run, so a misspelt key, two variants that are one part and
values `refuse` turns away are errors whichever is being built.

Which variant to build is the runner's word, not the part's:
`__parcadRunPart(attempt, trace, variant)`, from `script::build_with`,
`engine.ts` and `tools/run.ts --variant` alike. One run makes one graph, and a
graph says nothing of variants, so no host is too old for it. What the script
declared goes to the host beside the graph (`Script::variants`), as `note()`s
and sized holes do, with the bodies its `sameInEvery` checks name: no single
build can judge those.

`variants.rs` in the host is the sweep. Each variant is a script run, a graph
and an ordinary evaluation; the sweep adds an order, a clock and a memory:

- **Order.** Each variant is judged after the one it shares the most bodies
  with (`Doc::body_keys`), because the worker still holds that one.
- **Clock.** The whole call has one `timeout_s`, or the host's default for each
  variant, its scripts and its builds alike. A variant it has no time for is
  `pending`, named, with what it got to. A missing kernel or a full host leaves
  a variant pending too: only a refusal about the part counts against it. In a
  page, which runs a call again from the top for every kernel answer and finds
  each by the whole request, every variant is given the call's time: a clock
  that ran down would ask for another build each pass.
- **Memory.** A finished variant is kept by its graph (`JUDGED`), and one built
  only to be compared by the same (`DRAWN`), apart from the builds the
  host keeps, of which eight are certain, so a part made in more forms than that still finishes over several
  calls. Every account on a host shares them, so they are bounded by weight.

The door reads the sweep. `save_project`, `edit_part` and `export_part` refuse
while any declared variant fails. `export_part` (`pass`) also refuses while any
is pending, whatever reason is given: nobody knows yet what it would be a reason
for. A save and an edit keep a text that prints nothing (`keep`), so they go
through and open with `not_judged_yet` and the evaluate_part call that finishes;
docs/DEV_GOTCHAS.md, "An edit refused until it was judged", has why. One motion pair longer
than the most a host gives any call (60 s hosted) would leave a variant pending
for good, and one variant would then shut in the whole part. So a variant that
had such a call and did not finish is known as that (`Standing::Stuck`): the
others are judged before it is tried again, `allow_failing` with the user's
reason lets the export through, and the reply, and the file, say "not
measured" and what. A part made in one is let through the same way
(`Door::not_measured`); before, it could not be written at all.

`against: "saved"` with no `variant` compares every one, since the variant an
edit reaches unasked is the one nobody named; asked for fewer, it names the rest
as not compared, and `unchanged` stands alone only where nothing is short of it.
What a variant is held to is compared too, and named at the top when it changed:
checks, brief, mechanism, anchors, `sameInEvery`, tags, how a body is made.

It builds each variant twice, from the disk and from the edits, every file read
once for both, and compares (`parcad-evaluation/src/variants.rs`). Equal body keys are equal
bodies without a build. Otherwise every face and edge is matched by kind, area,
place, direction and radius within a micron; failing that, one rigid move is
looked for that takes them all across, and what is left is a change, said with
its largest face and the tag on it. Only the drawing half of an evaluation is
needed, so no checks run for it. A variant the edit left alone is not judged
again: the same bodies are held to the same rules.

The window builds the variant on screen first and the others behind it
(`variant-sweep.ts`), through `/api/measure-aside`, whose kernel requests go to
a worker of their own, then holds them to each other (`/api/beside-each-other`):
`sameInEvery`, and variants that are one part in two positions. An edit stops
them and forgets every mark. What the switch shows pressed is ahead of the
geometry while a variant builds and after one fails, so whatever names what is on
screen, an export's file first of all, reads `state.lastVariant`. Where builds
are counted against an account, a variant is measured when it is shown.
