# DSL gaps

What writing `examples/` ran into, modelling twelve standard mechanical parts
(flange, pillow block, motor mount, manifold, tee, pulley, extrusion, V-block,
coupler, standoff, heat sink, knob).

**§0 is what the language cannot express at all** — parts that were wanted and
are absent because no operation produces the shape. **§1 onward is friction**:
things that model correctly but cost more than they should. All twelve parts
build exactly and are measured in `eval/cases/`, so nothing from §1 on is a
blocker. Entries since fixed are kept and marked, with what the fix was: a closed
gap is the most useful record when judging whether the next one is real.

---

## 0. Not expressible: the feature is missing

**Corrected once already.** This section said a cone was out of reach because
`opencascade-sys` binds no `BRepPrimAPI_MakeCone`. Wrong layer: a cone is a
revolved triangle, and `BRepPrimAPI_MakeRevol` *is* bound — as are `MakePrism`
and `ThruSections`, with `Edge`, `Wire` and `Face` to build a section from. The
kernel was never the constraint; our graph was. Before recording something as
impossible, check the layer that would implement it, not the layer above.

### Since fixed, by the same route

- **a revolved section** — `Op::Revolve`; `cone()` and `countersink()` came with
  it.
- **extrude an authored outline** — `Op::Extrude`, as `extrude(profile, h)` and
  `ngon(sides, size, h, { across })`. Convex outlines only, the same rule as a
  revolve section; `hex-prism` checks it against the closed form for a hexagon.
- **mirror** — `Op::Mirror`, as `.mirror("x")`. A composition rather than a
  binding: `gp_Trsf::SetMirror` is bound only for an *axis*, a half turn about a
  line rather than a reflection in a plane, and the reflection is that half turn
  composed with a point inversion — both bound, both exact. `mirrored-hand` is a
  chiral part whose bounding box tells the two apart, because their volumes
  cannot.
- **section / cut-away for inspection** — a view concern rather than a geometry
  one: `view.rs`'s `Section`, the viewport plane control, and `section` on
  `evaluate_part`, with the part untouched and every measurement still of the
  whole solid. OP_ROADMAP §8, docs/PERCEPTION.md §7.
- **a helix, and a taper along a sweep** — `pipe({ helix: { radius, pitch,
  turns, endRadius, hand } }, d, { taper })` and the same path and option on
  `sweep(profile, …)`. Asked for by a model building a unicorn over MCP, which
  faked a mane, a tail and a spiral horn out of stacked primitives. The helix is
  a line in a cylinder's (or, with `endRadius`, a cone's) parameter space, its
  fitted 3D curve measured within 1e-8 mm of the exact helix and refused past
  1e-4; the sweep is `BRepOffsetAPI_MakePipeShell` in Frenet mode, which on a
  helix is its screw motion. Five cases hold it to closed forms at 1e-6 of
  BRepGProp — `helical-spring`, `square-coil`, `left-hand-hook`,
  `tapered-strand`, `spiral-horn` — and `refuse-coil-through-itself` holds the
  pitch check. The taper is linear in *length* along runs and bends but in *turn angle* on a
  helix, measured: `spiral-horn` reads 811.62 mm³, where length would give
  614.81.

  A helical groove cut through the cylinder it wraps was recorded here as
  opening past two turns. That was parcad's seam-pcurve pass damaging the
  cylinder's side, not the boolean, and a guard added on main for another part
  had already fixed it when the helix landed (docs/DEV_GOTCHAS.md, "A helix cut
  through its own cylinder"); `helical-groove` holds it to a closed form.
- **a screw thread** — `threadedRod(size, length, { clearance, chamfer, hand, pitch })`
  and `threadedHole(size, depth, { through, clearance, chamfer, hand, pitch })`, lowered
  to `Op::Thread`: the ISO 68-1 basic 60° profile, a size from
  `METRIC_FASTENERS` (which now carries the ISO 261 coarse pitch), an inch
  thread by name, `"1/4-20"`, or `{ diameter, pitch }` for anything else of
  that profile — an M40 × 3 jar neck. The tooth is swept in the axial plane along a
  helix of one edge per turn, unioned with a core of exactly the swept height
  and squared off by cutting two boxes; every build is measured against the
  slab closed form and refused past 2e-5. Five cases hold it — M8 at 3, 8 and
  20 turns in both hands, a bolt and nut pair at a 0.2 mm clearance read back
  as 0.200 between them, and the seeded `examples/screw-top-jar.js`.
  `chamfer` finishes an end since 2026-12-17: 45°, to just inside a rod's root
  or just past a hole's major diameter, the cone in the closed form too
  (`thread-ends`, `thread-ends-sizes`). Square stays the default, since a rod
  cannot tell the end a head joins from a free one, and the print check fails a
  square free end by name (docs/GOTCHAS.md, "Threads: how an end is finished").
  Not here: rounded roots (ISO's d3), tolerance classes (6g/6H are a clearance
  here), a thread run-out, tapered pipe threads, and any profile but 60°. `holeFor(size, depth, { tapped: true })` stays the drawing
  of a hole a machinist will tap.
- **several bodies that stay several** — `return { base, lid }`, an object of
  named shapes in place of one, lowered to a root-only `Op::Bodies`. The cheap
  end of the multi-body row, and deliberately only that: the bodies are built,
  measured and exported together and never fused, each is measured alone
  (`named_bodies`, with its own `pieces` count for the accidental split the
  part-level `bodies` could not name), and every pair is measured on the exact
  solids (`between_bodies`: the `check_fit` verdict, clearance and shared
  volume). STEP writes a solid per body; STL one file, or one body by name.
  `examples/lidded-box.js` is the seeded one; `split-halves` in the corpus is
  the two printable halves §9 asked for, held to the closed form of the kerf.
  Not here, by decision: joints, mates, constraints, assembly hierarchy,
  instancing across parts — a body sits where its script put it, and the
  fit between two is measured, not solved. Motion is a *check*, not a
  placement: `{ turns: { body, about, at, degrees }, clearOf, atLeast }` and
  `{ slides: { body, along, mm }, ... }` certify a body's clearance over its
  whole travel on the exact solids, and `catches` with `deeperThan` says a
  latch bites; the part is still drawn as it prints, and nothing in the
  graph moves (`Check` in `read_docs dsl`, with the hinged-box recipe under
  `TurnCheck`). Nothing selects across bodies:
  a tag lives in the
  body that made it, and a treatment cannot take the group as its child.
- **one part inside another** — `importPart(name, params)` runs a saved
  part's `part.js` and returns what it returns, and `partParams(defaults)` in
  that part declares what it takes; an importer passing a key it does not
  declare, or a value of another type, is refused with the keys it does. Not
  an op: the imported nodes enter the graph as if written inline, so the kernel
  and every measurement are unchanged. Each runner hands the DSL a reader —
  `projects::read` in the sandbox, the host's `read_project` in the window,
  the script's own folder or `--parts` in `tools/run.ts`. `examples/` seeds
  `templates/standoff` and `plate-on-standoffs`, which the corpus holds to its
  closed form. docs/GOTCHAS.md, "An imported part is the saved file", has what
  it does not do.
- **a thin wall lofted through fitted sections** — `loft(sections, { wall: t })`
  for sections that are each one `{ fit }`: the kernel makes the inside itself,
  stepped `t` along the outside's surface normal at any lean, on the
  outside's parameters, and reports the wall it measured between the two skins
  as `loft_wall_mm`; `bottom`/`top: "closed"` give an end a floor. A lampshade
  used to be a loft minus a loft of hand-stepped points, which pinched to
  0.001 mm between smooth sections and was 1.21 mm thick for 1.6 asked
  between ruled ones. `walled-cone`, `walled-sleeve`, `walled-bowl`,
  `walled-dome` and `walled-shallow-shade` hold it to closed forms, the last
  three at 9–11° off flat. Not here: a wall on corner or arc sections (cut
  `loft` of `inset`s instead), or a wall whose profile bends tighter than
  its thickness.

What a mainstream tool has that this still does not, with the cost of each here,
is in [OP_ROADMAP.md](OP_ROADMAP.md).

- **arcs and splines in a section, re-entrant sections, spline paths** —
  one section type for `extrude`, `revolve`, `loft` and `sweep`: corners, `{ at,
  round }`, `{ through }` and `{ radius }` arcs, `{ spline }`, `{ bezier }` and
  `{ bspline }` curves, a loft that ends on `{ z, point }`, and `{ spline }` as a
  `pipe`/`sweep` path. Resolved in `parcad-core/src/section.rs` into exact
  arcs and B-spline poles, not polygons; OP_ROADMAP §2 has the prior art, the
  twelve closed forms and what it did and did not move. A re-entrant section
  builds, because the refusal's reason ("no exact distance field", then
  "vertex pairing is a silent guess") went with the implicit kernel and the
  loft's compatibility pass; `re-entrant-loft` holds the pairing to a frustum's
  closed form. `examples/hydraulic-line.js` draws its gland as the catalogue
  section now.

- **curves given by a formula, and involute spur gears** —
  `{ curve: (t) => [x, y], from, to, tolerance }` in any section, and
  `spurGearOutline({ module, teeth })` built on it. The kernel cannot run a
  script's function, so the script draws it: cubic Hermite pieces on the
  function's own points and directions, halved until each is within the
  tolerance, sent as a C1 B-spline with the bound beside it. Given the exact
  `derivative` and a bound `fourth` on the fourth derivative the bound is
  *certified* (the Hermite remainder, √2·m·h⁴/384 a piece); a bare function
  gets an *estimated* one, read off the function between the pieces, and the
  report says which as `curve_bound`. The kernel measures the built curve
  against points of the function the pieces were not drawn through
  (`deviation_mm`) and refuses a graph whose curve contradicts its bound.
  Module 2, 20 teeth, 20°: every flank certified within 7.1e-6 mm in eight
  pieces, read back from the exported STEP 2.9e-6 mm from the analytic
  involute; the routes it replaces were a `spline` through ten samples
  (1.8e-3 mm, built, nothing stated), a `fit` through twenty (4.5e-4 mm,
  `deviation_mm` against the samples only), an arc per flank (0.037 mm) and
  the pulley's cylindrical grooves (0.8 mm). `spur-gears` holds a meshed pair
  to the 0.094 mm flank gap 0.1 mm of backlash predicts; `involute-gear`
  holds a flank to points on the involute and 0.01 mm either side.

- **profile-shifted gears, and a pair that meshes** — `profileShift` on
  `spurGearOutline` moves tip and root out by x·module and thickens the tooth
  by 2x·module·tan α, which is how a pinion under 17 teeth avoids undercut;
  the undercut refusal names the least shift, `1 − (z/2)·sin²α`.
  `spurGearPair({ module, teeth: [z1, z2], profileShift, backlash })` returns
  both outlines, the centre distance from the working pressure angle
  (`inv αw = inv α + 2 tan α (x1 + x2)/(z1 + z2)`), the tip shortening that
  keeps 0.25·module of root clearance, and the turn that faces a space to a
  tooth — `180/z2` only for an even count, which the old advice got wrong for
  odd ones. It refuses a pair that jams below a base circle or whose contact
  ratio is under 1. `shifted-pinion` holds a 12-tooth, x = 0.3 pinion's tip,
  root, base-circle tangency and reference-circle thickness to the formulas;
  `shifted-gear-pair` and its turned twin read the 0.050 mm backlash/2 gap at
  the 42.572 mm centres a shifted 12/30 pair needs. A simulated hob — a basic
  rack with a 0.38·module tip radius rolled through a blank in 0.25° steps —
  leaves that pinion's whole flank on its surface to 0.1 µm and the radial
  line below the base circle up to 0.39 mm inside its material, so the
  outline keeps nothing a hob removes; unshifted, the same hob cuts the
  12-tooth flank away from the base circle up to r = 11.33 mm, which is what
  the refusal is for.

- **one hole's teardrop** — `teardropHoles({ on: "axle_bore" })`, and
  `bridgeHoles({ on })` with it. The holes are still found on the built
  solid; `on` keeps those a face of which carries a named tag, the tag on
  the hole's cutter, so the round seats beside a pointed axle bore stay
  round whether they are cut before the call or after it. A hole on its
  side `on` names is pointed or refused, never left as drawn: an unknown
  tag, a tag on no round hole, a hole standing up, a roof too thin for the
  point and a roof that is not whole each name the fix. Under `on` the
  pointed faces carry the hole's tag, `print_check`
  names the call as written and offers the teardrop one tag at a time,
  each measured, and an older host refuses `on` by name rather than
  pointing every hole. `keel-one-bore-teardrop` and `keel-seats-cut-after`
  hold one solid both ways. Left: the graph cannot tell an `up` written in
  the call from one `.printedUp()` gave it, so `print_check` names the call
  without it; and a transform after the call moves the point with the
  hole, which `print_check` measures but nothing refuses.

### Since fixed: placing one shape against another

- **a world point in a frame's own coordinates** — `frame.toLocal([x, y, z])`
  and its sibling `frame.toWorld([x, y, z])`, and `frame.reach(axis, { z })`
  for where a frame's own axis meets a world height: arithmetic in the
  script, the graph unchanged. `toLocal` of a frame is a plain
  `{ origin, x, y, z }` of local numbers, which `.in()` refuses by name and
  `toWorld` makes a frame again; a point is never changed in place. A
  66-body assembly drawn in a 12° deck lost its world-to-deck helpers with
  it: seven hand formulas on the tilt's sine and cosine (the deck's depth
  at a world height, the world point in the deck, the back wall at a
  height, the deck's height from the switch, the knob axis) became
  `reach`, `toLocal`, `toWorld` and `DECK.z`, and the built graph differs
  from the original by 7×10⁻¹⁵ mm in 19 numbers, every one of its 66
  bodies measuring the same. `frame-to-local` holds a `toLocal` standoff
  and a `reach` pilot hole to their closed forms. In
  `eval/field/where-the-screw-meets-the-boss.md` Sonnet grades 8/12 SOUND
  after, against 0/8 before (by `Math.tan`): all 12 placed the hole with
  `reach`, and the 4 not SOUND stopped before their verdict line. Haiku
  grades 0/16 SOUND before and after, right every time by typed decimals,
  and never takes it. Left: `toLocal(shape)`, the inverse of `shape.in(frame)`,
  waits for a part that needs it; a point turned about an axle in the plane
  is still `Math.cos`.
- **anchors a part declares** — `shape.anchor(name, frame)` names a frame on
  a shape in place, `shape.anchor(name)` reads it where the shape stands
  now, `anchors()` lists them, and `mate(mine, target)` moves a shape so a
  frame of its own lands on another, z axes opposed and x kept;
  `plug.mate(board, "usb")` mates the anchors both name. Held in the shape's
  own coordinates, an anchor follows every move, `in` and `mate`, and comes
  through `importPart` with nothing in its path; a multi-body import's
  object reads one off whichever body has it. A cut, a treatment, `shell`
  and the print tricks keep the base's, never a cutter's; a union merges
  them by name and refuses a name two parts share only when it is read,
  naming each copy; `repeat` numbers its copies' (`top-0`, `top-1`); any
  other op drops them, `offset` and `thicken` because they move the surfaces
  a frame was declared on, and a read names it. A `turns` or `slides` check,
  and a mechanism's joint, take a frame for its axis: `about: hinge`. The
  graph carries each anchor where its body is returned, and the reply
  measures it: `off_surface_mm`, 0 on its body's surface, with `in: "air"`
  or `"material"` off it, and on the surface `z_points`, out of the body or
  into it, which no tool measures. `read_project` lists the names a part
  writes out. Read against BOSL2, build123d, CadQuery, Onshape, Fusion,
  SolidWorks, FreeCAD Assembly4 and KCL at their sources; the name match
  (SolidWorks), numbered pattern names (build123d) and motion about a joint
  frame (Fusion, build123d) were taken from them, and opposed z (BOSL2,
  CadQuery's Axis default) kept over coinciding frames (build123d,
  Assembly4). `templates/dev-board` names its USB mouth and mounting holes,
  and `examples/board-case.js` places a case's standoffs, pilots and port on
  them alone: `anchor-imported-board` holds it to its closed form (11157.989
  mm³, the port at y −3..8, z 5.6..11.6, each mount 1.1 mm in air, the
  hole's radius), and `anchor-mate` a plug on a tilted board's mouth
  touching over exactly 21.84 mm². In
  `eval/field/cut-the-port-for-the-board.md`, a port cut for a board the
  model did not write, Haiku grades 6/8 SOUND after against 0/8 before and
  Sonnet 8/8 against 0/8, all 32 trials right either way: what moved is the
  route, and Sonnet's 15 refused builds before (`face()` asked of the
  imported union) became one build a trial. Left: an anchor on a face that
  exists only after a union waits for frames read off built faces (tier 2);
  a multi-body import placed as one unit, carrying its bodies' anchors,
  waits for that assembly value; `read_project` lists only names written
  out.

**Found moving a large assembly onto anchors** (its four configurations measuring the same, field for field):

- An anchor is read off a shape, so a module that reads another body's frame
  needs that body's one built instance in scope; the assembly now exports it
  where it had built each body twice to read a frame. A frame read in a
  module the body's own module imports stays a function: two files importing
  each other are refused, so the body needs a file of its own first.
- A print trick's `up` and the body's `.printedUp()` say one thing twice
  when one shape is both a printed body and a turned reference: the refusal
  makes the printed body declare how it prints (it had been judged as drawn,
  with nine times the unsupported area), and the turned reference keeps the
  trick's `up`, having no print orientation of its own.
- A point turned about an axis is still `Math.cos`: a shape rotates about
  any axis and a frame turns about its own z, but a point does not.
- A note the script computes can mix frames silently, a distance in a tilted
  frame added to a world height; a built extent is the reply's to measure,
  and the note stays wrong until it reads one.

### Since fixed: an inch screw by name

- **an inch screw by name** — every hole helper and a modelled thread takes
  `"1/4-20"`, `"#8-32"` or, where no thread is cut, `"#8"`, from #2 to 1/2
  (`app/src/dsl/inch.ts`; ASME B18.2.8, B18.3 and B1.1, each number read in two
  tables, since the standards are paid). Everything stays in mm. Asked for a
  #8 flat head with no table, Haiku drew it 0.5 to 0.9 mm too narrow 8 times of
  8 and its checks passed, each holding the number it remembered
  (`eval/field/name-the-inch-screws`).
- **What stays in the part's script**, weighed the same day: a pocket for a nut
  and a seat for a bearing. Haiku drew both right 8 times of 8 with `ngon` and
  `cylinder`, the printer's correction added, so a word for them would save it
  a line. GPT-6 Luna drew no whole part right in 8: a nut would not go in, or
  would spin, in 3, and its other faults were the seat and the holes. Whether it
  would use a word for a nut is open: it used the M5 hole helper in 1 of those
  8, and an inch name in 16 of 16. Measure that before adding one. Washers and
  heat-set inserts are the same case: a size that is the user's own, in one line.

### Since fixed: a hole sized for the printer

- **a hole sized for the printer** — a part says what a hole is and gets the
  size that works on the user's printer, where it carried a tested literal
  the next reader could not read. `holeDiameter(thread, kind)` names every
  kind: the ISO 273 clearances, `"tap"`, `"self-tap"` (a thread-forming
  screw's pilot, 0.8 × d: "Design recommendations for EJOT PT screws" in
  Böllhoff's catalogue 8705, for ABS; none of the screw makers' tables read
  covers PLA or PETG) and the head's `"counterbore"` and `"countersink"`;
  `clearance`, `tapDrill`, `counterbore`, `countersink` and
  `holeFor({ fit })` size the same way. Each draws the brief's tested
  diameter for that hole, `brief: { holeFits: { "M2 self-tap": { diameter,
  because } } }`, else the standard's, plus `holesPrintSmallerByMm` where
  `drawHolesLarger: true` asks for it; a tested diameter is never corrected
  again, a depth never is. A hole on its side takes its own entry
  (`"M2 self-tap sideways"`, `{ sideways: true }`) where the brief has one:
  in Bambu Lab's published M2–M3 tables the two are drawn 0.15–0.55 mm
  apart, the upright one larger. It is never called horizontal, which means
  the hole's axis to some and, on Bambu's page, its opening.
  `holeCoupon({ fits })` prints the trials for those entries, from the
  standard's size to 0.6 over it, upright and on their side, each one's
  drawn diameter engraved beside it and measured on the built part, a
  countersink's by its rim (`hole-coupon`). The reply's `holes` lists each
  kind with how many holes a cut made, their diameter read off the walls,
  the standard's size and source, what the printer added and where that came
  from, and how many lie on their side. It follows a helper's number to the
  cylinder it ends in, so two kinds of one size keep their names, and a
  number the script added to, or passed as a radius, is said to be
  (`holes-of-one-size`; docs/DEV_GOTCHAS.md, "A number does not say which call
  returned it"). `holes_note` asks for the calibration when a hole that may
  be printed is at the standard's size, in one short sentence, and never for
  a body that is bought or cut from a sheet. The graph is the one the script
  built before any of this, so no host is too old for it. An imported part's
  holes are drawn by its own brief, except a hole the importer's `holeFits`
  names. Read against BOSL2 (`$slop`, one number for every hole; its "self
  tap" is for machine screws), bd_warehouse (`manufacturing_compensation`
  per call, inserts only), NopSCADlib (polyholes, no shrink at all), Onshape,
  Fusion and FreeCAD (fit classes, nothing for a process) and the slicers
  (one offset per profile, blind to what the hole is, not in the part): none
  holds a per-kind calibration with its source in the part, none reports
  what was drawn and why.
  In `eval/field/size-the-holes-for-my-printer.md` (a tested pilot and a
  shrink given) Sonnet grades 8/8 SOUND after and Haiku 7/8; before, 15 of
  16 typed the right literals and one corrected the tested pilot a second
  time. In `holes-before-the-printer-is-measured.md` (nothing said about the
  printer) all 16 draw the standard's pilot and ask; before, 4 did, and 5
  drew an invented 1.7 mm one. Left: heat-set inserts, M1.6 and the
  counterbore table, in docs/NEXT.md, "Holes sized for the printer".

**Found sizing a large assembly's holes by name** (measuring the same before
and after, in each of its configurations):

- An assembly can disagree with itself unseen: clearances typed as literals
  carried the printer's correction, and the ones written with `clearance()`
  could not. Named, the second kind reads "uncalibrated" in the reply.
- A hole asked for in a branch a configuration does not build is not listed:
  only a number that became a hole of this build is.
- A roof that rises at 45° from a head's recess to its screw is a cone as tall
  as the radii's difference. Written so, it follows the calibration, and can
  fall a few 10⁻¹⁶ short of the literal it replaced: the bodies measure the
  same, and the print check's readings that are sampled off the mesh may move
  in their third decimal.
- Holes the helpers cannot name stay literals: M1.6 screws, heat-set
  inserts, and a second recess for one head, deeper and wider than the
  first (docs/NEXT.md, "Holes sized for the printer").

### Since fixed: variants as data

- **variants as data** — one part in several forms, each built and checked,
  where a form was a constant to edit by hand and only the one saved was ever
  looked at. `partParams(defaults, { variants: { small: { width: 50 } } })`
  names each and what it overrides; a default may be a function of the others;
  `refuse` returns the sentence for values that make no part. `importPart(name,
  { variant: "small", height: 12 })` takes one, with overrides on top.
  `evaluate_part { variant: "all" }` builds and judges every one, a row each:
  verdict, failed checks, size, and what tells it from the part as it opens, in
  bodies added, gone, moved and reshaped. What was not reached in the call's
  time is `pending` by name. Saving, editing and exporting refuse while any
  variant fails or is pending. `against: "saved"` with `edits` says which of all
  the variants a change left alone, and which rules it changed, matching every face and edge within 0.001 mm
  (docs/DEV_GOTCHAS.md, "Two bodies with one volume, one size and one centroid").
  A `sameInEvery` check holds a body to one shape across the variants that
  state it, and `inPlace` to one place. The window has a switch beside the
  part's name, with a mark per variant.

  Read against what others do. Creo's family tables come nearest: Verify
  regenerates every instance and marks it SUCCESS or FAILURE, and ModelCHECK
  has a third state, not verified, for a model changed since. That is
  regeneration alone, no check of the part and no comparison with what it was.
  OpenSCAD's `-P` with a set it does not
  know warns and builds the defaults; bdbox exports every preset and judges
  none. Nothing read compares a part's variants before and after an edit. From
  the others: the named set (OpenSCAD, bdbox), a state for what was not run
  (Creo), an unchanged one skipped and said to be (Chromatic's TurboSnap), and
  "no changes" as an answer of its own (`terraform plan`).

  A variant is another thing to make. A lid open and a lid shut is one variant
  and a `turns` check, and a sweep that finds two variants differing only by
  where a body stands says so. A form whose fixes this one would not want is
  another part, and both import what they share.

**Found declaring a large assembly's variants** (three flags edited by hand
become four named variants; every graph byte for byte what the flags gave):

- **What it took was some 25 lines of one file.** The flags moved into `partParams`
  and kept their names; the 99 lines that read them did not change. Which form
  a line is for is still a branch at that line: a variant names the parameters,
  and what differs between two forms is as spread out as it was.
- **Two of the four fail checks of their own, and no reply had named one.** The
  form the part opens as is one of them. Its reply, over the budget, said
  `failed` and listed no check under it (docs/DEV_GOTCHAS.md, "Halving every list
  for the longest one emptied the verdicts").
- **Cold, four forms cost what four forms cost; after that an edit does not.**
  987 s for all four from nothing, over two calls, against 234 s for one, nearly
  all of it motion checks. One body changed then: 21 s for all four. A tidied
  comment, held against the saved part in every form: 2.7 s. Reordered cuts in
  one body: 10 s, every body unchanged.
- **How a part is shown is not a form of it.** Exploded, lifted, cut open for a
  picture: the assembly keeps those as flags beside the variants, edited by the
  script that takes the pictures. As variants each would be judged before a
  save. Parameters given for one call and saved nowhere would carry them.
- **An imported part's checks stay behind.** `importPart` brings bodies, and a
  check only where the importer spreads it, so a variant taken from another
  part is judged here by this part's checks alone.
- **Bodies that are one thing in every form are a list to write.** A
  `sameInEvery` over the bought bodies holds, turned and moved as they are
  between forms; nothing suggests which bodies belong in it.

### Still missing

| wanted | needed for | what it takes |
|---|---|---|
| **thread forms past the basic 60° profile** | a trapezoidal lead screw, a buttress or bottle-cap thread, a tapered pipe thread, a rounded root | `Op::Thread` sweeps one trapezoid; another profile is another tooth and its own closed form, a taper a conical core and helix |
| **gear forms past the shifted spur** | an undercut or fillet-rooted hobbed gear, a helical, internal or bevel gear, a rack; a real GT2 flank (`timing-pulley.js` approximates it and says so) | the involute and the profile shift are drawn and certified (above). Below the base circle `spurGearOutline` runs the flank straight in, inside the trochoid fillet a hob leaves (measured), so a strength-critical root is thinner than the part a hob cuts; an undercut gear is refused, because its flank is the trochoid of the rack's tip radius — an offset of an extended involute, certifiable like the involute, meeting the involute at a point found by root-finding. A rack and an internal gear are other `{ curve }` entries with their own closed forms; a helical gear is a twisted loft or sweep of the outline; GT2 is missing its numbers, not a curve type |
| **hollowing a part with faces left open** (Fusion's Shell with faces picked) | a bell blended to three tubes, one wall thick, open at every mouth | `shell(t, { open: part.faces({ facing: "+z" }) })` opens the faces it names, on a plain part and since 2026-12-30 on one with blends across its edges, wherever the round is no tighter than the wall: `eval/scripts/shell-three-tubes-on-a-bell.js` is this part with straight tubes. A turned part hollows with `revolve`'s `wall`, its ends open; a part with features through the wall is its outside minus a cavity built the same way, the tubes `2t` thinner and the seams blended `t` larger, and the mouths come out open because the cavity's parts run past the outside's (the steam top in docs/NEXT.md, "Found recreating the Fusion steam top") |
| **draft on a curved or re-entrant outline** | a moulded boss with rounded corners in one op | the drafted top is a half-plane inset, which only a convex polygon has; draft the polygon and fillet its vertical edges |
| **variable-radius treatments** | a casting fillet that tapers | `Fillet` takes one scalar. A chamfer's legs may differ since 2026-12-05: `.chamfer(1.2, { face: "-z", other: 0.4 })`, or `angle` in place of `other`, with the face the distance lies on named by its outward normal or `{ on: tag }` and refused where an edge has no such face, or two |
| **every combination of a part's parameters** | a family sold by size and colour and fitting, where the named few are not enough | named variants are what is built now, 32 at most, because a save judges each. The whole product of inputs is another question, sampled (pairwise cover) and reported by the input that breaks it, never a door |
| **assembly: joints, mates, constraints** | a pillow block *and* its bearing, placed by a fit rather than by coordinates | the bodies exist (above) and the fit between them is measured; nothing yet *places* one against another — a solver, which is the wide reading of NEXT.md §2 |

Deliberately absent and staying absent: anything that lets a part be
*approximately* right. A "thread" that is a stack of tori, or a cone faked from a
scaled cylinder, is the silent approximation the project refuses.

### What twenty-one real Fusion 360 designs actually needed

The list above came from parts *we* chose to model, which selects for what the
language can already do. Twenty-one Fusion documents from the reference corpus
were exported and measured instead; `examples/fusion360/` carries the ones worth
recreating, with the measured targets. Designs counted once each, not per use.

| feature | designs | parcad has it |
|---|---|---|
| `Sketch` | 19 | n/a — implicit in our ops |
| `Fillet` | 15 | yes |
| `ConstructionPlane` | 15 | n/a — no sketch planes |
| `Extrude` | 15 | yes |
| `CircularPattern` | 9 | yes (`polar`) |
| `Combine` | 7 | yes (booleans) |
| `Revolve` | 6 | yes |
| `Loft` | 6 | yes |
| `Mirror` | 6 | yes (`.mirror()`) |
| `Sweep` | 6 | yes — a round profile is `pipe()` |
| `Sphere` | 5 | yes |
| **`SplitBody`** | **5** | **no** |
| `Move` | 5 | yes (`.at()`) |
| `Shell` | 4 | yes |
| **`Thicken`** | **4** | **no** |
| **`Form`** (T-spline) | **4** | **no, and should stay no** |
| **`Remove`** (delete face) | **4** | **no** |
| `Pipe` | 3 | yes (`pipe()`) |
| **`Stitch`** (surfaces) | **3** | **no** |

**The wall was "parcad only makes analytic surfaces", and it has moved.** 13 of
the 21 have NURBS faces; in the worst (`v10`) it is 575 of 585. `Loft` and
`Sweep` tied at six designs each, each in more designs than `Revolve`, and that
count lifted the hold on both (OP_ROADMAP §3–4). What the counts could not say,
and the recreation targets did, is that the ops alone were not the wall: every
still-blocked target fails on *spline sketch geometry in the section or path*,
which the profile type could not hold — until it could, and one of the four
moved (`untitled2-v1`); the probe showed the other three were blocked on a
different fit, an ornament and a mismatched export (eval/targets/fusion360/README.md).
(UnTriangle v3 looked blocked the same way
and was not: its "NURBS" walls probe as ruled patches, and the real obstacle was
loft's vertex pairing being silently normalised. Recreated — see
`examples/fusion360/README.md`.) `Thicken`, `Stitch` and `Patch` are the
surface-modelling side of that wall, out by decision.

**15 of the 21 are multi-solid.** Some is assemblies proper and some is
construction bodies that never get combined, so the row is softer than 15/21
sounds — but it is not 1-in-20 either. The graph can now hold several solids
(`return { base, lid }`, above); what it cannot do is the assembly half, where
a body is *placed* by a joint rather than by its own coordinates.

In proportion: one author, 21 documents, skewed toward decorative and 3D-printed
work rather than the machined fittings `examples/` covers. Evidence about
priorities, not a specification, and reproducible from
`reference/fusion/*/measurements.json` if that folder is present.

### What `Revolve` cost

**`role: "hole"` does not recognise a conical opening.** A countersink rim
is an inner boundary of the top face by any reading, and the term drops it, so
`cover-plate.js` selects on `curve` and position instead. Same cause as §6.

## 1. No polar array. Every round part rewrites the same loop — **FIXED**

`polar(count, radius, { straddle })` and `around(shape, count, axis)` sit beside
`grid()` in `dsl.ts`, with unit tests in `dsl.test.ts`. `grid()` gave rectangular
patterns only, so a bolt circle was authored arithmetic —
`((i + 0.5) / bolts) * Math.PI * 2` — repeated in `flange.js`,
`knurled-knob.js` and `timing-pulley.js` with only the count and radius
differing. That is where the standards knowledge hid: the `+ 0.5` is what makes
ASME bolt holes straddle the centrelines.

Two shapes were needed, not one. `polar()` returns *points* for `repeat()`, the
way `grid()` does; `around()` spins a whole *shape*, for a feature that is not
rotationally symmetric — a T-slot on each face of an extrusion, a flute around a
knob — and emits the first copy untransformed rather than a rotation by zero, so
it produces exactly the graph the hand-written version did.

Worth keeping: those two parts place cutters *exactly* on a surface, and moving
from `cos`/`sin` to a rotation changed their face and edge counts (72 faces to 61
on the knob) while leaving volume and area alone. The solid is the same; its
B-rep partitioning is not.

## 2. Selecting "the outermost" edges needs one selector per corner

`extrusion-2020.js` wants the four outside corners of the profile rounded. `"|Z"`
matches **37** edges, because every T-slot contributes edges running along the
extrusion too, and there is no way to say "of these, the ones on the outside", so
the script enumerates `[">X and >Y", ">X and <Y", "<X and >Y", "<X and <Y"]`.

**Fix:** either a `convex: true` / `role: "outer"` term in `EdgeQuery`, or allow
a directional selector to be scoped by provenance (`generatedBy` exists for
queries but the compact string form has no equivalent). The former is the more
useful: "break every convex edge" is a real manufacturing instruction and
currently inexpressible.

**Landed (2026-09-12):** `edges({ dihedral: "convex", parallel: "z" })` says
it, and `{ on: "profile", dihedral: "convex", parallel: "z" }` scopes it to
one feature's faces; [SELECTORS.md](SELECTORS.md).

## 3. `adjacentTo: { faceNormal }` over-matches on cylindrical faces

A rim is adjacent to its own bore wall as well as to the flat face it sits in,
and a cylindrical wall answers to axis-aligned normals. On `manifold-block.js` a
bore drilled along **X** has both end rims matched by
`adjacentTo: { faceNormal: "+z" }` — the query meant to say "opens onto the top
face" picked up 8 edges instead of 6; on a plain block with one cross-drilling it
matches 2, both the +X/−X rims. `at: { z: "max" }` says what was meant and is
what the manifold, tee, pulley and knob use. The face-normal form is still
correct where every hole is drilled along one axis (`bracket.js`, `flange.js`,
`heat-sink.js`, `motor-mount.js`).

**Fix:** restrict the adjacency test to planar faces, or make the normal test
require the *whole* face to face that way rather than any sampled point. Decide
deliberately — a bore wall genuinely is adjacent, so the behaviour may be right
and the documentation wrong. Either way `EdgeQuery` should say which.

## 4. A blended union that cannot build refuses with a measured radius *(was: aborts the kernel)*

Three shapes used to crash OCCT with `SIGABRT` rather than returning a refusal,
all three hit while modelling ordinary parts:

| shape | first seen | radius that fails |
|---|---|---|
| two coaxial cylinders meeting exactly on a face | `flange.js`, hub on plate | every radius tried, including 1 mm |
| a union of four solids where two land exactly on the others' faces | `motor-mount.js`, gussets | 2 mm |
| two equal-radius cylinders crossing at 90° | `pipe-tee.js`, r = 21 | 2 mm and up; r = 16.7 is fine |

The workarounds are in the scripts, commented: bury the hub into the plate, blend
the two plates and union the gussets on afterwards, make the tee's run and branch
different diameters. All three are also what the real part looks like, so the
examples did not have to lie — but a part that *is* two coaxial cylinders has no
such escape.

**What landed** (after a field session bisected radii by hand, three evaluations
per number): the fillet boundary catches what OCCT raises
(`ParcadEdgeTreatment::build` in the vendored wrapper), so these arrive as
refusals, and the failure path probes below the failed radius — five bounded
bisection attempts, each held to build + containment + validity — so the message
names a radius *measured* to build, or says, measured, that none did. It also
reads the seam: the coaxial hub refuses naming the tangent face-on contact and
the overlap workaround; the equal tee refuses naming the 4-way seam junction at
the saddle and 1.13 mm as the largest radius that built.
`refuse-tangent-blend-union` and `refuse-unblendable-junction` pin both, and
`refuse-oversized-fillet` pins the same contract on the treatment path (5 mm
fails on the 10 mm cube; 4.85 mm is measured to build). Still open: the shapes
themselves refuse, and a probe that segfaults or spins ends as a crash or a
timeout naming the probe, which is what the worker process and its deadline are
for.

## 5. Four primitives go a long way — and where they stop (see §0)

Box, sphere, cylinder and — since §0 — a revolved section. The first three cover
a surprising amount alone: a hexagon is three intersecting slabs, a 90° vee is a
rotated cube, a triangular gusset is a cube cut by a rotated cube. Each is
*exact*, better than a sketch that has to be constrained, and adding a profile
type should not come at the cost of it. `intersect(slab, slab.rotate("z", 60),
slab.rotate("z", 120))` is a hexagon by construction and cannot be off; an
authored sketch needing a constraint solver is a different kind of object.

Where they stop is §0. The one worth repeating here is the sweep:
`timing-pulley.js` approximates a GT2 tooth with a cylinder per groove and is
marked APPROXIMATE in its first line, because burying that in the geometry would
be the silent approximation this project refuses.

## 6. `role: "hole"` means "a closed circle", which a D-bore is not

`knurled-knob.js` has a 6 mm bore with a flat. Its bottom outline is a straight
edge plus an arc, so `role: "hole"` matches **nothing** — a loud failure whose
reason is not obvious from the message. The knob selects
`{ generatedBy: "bored", at: { z: "min" } }` and expects 5, because the kernel
hands the arc back in pieces: a real assertion, but not a number anybody can
predict from the source.

**Fix:** `role: "hole"` should probably mean "an inner boundary of a face", which
a D-bore outline is, rather than "a full circle". At minimum the refusal should
distinguish "no edges matched because nothing was circular" from "no edges
matched at all".

**Half done (2026-12-23):** a hole of any section can be *checked*, with
`{ holes: { across: [5.5, 6] } }`, and is measured in every reply where no
check reads it (docs/PERCEPTION.md §54). Those holes are found by the inner
boundaries this section asks for, and, where a mouth runs over several faces,
by the walls that close round. The selector still wants a full circle.

## 7. Small things

- **`repeat()` takes points, not shapes.** Placing two *different* shapes at a
  list of positions falls back to `union(...list.map(...))`.
- **A tool that ends exactly on a face is a trap — partly FIXED.**
  `holeFor(thread, depth, { through })` does the overshoot itself, at both ends
  when the hole goes through. Round holes for named fasteners only; a slot or a
  pocket still oversizes by hand.
- **A hole helper on the bottom face only scraped it — REFUSED since 2027-01-02.**
  `holeFor()`, `countersink()` and `threadedHole()` cut downwards from z = 0, so a
  screw from below needs `.rotate("x", 180)` first. Without it the cutter lies
  outside the part but for its 0.5 mm overshoot, and `holes` reported "M6
  countersink, count 1, measured 13.44" for a mark 0.5 mm deep. The cut now
  refuses that, naming the hole, where it is and the call with its turn in place;
  docs/DEV_GOTCHAS.md, "A hole cutter that runs out of the part still cuts", says
  what has to be measured first. GPT-6 Luna, 16 plates a side with both hosts run
  at once: the flat head from below right in 1 before and 7 after, plates with a
  scrape 9 and none. It does not always recover. Refused in 37 trials of 96, it
  built a plate afterwards in 23 and stopped in 14. Haiku 5.5 turned its cutters
  over unasked and met the refusal once in 64
  (`eval/field/sink-the-metric-flat-heads.md`). Left alone, because nothing
  measured says which was meant: a cutter over an edge or into a slope.
- **`counterbore()` returns numbers, and stays so.** It looked like the odd one
  beside `countersink()`, which returns a cutter, after Luna cut the recess of a
  1/4" socket head right in 3 plates of 16. Measured on metric screws, M6 from
  below and M4 from above, each part rebuilt and its recesses read by rays:
  Haiku 8 of 8, Luna 10 of 16, with a recess left out in two
  (`eval/field/sink-the-metric-socket-heads.md`). The numbers cost Luna three
  plates: a doubled radius in two, a cylinder centred on the face in two. A
  cutter would cost it more: from below, where the cylinder needs no turning,
  Luna has 10 of 16 right with `counterbore()` and 0 of 8 with `countersink()`.
  Why the inch plate lost more is not settled; its last lines ask for three
  other sizes.
- **`.cut()`, `union` and `intersect` take any object as their options — OPEN.**
  `plate.cut(counterbore("M6"))` and `plate.cut(hole, { bland: 1 })` build, and
  the object is ignored: the first is the plate untouched. Only `{ blend }`
  means anything there. No trial here ended that way; one on the inch plate came
  close.
- **`grid()` returns `[x, y]`, but placements are `[x, y, z]`.** Lifting a
  pattern onto another plane is `.map(([x, z]) => [x, 0, z + h])`.
- **A DSL export was a reserved word inside a script — FIXED 2026-11-09.** A
  part now runs inside a block of its own, so `const clearance = 0.6` shadows
  the table; reading parcad's `clearance` above that line is a ReferenceError
  the runners explain. What follows is how it was. Scripts ran as
  `new Function(...names, source)`, so `const hole = cylinder(3, 40)` collides
  with an export called `hole` and the script fails to parse. Adding `hole()` and
  `tapDrill()` broke four scripts in this repo at once, which is how the hazard
  was found: the cutter helper is called `holeFor` for that reason, and
  `hex-standoff.js` and `clevis.js` take their drill sizes from the table rather
  than shadowing it. The cost lands on parts already saved in someone's project
  folder, not only on the ones here. **Fix:** the places that compile a script
  (`tools/run.ts`, `app/src/engine.ts`, `crates/parcad-host/src/script.rs`) should
  catch the redeclaration and name the builtin that was shadowed. "`hole` is a
  parcad builtin — rename your local" is a one-line fix for the reader; "Cannot
  declare a const variable twice" is not.

  **Second instance, 2026-09-18.** The coin-holder session
  (docs/COIN_HOLDER_REVIEW.md, L1) wrote `const clearance = 0.6` on its first
  build, eleven calls after reading the rule in read_docs `dsl`, and got
  QuickJS's "invalid redefinition of parameter name", which names nothing; it
  went to read_docs about an unrelated function and resent the part. The fix
  above was specified here and never built. **Built, the same day:**
  `__parcadShadowedBuiltin` in `dsl.ts` proves which name collided by
  recompiling without each declared builtin (never a regex guess), and all
  three compilers say "`clearance` is one of the N names parcad puts in every
  script, so it cannot be declared again; rename it". Measured by
  `eval/field/which-name-is-taken.md`.

  **The rule now shapes new features.** The part's own checks
  (docs/COIN_HOLDER_REVIEW.md, B2) wanted `assert`, `check` or `clear` as a
  global, and every one would have broken saved parts (`clearance` was
  already taken by the fastener table). So they added no global at all: a
  script already returns an object of named bodies, and one key of it,
  `checks`, is data rather than a body. The only thing lost is a body named
  `checks`, refused in one sentence. `note()` did become an export, because a
  reporting call has to be one; the name was chosen for being one no part in
  `examples/` or the corpus had used as a local.

## 8. One Fusion feature costs a third of a part, because the language has no tool

`examples/fusion360/retainer-v1.js`, the strongest evidence here because both
sides can be counted. In Fusion the bayonet slot is three ordinary steps: sketch
a slot, extrude-cut it, chamfer the mouth. Here it is 49 of the file's 146 lines
— 36 for the slot and 13 for its lead-in chamfers, against 36 for the plate,
disc, blend, bore, thread and rim chamfer together (39 more are measured
constants, 22 the header). And the scaffolding leaks into the constants:
`TURN_CX`, `TURN_CY`, `POCKET_X_END` and `INNER_R` are not dimensions of the
part, they exist to decompose a shape by hand.

**A slot is a swept centreline, not an outline.** The sketch dimensions it the
way a machinist would — width 10.20, turn radius R12.00, and where the centreline
runs: a cutter of a given diameter following a path, whose round end is the
cutter's own end and whose corner radii are what a constant offset leaves. The
proof is in the file's own constants, `TURN_R = 12` and `INNER_R = 1.8`, carried
as two independent numbers when `12 − 1.8 = 10.2 = SLOT_W`. They were never two
dimensions: they are one centreline bend radius of 6.9 with the tool's half-width
added outside and subtracted inside, and the relationship was lost on the way in
because the language could not say "one bend radius".
`pipe(points, diameter, { bend })` is this idea one dimension up, exact for the
same reason: a straight run offset by a constant is straight, a circular bend
offset by a constant is circular.

**A finish is a later op, not part of the cutter.** The lead-ins are 45° reliefs
at the slot mouth, chamfered *after* the cut in Fusion; here they are triangular
prisms unioned into the cutter, so they must exist *before* it. The cause is §2
and §3 — the selector grammar reaches document extrema, so there is no term for
"the two vertical edges at the slot mouth" that does not also name the rest, and
that is why the corner radii are baked into cutters too.

The mechanisms that would make a part like this fast to write, ordered by how much
of the retainer each removes — not a plan, a list to pick from knowingly:

- **Say the tool, not the shape.** An end mill of diameter *D* along a path gives
  round ends, both corner radii and the bend relationship for free; ~36 lines
  here, and every future keyway, pocket lane and bayonet. `holeFor` is the
  precedent.
- **Let a dimension stay one dimension** — the 12/1.8 split. Structural, not
  authoring discipline: JS can compute `INNER_R = TURN_R - SLOT_W`, but nothing
  makes the author do it, and the recreation did not.
- **Name a feature, then refer to what it made.** `tag()` names a node; nothing
  names the edges or faces that node *created*. The general form of §2, §3 and
  the lead-ins.
- **Ops in the order you would perform them** — cut, then finish; currently
  forced by what can be selected instead.
- **Place against geometry, not coordinates.** Every position in the retainer is
  arithmetic: `.at(R_DISC, PLATE_L, H_DISC / 2)`.
- **A shop vocabulary, not a kernel one** — `slot`, `pocket`, `boss`, `rib`,
  `counterbore`, `keyway`, each one thing a machinist says.
- **A plane to work on — LANDED.** An outline was drawn flat, extruded
  up z and turned into place, two rotations for a part that lies along x. Now
  `extrude(outline, 90, { on: "YZ" })` draws it where it stands: `"XZ"`, `"YZ"`, or a
  frame for a slope or a part's face. Why it is spelled that way, and what it did
  for models: [PERCEPTION.md](PERCEPTION.md) §53. `ngon`, `surfaceExtrude`, `text` and
  `svgPath` take the same `on`, and one file reads it: `app/src/dsl/drawing-plane.ts`.

Not asked for: a constraint solver — see OP_ROADMAP, "What is deliberately not on
this list". The gap is not that dimensions cannot be related, it is that the
*operations* are kernel-shaped rather than shop-shaped, so the author translates
before they can start relating them.

## 9. What a laptop holder cost (2026-09-12)

A VESA-mounted V tray for a 16" MacBook Pro, built by a model over the CLI in
one session: a disc hub with the 75 and 100 patterns, two tapered arms, an
L-shaped lip at each front corner carved by cutting the laptop's own shape out
of a block, split at the centreline for a 256 mm bed. It builds, measured. The
part is `v-holder.parcad` in the project folder of the machine it was made on.
What it cost, worst first, each one reproduced on a small shape before being
recorded here:

- **Selecting edges is the structural problem.** Every failed evaluation but one
  was a selector reaching more than the intent named, and the language has no
  way to name less than the whole solid after a boolean. Argued in
  [SELECTORS.md](SELECTORS.md) rather than here; the short form is that queries
  need a scope, edges need to know their dihedral angle, and errors need to name
  the edge. All three landed the same day: `dihedral`, `parallel`,
  `longerThan`, smooth edges skipped by treatments, failures listing their
  edges, and then `on` and `between` over faces that keep their tag through
  booleans, treatments and rigid motions, with `at` measured within the
  feature. What remains is in [SELECTORS.md](SELECTORS.md) §3.
- **`.offset()` of a filleted body was unusable by any later boolean — FIXED.**
  The natural way to wrap a real object is to grow it by the clearance and cut
  it out: `holder.cut(laptop.offset(1))`. With a fillet anywhere on the body
  the cut, and a union, returned "the result has no faces", which blamed the
  boolean. The offset alone measured right, so the bounding-box post-condition
  could not see it: the thick-solid builder returns the grown body inside out.
  The lowering now closes the grown body into a solid and turns it outward
  (`facing_outward`, docs/VALIDITY_CHECKS.md); `eval/cases/offset-filleted-cutter` holds
  the pocket against its closed form. docs/DEV_GOTCHAS.md,
  "`offset_surface` lies".
- **A cut that removed nothing was silent — FIXED.** Four VESA 100 holes fell
  outside a Ø120 hub and vanished; the face count said so one evaluation later.
  A subtract that makes no edge and takes no face now refuses, naming both
  extents (`refuse-missed-cut`).
- **An empty intersection was an error, not a zero — FIXED, twice.** The
  refusal now says 0 mm³ with both extents (`refuse-empty-intersection`), and
  the question it stood in for has its own tool: `check_fit` (MCP), `--fit`
  (CLI) lays a reference body against the part on the exact solids and reports
  `clear`, `touching` or `interfering`, the shared volume, and the clearance
  with the two points it is measured between. The V holder at rest: touching;
  lifted 0.5 mm: clear by 0.500; sunk 1 mm: 27 653 mm³ shared, which is the
  floor area the report already gave, times one. A second solid that is
  measured against and never joined is exactly what this is.
- **`sweep` refused every bent sheet — FIXED.** A 200 × 3 strip could not bend
  at 6 mm because `Op::sweep_spine` measured the profile's reach as the hypot
  of every point, 100 mm. On a planar path the profile keeps one axis in the
  plane, so only its extent toward the inside of the bend is in the way: the
  check now measures that, in the backend's own frame, and falls back to the
  full reach off-plane. `bent-sheet` measures the strip against Pappus to
  4 mm³ in 141 000.
- **Every position is arithmetic about geometry that already exists.** The
  chevron's point is placed by iterating where two arm centrelines must meet
  for their inner edges to cross at a chosen spot; the cups are placed from a
  unit vector, its normal, a point on the arm's outer edge and where that edge
  crosses the laptop's side. About 25 lines of the script derive points that
  are already on some shape, and two of the session's four authoring mistakes
  were in those lines. Wanted: points and lines *from* entities — a corner of
  the laptop, an edge of the arm as a line, `pointAt`, `meet`, `offset` — and
  placement relative to one; `hull(points)` for a convex outline. The
  shape-side half of what Fusion does with a sketch on a face, which the
  reference corpus used in 15 of 21 designs. §8's "place against geometry, not
  coordinates", with the cost measured.

  **Landed, the arithmetic half:** `line2d(from, to)` with `pointAt`,
  `offset`, `meet`, `yAt`/`xAt`, and `hull(points)` for a convex outline that
  `extrude` accepts by construction. The V holder's fan is now five named
  points read off two lines, and measures the same 302 406 mm³. **Not landed,
  and not landable as the language stands:** a line taken *from a built
  edge*. A script runs before the kernel does, so nothing in it can ask where
  an edge ended up; `list_entities` and `check_fit` are the measured route,
  one evaluation later. A sketch on a face would need the graph itself to
  carry construction geometry, which is OP_ROADMAP's "construction plane" row.
- **Real objects are guesses — OPEN, and moved out of the language.** The
  laptop's plan corner radius and bottom edge radius were assumed at 12 and
  5 mm in a script. A `DEVICES` table of four MacBooks and `device(name,
  { clearance })` sat in `dsl.ts` for a while and were removed on 2026-10-13:
  objects a part holds are an extension, not the core language, and belong
  in the parts library (docs/NEXT.md, "A measured parts library"), as saved parts imported with
  `importPart` (§0). Until that library exists a part draws the object itself
  and says where its numbers came from. `vesaPattern(size)` stays: it is a published standard.
- **Two printable halves need a flag and two evaluations — FIXED**, from the
  cheap end of the multi-body row of §0: `return { left, right: left.mirror("x") }`
  is one evaluation, measured per half and between them.
  `eval/cases/split-halves.json` holds exactly that shape — a bored block split
  with a 0.5 mm kerf — to the closed form of each half and to the kerf as the
  measured clearance.

Not the tool's fault, and worth keeping: the hub was drawn too small for the
100 pattern, and the report's "stands on … 1 patch" line plus the face count
caught it without a picture. Both drafts were checked at both ends of the
bounding box before delivery.

## What is genuinely good

Worth recording so nobody "fixes" it:

- **Shapes as values.** `heat-sink.js` places one fin nine times and the graph
  holds one node. Nothing had to be said to make that happen.
- **`.expect({ count })` earns its keep immediately.** Seven of the twelve parts
  had a selector matching a different number of edges than intended, and every
  one failed at the selector with a readable message rather than producing a
  quietly wrong solid.
- **Failures name the fix.** "expected 5 edge(s), but matched 4" plus the full
  query is enough to act on without opening a viewport.
- **Centred primitives placed by `.at()`** made the "bury the boss in the base"
  workarounds trivial.
