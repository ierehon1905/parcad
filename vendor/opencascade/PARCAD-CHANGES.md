# Changes from upstream opencascade 0.2.0

Kept as small as possible so the diff stays readable and can go upstream. Every
addition but one is a thin wrapper over a call `opencascade-sys` already binds.
The exception is `check_validity`, which needed a new C++ shim and so a fork of
the sys crate too — see `vendor/opencascade-sys/PARCAD-CHANGES.md`.

## Why fork at all

`Shape` holds its `TopoDS_Shape` in a `pub(crate)` field and offers no way in or
out. Everything below could otherwise have lived in our own crate.

## Added

- `Shape::transformed(&gp_Trsf)` — the general escape hatch, via
  `BRepBuilderAPI_Transform`.
- `Shape::rotated(origin, axis, radians)` — right-handed, about an arbitrary
  line.
- `Shape::scaled_uniform(origin, factor)` — `gp_Trsf::SetScale` is uniform only.
  Non-uniform scaling needs `gp_GTrsf` and `BRepBuilderAPI_GTransform`, which
  the sys crate does not bind, so it is absent rather than approximated.
- `Shape::translated(by)` — unlike `set_global_translation`, which *replaces* a
  shape's location and so cannot be nested, this composes.
- `AdHocShape::make_sphere(center, radius)` — `BRepPrimAPI_MakeSphere` was bound
  and unwrapped.
- `Shape::single_solid()` — unwrap a compound holding exactly one solid.
  `BRepFilletAPI_MakeFillet` returns one of these, and the difference is
  invisible until a boolean against it quietly produces nothing.
- `Shape::internal_void_count()` — how many sealed internal voids the shape's
  solids enclose: shells beyond each solid's outer boundary, counted per solid
  so disjoint bodies are not mistaken for cavities. Two `TopExp_Explorer`
  walks, both already bound. Exists because a subtractive cut whose tool never
  breaks a face returns a watertight, plausible, unmanufacturable solid — a
  block with its tool's shape entombed — and the extra shell is the one fact
  that distinguishes it from a blind pocket without inventing a thickness
  threshold.
- `impl Clone for Shape` — several operations take `self` by value while the
  caller still needs the original. Cheap: `TopoDS_Shape` is a handle onto a
  refcounted `TShape`.
- `Shape::check_validity(exact)` — `BRepCheck_Analyzer`, asking OpenCASCADE
  whether a shape it built is actually valid. This is a different question from
  the `IsDone()` an operation reports about itself, and the two disagree: a
  `union { blend: 2 }` over a curved seam returns `IsDone() == true` and a solid
  OpenCASCADE simultaneously reports as carrying two `UnorientableShape` faces.
  See docs/GOTCHAS.md.
- Boolean operation history — `BooleanShape` now exposes the kernel's modified
  and deleted relations for exact input edges, alongside its created section
  edges. This is the primitive needed for ParcAD to compose stable feature
  provenance; it is not a source-level edge-index API.

- `Shape::topology_report()` and `Shape::write_brep(path)` — the diagnostic
  pair over the new wrapper bindings: a full face/wire/edge/vertex dump, and a
  native BREP export that preserves the exact topology STEP normalises away.
  Both exist for diagnosing kernel output the checks above have refused.

- `Shape::clean()` now sets the unifier's merge tolerances to 1e-4 mm and
  1e-4 rad instead of the defaults (1e-7 mm, 1e-12 rad), which only ever
  merge exactly coincident geometry. A fillet corner rebuilt through
  approximation places its vertices only to the vertex tolerance, so two
  collinear pieces of one line come back a few 1e-7 apart and stayed split.
  Measured across the whole eval corpus: the only shape that changes is the
  tangent-blend retainer stock, which loses exactly the two spurious junctions
  the tangent-pinch fix leaves on the grazing generators. Until patch 0040 a
  pass before it dropped the unused half of a stale seam, which the unifier
  could not join to its neighbour; it can now, and the pass is gone.

- `Solid::loft_sections(wires, ruled)` — `loft` with the walls' shape made
  explicit. The bare `BRepOffsetAPI_ThruSections` ctor defaults to a smooth
  surface fitted through the sections; `ruled` walls run straight between
  consecutive pairs, which is the form whose extent the sections themselves
  bound. Needed a two-argument sys ctor, see the sys crate's changes.
  `CheckCompatibility` is off: the caller's vertex ordering is the pairing,
  taken literally. With it on, OCCT re-origins the wires to minimise twist,
  which silently rebuilt a loft between a square and its 90°-rotated copy as
  a straight prism — a twisted bar the sections spelled out, discarded
  without a word. The caller owes aligned orderings and equal vertex counts
  (parcad validates both before calling).
- `Shape::sweep_profile_along(profile, spine)` — `BRepOffsetAPI_MakePipe`,
  sweeping a profile face along a spine wire. New sys binding, same pattern as
  the other `construct_unique` ctors.
- `Shape::geometry_json()` — measured geometry of a shape as JSON, over the
  sys crate's new `Shape_geometry_json`. Exists so parcad can read a STEP
  export from another CAD system back into authorable numbers: solids with
  exact mass properties, faces with their surface data down to B-spline pole
  grids, wires as ordered edge loops.

- `Shape::faces_json()` — what each face of the shape *is*, over the sys
  crate's new `Shape_faces_json`: kind, exact area, centroid, placement
  direction and radius, and the faces it shares an edge with. The compact
  companion to `geometry_json`, for describing a part rather than recreating
  one. It exists because the full report is written on every rebuild otherwise
  and costs three times the time and four to six times the bytes to serialise
  boundary wires and B-spline pole grids the caller then discards; the
  measurements are in the wrapper's own comment.

- `ParcadEdgeTreatment::build()` (include/history.hxx) catches
  `Standard_Failure` instead of letting the raise escape the bridge and
  terminate the process, and the new `failure()` accessor returns what was
  raised — exception type and message, the kernel's own words. OCCT signals an
  unbuildable fillet this way routinely (`StdFail_NotDone` from the result
  accessor, `Standard_Failure("There are no suitable edges…")` from ChFi3d),
  so an uncaught raise turned an ordinary refusal into a dead worker.
  `treat_edges_with_history` reads that outcome, which changes
  `fillet_edges_with_history` / `chamfer_edges_with_history` to
  `Result<Vec<Shape>, String>`; previously they ignored `build()`'s bool and
  aborted in `result()`.

- `Shape::filleted_edges` / `Shape::chamfered_edges` — the fallible,
  non-mutating forms: build the treatment against `&self` and return the new
  shape, or the reason OpenCASCADE raised. Non-mutating on purpose, so a
  caller's failure path can probe several radii against one input while
  composing a refusal that names a radius measured to work.

- `Mesh::faces` — a `FaceRun { face, start, count }` per face, in triangles,
  saying where each face's triangles landed in `indices`. The mesher already
  walks the shape face by face and concatenates the per-face triangulations; the
  boundary between them was simply dropped on the floor. Recording it costs one
  push per face and is the only thing that lets a triangle be traced back to the
  `TopoDS_Face` it came from — without it a viewer can say "you are pointing at
  the solid" and nothing more precise.

  `face` is the index in the shape's own face traversal, counted across the
  `continue` that skips a face with no triangulation. That distinction is the
  whole reason the field exists: the runs are otherwise in emission order, which
  is shorter than the face count on exactly those shapes, and a caller using a
  run's position would name every face after the gap as its neighbour — wrong,
  but still adding up to a plausible total.

- `Shape::write_stl(path, deflection)` takes the tessellation tolerance
  instead of hard-coding 0.001 mm. `BRepMesh_IncrementalMesh` re-meshes any
  face whose existing triangulation is coarser than asked, so the old value
  threw away the 0.01 mm mesh the caller had just built and rebuilt every
  face ten times finer: on a plate with eighteen filleted bosses that was
  1.1 s a boss, against 30 ms to mesh them, and the whole file was still only
  going to a slicer. Passing the mesher's own tolerance writes the shape as it
  stands. `Solid::write_stl` and the `adhoc` demo keep their literal.

- `Mesher::mesh()` negates the normals of a face whose orientation is not
  `Forward`. The mesher already flipped such a face's triangle winding, and
  `BRepLib_ToolTriangulatedShape::ComputeNormals` gives the surface's own
  normals, which for a reversed face point into the material. Measured on a
  plain box rendered from below through parcad's one-sided shading: the
  underside came out at 12/255 before and 133/255 after, the same as its top.
  The face's `TopLoc_Location` is still not applied to the normals (the
  vertices do get it); no shape parcad builds has been seen to carry one.

## Changed

- `include/history.hxx` no longer names `TopTools_ListOfShape` or
  `Standard_True`, both deprecated in OCCT 8.0 — it includes
  `NCollection_List.hxx` and spells the type `NCollection_List<TopoDS_Shape>`,
  which is what that alias' own header names as the replacement. Three
  `-Wdeprecated-declarations` and one `-W#pragma-messages` per build. The
  matching change on the other side of the bridge is in
  `vendor/opencascade-sys/PARCAD-CHANGES.md`. `join_continuity` likewise
  spells `TopTools_IndexedDataMapOfShapeListOfShape` and `TopTools_MapOfShape`
  as their `NCollection` templates: their headers exist only as deprecated
  aliases, which the WebAssembly install (`web/build-kernel.sh`) does not carry.
- `ParcadBoolean` builds its boolean once, in parallel. It used the
  `BRepAlgoAPI_Fuse(S1, S2)` / `BRepAlgoAPI_Cut(S1, S2)` constructors, which
  call `Build()` themselves, and then called `Build()` again — every fuse and
  cut ran twice (`SetToFillHistory(true)` between them was already the
  default). It now default-constructs, `SetArguments` / `SetTools`, and sets
  `SetRunParallel(true)`: OCCT's global parallel mode is off, so the
  face/face and curve-on-surface loops ran on one core. Measured on a
  530-node sculpture of overlapping spheres, cones and pipes (M4 Max): build
  13.3 s → 3.2 s, with volume, area, topology and the exported STL
  byte-identical; the `parcad-eval` corpus is 110/110 unchanged.
- `BooleanShape::cut_all(base, tools)` / `fuse_all(base, tools)` — one
  boolean against several tools, through `parcad_boolean_with_history`,
  `ParcadBoolean::add_tool` and `ParcadBoolean::build`; the two-shape
  constructors are now that sequence with one tool. OCCT treats the tools as
  a group (the cut removes their union; they may overlap), so the result and
  its history no longer depend on the order the tools were applied in —
  parcad judged a cut's sealed voids after each tool, and refused a cavity
  that a later tool in the same cut opened. Not used for a common: a
  multi-tool `BRepAlgoAPI_Common` intersects with the tools' union, which is
  not an n-way intersection.
- `BooleanShape::common(base, tool)` — a two-shape `BRepAlgoAPI_Common` kept
  as a `ParcadBoolean`, so an intersection answers what each input face and
  edge became the way a cut and a fuse do (`parcad_common_with_history`).
  `ParcadBoolean` now holds its algorithm as one
  `BRepAlgoAPI_BooleanOperation` instead of a cut and a fuse of which one was
  null. parcad's intersection went through `AdHocShape::intersect`, which
  returns the shape alone: every name under an intersection ended at it, and
  so did which node made each face.
- `Shape::internal_void_bounds()` — the tight box of each cavity shell, the
  outer shell being the one with the largest box. `internal_void_count`'s
  walk, with `bounds_optimal` per shell; lets a refusal say where a void is.

## Not added

- `BRepOffsetAPI_MakeOffsetShape`, for a general outward offset. Missing from
  `opencascade-sys` too, so it needs a new cxx binding and a C++ shim — a larger
  job than this fork.


## `Shape::signed_volume`

`BRepGProp::VolumeProperties` was already bound and unused by the crate; this
exposes its mass with the sign OCCT gives it, which is negative for a solid
whose faces point inward. parcad's offset lowering uses it to catch the
inside-out result `MakeThickSolid` returns for a filleted body — the shape a
later boolean reads as everything except the part.

## `Shape::volume_properties`

`signed_volume` with the centre of mass the same `BRepGProp` call already
computes and discarded. parcad reports a part's volume, area and centroid from
the B-rep with it and `surface_properties`, where it used to read them off the
tessellation, a chord's sag short of the solid. `surface_properties` now
integrates adaptively, to 1e-5, through `BRepGProp_SurfaceProperties_eps`.

## `Shape::has_derived_surfaces`

`Shape_has_derived_surfaces`: whether the integrals above can be trusted on
this shape. See opencascade-sys's PARCAD-CHANGES.md.

## `Shape::is_analytic`

`Shape_is_analytic`: whether every face is a plane, cylinder, cone, sphere or
torus. See opencascade-sys's PARCAD-CHANGES.md.

## `Shape::surface_properties`

`BRepGProp::SurfaceProperties` with its centre of mass, over a whole shape
rather than one face. The crate already bound it for `Face::center_of_mass`
and threw the mass away. parcad measures the contact between two touching
bodies with it: the common of their two skins is a compound of loose faces,
and the area has to be exact on a curved seat rather than a tessellation's.

## Removed: `Shape::oriented_outward`

It was `BRepLib::OrientClosedSolid` on the single solid a shape is, the pair
of `signed_volume`: measure, then fix. `OrientClosedSolid` decides by
classifying one point at infinity along one ray, and it reversed a correct
pleated shell; nothing calls it any more. Turning a solid now goes through
`orientation_faults` and `turned_outward` (below), which measure every shell.

## `Edge::is_reversed`

The edge's `TopAbs_Orientation`, through the already-bound shape accessor. An
edge explored from a face carries the composed orientation, so this is the
wire's direction of travel on that face, and with the face's outward normal it
gives the side the face lies on. parcad reads the dihedral angle of every
edge from it: convex, concave, or tangent-continuous.

## `Edge::middle`, `Edge::approximation_within`

`middle` is the point halfway along the edge's parameter range and the exact
first derivative there, `BRepAdaptor_Curve::D1` through a new shim (see
`vendor/opencascade-sys/PARCAD-CHANGES.md`). With `is_reversed` and the face's
normal it says which side of that point the face lies on; parcad probes just
past each boundary edge of a ceiling there, once per edge.

`approximation_within(deflection)` is `approximation_segments` with the
chord's deflection chosen by the caller instead of fixed at 0.1 mm;
`approximation_segments` is now that call with 0.1.

## `Face::outer_wire`, `Wire::edges`

`outer_wire` wraps the already-bound `BRepTools::OuterWire`, which `Wire`'s own
fillet and chamfer used privately; `Wire::edges` is `Face::edges` over a wire.
parcad asks whether a ceiling's middle lies inside its outline with its holes
filled: a screw hole in the middle of a bridge is still a bridge.

## Face history: `BooleanShape::modified_face`, `is_deleted_face`, `Treatment`

The boolean history already answered what an *edge* became; `Modified` and
`IsDeleted` are shape-generic in OCCT, so the same question is now asked of
faces. `ParcadEdgeTreatment` gains the same two calls, and
`fillet_edges_with_history` / `chamfer_edges_with_history` return a
`Treatment` that keeps the builder alive: what each treated edge generated,
and what any input face or edge became. `Face: Clone` and `Edge::from_shape`
are the small pieces that let parcad carry named faces through a transform.
This is what lets a tag mean "these faces" after every later operation.

## `Identity`: a face or edge as a set member

`Face::identity()` / `Edge::identity()` return an `Identity<'_>` that is `Eq`
by `TopoDS_Shape::IsSame` and `Hash` by `std::hash<TopoDS_Shape>` (the sys
crate's new `IsSame` and `Shape_identity_hash`), so a `HashSet` can hold
sub-shapes by what OCCT's own maps key on: the same `TShape` at the same
location, whatever the orientation. Written for parcad's lineage, which is
handed the same result face by two histories at once — a boolean's `Modified`
returns both pieces of a face it split on the same domain, and the unify pass
then merges the pieces back into one face — and listed it twice, then four
times, then 2^k times after k booleans.

## `Shape::into_unified` and `Unification`

`clean()` — the same-domain unify pass after every boolean — now has a form
that keeps `ShapeUpgrade_UnifySameDomain::History()`: which face or edge of
the input a merged face or edge came from, through `BRepTools_History`. The
boolean's own history stops at the boolean, and the coplanar faces the unify
pass merges are new to it; this is the missing half that lets a name on a face
survive a union whose faces it shares.

`into_unified(made_from)` takes what the boolean was given, base and tools,
which `BooleanShape::inputs` keeps. See "A join costs what it touches" below.

## `Shape::classify_point`, `distance_to_point`, `ray_caster`, `bounds_optimal`

The perception primitives, over the sys crate's new bindings of the same
names: which side of the boundary a point is on (`BRepClass3d`), how far it is
from the boundary and where (`BRepExtrema_DistShapeShape` against a vertex),
every place a line meets the boundary with the direction it crosses the
material (`BRepIntCurveSurface_Inter`, loaded once as a `RayCaster` and fired
many times), and a tag's exact extent (`BRepBndLib::AddOptimal`). These are
what parcad's probes, wall-thickness sweep and tag extents run on now that the
exact kernel is the only one; they used to read a distance field.

`Shape::classify_points` classifies many points against one loaded solid: in
runs on separate threads when there are sixteen or more, kept only if the sys
crate reports that no run's answers rested on the points before them, and
otherwise in one run. `Shape::solid_probe` returns a `SolidProbe`, the solid
kept loaded for calls made one at a time.

## `BooleanShape::alerts`

`ParcadBoolean::alerts()` (include/history.hxx) returns `DumpErrors` and
`DumpWarnings` of the boolean just built. `Build()` returns a shape whether
or not the kernel raised them, and a fuse that leaves edges unused while
building faces has dropped material without saying so anywhere else.

## `Shape::bounds_bracket`

The sys crate's `Shape_bounds_bracket`: a box that encloses the shape and the
box of its triangulation's nodes (`None` unless every face is meshed), either
side of `bounds_optimal` and far cheaper than it.

## `Shape::nearest_boundary`

A `NearestBoundary` over the sys crate's class of the same name:
`nearest_within(point, within)` for the boundary point nearest a point, if one
is nearer than `within`, and the face it is on; `project(face, point)` for the
exact point and outward unit normal of one face near a point on it. What
parcad's inscribed-ball wall thickness runs on: each face's and edge's
projector is built once rather than once per question.

## `Shape::least_distance_to`

`BRepExtrema_DistShapeShape` through the sys crate's new binding: the least
distance between two shapes and the points it joins. The clearance half of
parcad's fit check. A shape wholly inside another is zero apart only where the
holder's own type is `TopAbs_SOLID`; a compound of one solid gets the gap
between the skins, which the doc comment now says and parcad's missed-cut check
no longer relies on.

## `parcad_tidy_faces`, after every unify

`include/unify.hxx` rewrites two face representations BRepMesh cannot
triangulate, after `ShapeUpgrade_UnifySameDomain` in both `clean()` and
`into_unified()` (whose history now merges the rewrite's, so a name follows
the rebuilt face and a dropped edge reads as deleted). Geometry is untouched;
both are what a union of an operand with a rotated copy of itself leaves:

- INTERNAL / EXTERNAL edges in a face are dropped. A sphere unioned with
  itself turned about X keeps the copy's seam on the one result face as an
  internal wire, and BRepMesh meshed only the region that wire cuts off: a
  closed 727.70 mm³ fragment of an exact 4188.79 mm³ solid.
  `AllowInternalEdges(false)` does not remove them; it only stops the unifier
  making new ones.
- A face with no wires at all is rebuilt with its surface's natural bounds.
  The unifier welds two halves of a torus into exactly that, which BRepCheck
  accepts and BRepMesh skips.

Across the eval corpus the only shape that changed is `tangent-blend`, which
loses two internal imprint lines on its side walls (50 edges to 48; volume
unchanged). See docs/GOTCHAS.md, "A correct solid can mesh as a closed
fragment of itself".

## `Shape::scaled_axes`

A different scale factor on each axis, through the sys crate's new
`Shape_scaled_axes` (`BRepBuilderAPI_GTransform`). `None` when the builder
fails. What lets parcad's `scale(x, y, z)` build an ellipsoid in the exact
kernel instead of refusing it.

`Shape::signed_volume` integrates adaptively to a 1e-7 relative error rather
than with `BRepGProp`'s fixed-order default, which misreads B-spline faces —
the scaled shapes above among them.

## `sweep`: `Helix`, `Shape::sweep_shell`, `SweepFrame`

A second cxx bridge beside `history.rs` — `src/sweep.rs` and
`include/sweep.hxx`, compiled by `build.rs` — so the whole addition is two new
files and one line in each of `build.rs` and `lib.rs`. Nothing in
`opencascade-sys` changed; every OCCT class it uses is reached from the C++
side only, and the toolkits (`TKOffset`, `TKGeomAlgo`, `TKTopAlgo`) were
already linked.

- `Helix::spine` — a helix about +Z as a one-edge wire: a `Geom2d_Line` on a
  `Geom_CylindricalSurface` (or a `Geom_ConicalSurface`, when the end radius
  differs), made into an edge and given a 3D curve by
  `BRepLib::BuildCurve3d(edge, 1e-7, GeomAbs_C2, 14, 1000)`.
- `Helix::deviation` — the largest distance, over evenly spaced parameters,
  between that fitted 3D curve and the analytic helix at the same parameter.
  The curve is an approximation; this is how far, measured, so the caller can
  refuse instead of assuming.
- `HelixByTurn::spine` — a cylindrical helix of a whole number of turns as a
  wire of one edge per turn, each a `Geom2d_Line` segment on the same
  `Geom_CylindricalSurface` with its own `BuildCurve3d` fit: FreeCAD's
  `makeLongHelix` construction. Every ISO coarse thread swept along it reads
  its closed form within 1e-5, where the one-edge spine reads up to 3e-5.
  `HelixByTurn::deviation` measures it against the analytic helix turn by turn.
- `Shape::sweep_shell(profile, spine, frame, scale_end)` —
  `BRepOffsetAPI_MakePipeShell` with a corrected-Frenet, Frenet or fixed-+Z
  binormal trihedron, `Add` or (when `scale_end != 1`) `SetLaw` with a
  `Law_Linear` from 1 to `scale_end` over [0, 1], then `Build` and
  `MakeSolid`. `Standard_Failure` is caught at the C++ boundary and returned
  as the `Err` string rather than terminating the process.

The law's parameter is worth knowing: `BRepFill_Sweep` maps it across spine
edges by curvilinear length at the edge boundaries but linearly in each edge's
own curve parameter inside one, which is length on a line or an arc and turn
angle on the helix edge above.

## `curve`: `Edge::bspline`, `Shape::loft_through`, `LoftProfile`

A third bridge, `src/curve.rs` over `include/curve.hxx`, added for sections
made of arcs and splines.

- `Edge::bspline(poles, knots, mults, degree)` — a non-rational, non-periodic
  `Geom_BSplineCurve` from explicit poles, distinct knots and multiplicities,
  made into an edge. The upstream `Edge::spline` is an empty stub; this takes
  poles rather than through-points on purpose, because parcad resolves every
  spline, Bézier and B-spline section entry to its poles before the kernel
  runs (see `crates/parcad-core/src/section.rs`).
- `Shape::loft_through(sections, ruled)` — `BRepOffsetAPI_ThruSections` into a
  solid with `CheckCompatibility(false)`, like `Solid::loft_sections`, where a
  section is `LoftProfile::Wire` or `LoftProfile::Point` (`AddVertex`, first
  or last only). Returns a `Shape` and an `Err` string on a builder failure or
  a caught `Standard_Failure` instead of casting an unbuilt result.
- `Edge::fit(points, tolerance, closed)` — a cubic C2 B-spline least-squares
  fitted through the points on uniform knots, doubling the number of spans
  from 4 until the curve *measures* within `tolerance` of every point (each
  point's distance to the curve, not the fitter's parametric criterion), or
  refusing when that would take a pole per point — interpolation, which is
  the overshoot a fit exists to avoid. Driven through `AppDef_BSplineCompute`
  the way `GeomAPI_PointsToBSpline` drives it (chord-length parameters
  normalised to [0, 1], no parameter correction, plain least squares) but
  with what that class hides: `SetKnots`, and `SetConstraints` — an open fit
  passes through its first and last point exactly, so a wire closes on the
  corners to the bit; a closed fit is the loop back to its first point with
  one tangent imposed at both ends (`AppParCurves_TangencyPoint`, the chord
  through the point's two neighbours at the parameterisation's own speed),
  so the seam is C1 by construction. The `FitReport` beside the edge carries
  the deviation measured on the curve returned, the pole count, and the
  curve sampled eight times per span for the caller's own checks. Two
  measurements chose the knots: `GeomAPI_PointsToBSpline`'s adaptive knots
  fit a rough section in 111–147 poles each, and a fifteen-section smooth
  loft through them ran past ten minutes, because `ThruSections` unifies
  every section's knots and adaptive vectors unify into their union; uniform
  vectors doubled from 4 unify into the finest of them, and the same loft
  builds in 41 s. And the fitter's own tolerance is not read at all: driven
  with parameters in millimetres it fitted nothing but the first sliver of
  the range and fell back to interpolation while reporting done, and driven
  correctly it still reports done on the interpolation fallback.
- `Face::hole_wires()` — the wire round each hole of a face, over
  `TopExp_Explorer`, every wire but `BRepTools::OuterWire`'s: a piece let into
  a pocket steps its holes outward as it steps its outline in.
- `Wire::inset(distance, tolerance)` — a closed planar outline stepped inward,
  or outward by a distance below zero, where the corners that turn the other
  way are the ones the rule below allows for,
  with `BRepOffsetAPI_MakeOffset` on the face the wire bounds,
  `GeomAbs_Intersection` joins so a polygon keeps its edge count,
  `Perform(-distance)`. Measured, not trusted: an `InsetOutcome` is `Built`
  with the wire and an `InsetReport`, or `NothingLeft`, `Split { loops }` or
  `NotBuilt` for the three ways the builder leaves nothing to measure, so the
  caller can tell a distance the outline is too narrow for from a kernel
  that gave up. The report is `ParcadInsetMeasure`'s, the one rule every
  inset is held to: a sample every millimetre of every result edge (64 at
  least, the ends always) is projected onto the outline's curves, and must
  lie `distance` from it within `tolerance`, except in a valley. Where the
  outline turns inward by θ the two parallels meet on the bisector,
  `distance / cos(θ/2)` from the corner — the wall thickens into the valley —
  so a point lying `distance` from the tangent line of one of that corner's
  edges, on the inside, and no further than that from the corner, is the
  corner's. Everything else is named: `short_mm` is the most any point falls
  inside the distance (a fold, a wall thinner than asked), `excess_mm` the
  most any point lies beyond it with no valley to explain it (a dropped
  stretch), `valley_mm` the furthest a valley point is from its corner, each
  with the point it was measured at; both areas, and the pole count, come
  too. Before this rule a single number, the worst departure from `distance`,
  refused every outline with a re-entrant corner (an L inset 10 reads
  10·√2 − 10 = 4.142 at its valley) and, bisected, named a distance that was
  true of nothing. `Wire::measure_inset(candidate, distance, tolerance)`
  applies the same rule to a wire drawn by hand, which is how the rule's
  negatives are tested. Both areas are Green's theorem over dense samples of
  the wires, as a vector along the plane's normal so the outline's sense is
  known and no plane is assumed, not `BRepGProp::SurfaceProperties`, which
  read a lamp section's face 4 % small and had the guard refusing a good
  inset for growing (docs/GOTCHAS.md, "The volume integral misreads a wavy
  B-spline wall"). Three things the builder needed doing for it (a fourth,
  a curve meeting an edge at a re-entrant corner, is OCCT's own and patched:
  `vendor/occt-sys/patches/0008-…`): it returns nothing, at any distance, for an outline that is one
  closed edge, so such an outline (but a circle, whose inset is
  written down as the circle of the other radius) is split at its middle parameter before
  the offset and the result joined back into one edge with
  `GeomConvert_CompCurveToBSplineCurve` (exact for the B-spline and rational
  arc pieces the offset makes), its last pole set onto its first so the edge
  is closed to the bit; it starts its wire wherever it likes, so the result's
  edges are rotated and oriented to begin at the corner nearest the
  outline's start and run its way — a one-edge result re-origined at the
  curve point nearest that start — because `ThruSections` with the
  compatibility pass off pairs sections by first vertex and direction; and
  `GeomAPI_ProjectPointOnCurve` on the joined curve (some 2500 poles: the
  offset builder's own 3D approximations of its pieces) handed back an
  extremum a quarter of the way round from the true nearest point, so every
  nearest-point question here — deviation, slip, re-origin — brackets the
  span by sampling first and projects only within it.
- `Edge::deviation_from(points)` — the furthest any of the points lies from
  the edge's 3D curve, with the same bracket-then-project nearest-point
  search `Edge::fit` measures with. Added so a curve parcad builds from a
  function's poles is measured against points of that function it was not
  built through.
- `Wire::to_shape()` — the same handle as a `Shape`, borrowed; `From<Wire>`
  consumes and a wire is not `Clone`.
- Correction to `Edge::fit` above: the closed seam is G1, not C1.
  `AppParCurves_TangencyPoint` imposes the tangent's direction and the least
  squares solves each end's magnitude freely, so the two ends meet at
  different speeds, and a magnitude near zero cusps (docs/DEV_GOTCHAS.md,
  "`Edge::fit`'s closed seam is only G1, and can loop").
- `skin::Skinner` (`include/skin.hxx`, its own bridge) — a solid sewn from
  B-spline surfaces the caller computed: `set_surface` builds a non-rational,
  non-periodic `Geom_BSplineSurface` from a pole grid and knot vectors for
  the outer or the inner skin; `add_band` makes the face over the whole `u`
  range between two `v` values (`BRepBuilderAPI_MakeFace` on a copy of the
  surface cut to that range by `Geom_BSplineSurface::CheckAndSegment`, so no
  two bands share a surface handle and `ShapeUpgrade_UnifySameDomain` does
  not weld them back into one face after a boolean; the face shares the seam
  edge of a `u`-closed surface); `add_disc` the planar
  face a skin's `v` iso-curve bounds, and `add_ring` the planar face between
  the outer skin's iso-curve and the inner's at one height, its hole turned
  by `ShapeFix_Face::FixOrientation`. An iso-curve's last pole is set onto its
  first so the edge closes to the bit. `build` sews every face
  (`BRepBuilderAPI_Sewing`), refuses free edges or more than one shell, makes
  the solid, turns it to face the way `set_outward` stated — the outward
  direction at one `(u, v)` of a skin, compared with the normal of the sewn
  band there as the solid presents it, and checked again after turning — and
  refuses one `BRepCheck_Analyzer` does not pass. It refuses to build when no
  outward direction was stated. (It used `BRepLib::OrientClosedSolid`, whose
  one-ray classification reversed a correct pleated shell.) `measure_wall` is the wall between
  the two skins: from a grid of inner points, the nearest outer point found
  within one knot span of the same parameters (a coarse grid, then Newton on
  the squared distance held to that window) and the distance taken along
  the outer normal there, so an open end reads the wall continued; it
  returns the least and greatest and where each is.
  `measure_wall_reaching` widens that window in `v` to at least a given
  reach, for an inner skin whose point `(u, v)` is the offset of the outer
  one at a nearby `v`; `measure_wall` is it with no extra reach.
- `Mesher::new` and `Shape::write_stl` mesh in parallel
  (`BRepMesh_IncrementalMesh_ctor_full`, the sys crate's full constructor, with
  `isInParallel` set); the defaults for the other arguments are unchanged.
  Faces are meshed independently after their edges, so the triangulation is
  the serial one (docs/DEV_GOTCHAS.md, "One large B-spline face meshes far slower").
- `Shape::face_grid(per_side)` — points on every face, over the sys crate's
  `Shape_face_grid`: what a surface-to-surface distance is sampled at.
- `NearestBoundary::evaluate`, `edge_wedges`, `close_pairs` and
  `settle_pair`, with `EdgeWedge` and `ClosePair`: surface points by
  parameter, the angle between the faces along every edge, and pairs of faces
  that come close without sharing an edge, for the wall-thickness search.
  See `opencascade-sys/PARCAD-CHANGES.md`.
- `Mesh::face_uvs` — each vertex's own surface parameters, as the
  triangulation holds them; `uvs` is the same normalised per face for
  texturing, which cannot be evaluated on the surface.

- `surfacing` (`include/surfacing.hxx`, its own bridge) — surface modelling for
  parcad's surface ops, each builder returning the kernel's own shape and,
  where it has one, a `FaceHistory`: `(input face, output face)` pairs numbered
  as `Shape::face_map` numbers faces, and the faces made from an input face's
  free edges (a thickened wall's sides) apart as `lateral`.
  `Shape::census` counts solids, sheets (faces joined through shared edges),
  faces, free edges (one face, not a seam, not degenerate) and their length by
  `GCPnts_AbscissaPoint`, edges met by more than two faces, faces in no solid,
  and the free edges joined into closed loops and open chains
  (`ShapeAnalysis_FreeBounds::ConnectEdgesToWires`, shared vertices only).
  `Shape::free_edges` returns the free edges as a compound.
  `Shape::logical_edges` groups the edges into the ones a person counts:
  seams (one face, closed on it), degenerate edges and splits — edges whose two
  faces have the same tangent plane and the same mean curvature at three points
  along it (`BRepLProp_SLProps` at the edge's parameter curve on each face),
  within the turn and the relative curvature step the caller passes, the two
  points no further apart than twice the edge's tolerance — are left out,
  and an edge that is kept is `tangent` where the normals stay within the
  `crease` angle the caller passes at all three points, and two edges meeting at a vertex that only such an
  edge also reaches are one group when they lie on one curve: the same basis
  `Geom_Curve` at the same location, or equal lines or circles.
  `Edge::bend_on` is that one evaluation for a caller: the point, the outward
  normal and the mean and Gaussian curvature of a face at a fraction of an
  edge's parameter range on it. `prism_of`, `revolution_of`,
  `loft_surface` (`BRepOffsetAPI_ThruSections` with `isSolid` off and the
  compatibility pass off) and `pipe_surface` (`MakePipeShell`, no solid) build
  open shells from wires. `bspline_bands` builds a B-spline surface from poles
  and knots and makes a face of each stretch between `v_breaks` and each of
  `u_pieces` equal stretches of u, each face on its own
  `Geom_BSplineSurface::Segment` copy, sews them at 1e-6, and returns the
  exact box of the whole surface (`BRepBndLib::AddOptimal` on one face over
  its domain). `Shape::sewn` sews a compound's shapes (`BRepBuilderAPI_Sewing`,
  history from `IsModified`/`Modified` and `ModifiedSubShape`) and reports free
  and multiple edges; a stitched shell that closes is made a solid by
  `Shape::closed_solid` (below) and turned by `facing_outward` in parcad.
  `plane_face` is a bounded planar face;
  `split_by` is `BRepAlgoAPI_Splitter` with history from `Modified`.
  `face_inside_points` finds a point inside each face (grids of 1, 3, 7, 15
  and 31 cells, `BRepClass_FaceClassifier`) with the outward normal there;
  `face_samples` is a grid of such points with the curvatures toward and away
  from the normal, signed by the face's orientation; `nearest_on` is
  `BRepExtrema_DistShapeShape` from a vertex, with the face normal when the
  foot is inside a face. `fill_loops` joins selected free edges into wires and
  fills each closed one with its plane (`BRepLib_FindSurface`, planes only) or
  `BRepOffsetAPI_MakeFilling` (C0, or G1 against the edge's one face),
  reporting the worst `G0Error` and `G1Error`. `offset_shells` runs
  `BRepOffset_MakeOffset` in skin mode, arc joins, on every shell (or loose
  face), `MakeOffsetShape` or, thickening, `MakeThickSolid`, fusing several
  thickened pieces, with history from `Modified` and `Generated`.
  `volume_by_spans` is `BRepGProp::VolumePropertiesGK` with spans on;
  `uncovered_faces` compares each face's triangles' area in its parameter
  plane with the area its mesh boundary (`BRep_Tool::PolygonOnTriangulation`
  of each edge, in the face's own direction; for a seam, whichever of its two
  polygons starts where `BRep_Tool::CurveOnSurface` on that face starts,
  since the one an orientation returns can be the other side) encloses
  there, summed about a node of the face, allowing the perimeter times
  `Precision::PConfusion` besides the relative tolerance.
- `Shape::internal_void_bounds` skips a solid of one shell, which has no
  cavity; bounding that one shell of a thickened shade's 600 offset faces
  cost seconds on every cut.

## Self-intersection, orientation, and a treatment that leaves its input alone

Added for docs/VALIDITY_CHECKS.md: `BRepCheck_Analyzer` passes solids whose
faces cross and solids that are inside out.

- `Shape::self_interference(fuzzy, located)` and
  `Shape::self_interference_since(before, fuzzy, located)`, returning
  `SelfInterference { pairs, aborted, meetings }` — `BOPAlgo_CheckerSI` over
  the whole shape, or over the faces not in `before` against the faces whose
  boxes meet theirs. Thin wrappers over the sys shims of the same names.
- `Shape::orientation_faults()`, `Shape::turned_outward()`,
  `Shape::closed_solid()`, `Shape::reversed()` — over the sys shims of the
  same names.
- `Treatment::input()` — the shape the builder actually treated; see below.
- `FitReport::curve_poles` and `curve_knots` (`curve.rs`,
  `ParcadFit::curve_poles` / `curve_knots` in `include/curve.hxx`): the fitted
  curve itself, poles and full knot vector, empty for a periodic curve, so the
  caller can search it for crossings exactly instead of sampling it.

**Changed:** `ParcadEdgeTreatment` (`include/history.hxx`) builds on a
`BRepBuilderAPI_Copy` of its input's topology (geometry and triangulations
shared), and maps every history question from the caller's shapes through the
copy; a shape the treatment left alone is reported `modified` into its copy,
which is what the result holds. Measured before: `BRepFilletAPI_MakeFillet`
widens tolerances on the vertices and edges it is given, in place, including
on an attempt that builds and is then refused — one probe below a failed
2 mm blend left a vertex of the input at 42 mm tolerance, inherited by every
later probe and by anything sharing that vertex.
`a_treatment_attempt_leaves_the_shape_it_was_given_as_it_was` in
`parcad-occt` fails without the copy.
A shape that is not a sub-shape of the input — a lineage can still name a face
an earlier step replaced — has no copy, and `BRepTools_Modifier::ModifiedShape`
raises `Standard_NoSuchObject` for it, which killed the worker on
`examples/fusion360/retainer-v1.js`. The history answers for such a shape that
it made nothing and is deleted.

## `BlendContinuity`, `Treatment::join_continuity`, and a fillet's own reasons

`Shape::fillet_edges_with_history` takes a `BlendContinuity`: `Tangent` is the
rolling ball's circle, `Curvature { reach }` the G2 section
`vendor/occt-sys/patches/0006` adds (`ChFi3d_CurvatureContinuous`), passed as the
`BRepFilletAPI_MakeFillet` shape. The radius stays that of the circle the blend
is as round as: `history.hxx` rolls a ball `reach` times larger and hands the
reach to `SetSectionReach`. Four things came with it in `history.hxx`:

- `ParcadEdgeTreatment::join_continuity(angle_deg, curvature_jump_per_mm)`,
  reached as `Treatment::join_continuity()`: on the built result, along every
  *rail* (an edge a blend face `Generated` from a treated edge shares with the
  `Modified` image of a face that edge lay on), at 33 points, the angle between
  the two normals and the difference of their normal curvatures across the
  rail, both second derivatives taken along one transverse direction against
  one reference normal. A fillet reads 1/R, a curvature-continuous blend
  reads round-off; a blend's ends, cut by a third face, are creases by design
  and are not rails. The rails are found through the history, not by an angle
  threshold, so a blend that failed to be tangent is measured rather than
  skipped.
- `ParcadEdgeTreatment::widest_edge_gap()`, reached as
  `Treatment::widest_edge_gap()`: the largest tolerance on any edge of a blend
  face, which is how far the kernel measured the edge to run off its faces. A
  blend too short for the face that ends it is valid to `BRepCheck` and says so
  here alone.
- When `Build` reports not done without raising, `failure()` now carries each
  abandoned contour's `StripeStatus` in words (walking failure, no starting
  section, twisted surface, the section not applicable here) instead of the
  empty string the caller used to turn into "raised nothing".
- The treated edges are kept, since the history is queried by them.

## `Shape::offset_surface_joined` and `OffsetJoin`

`offset_surface` with the join chosen: `OffsetJoin::Arc` is what
`offset_surface` already did; `OffsetJoin::Intersection` extends the offset
faces until they meet, over `opencascade-sys`'s `MakeThickSolidByJoinSharp`.
It is what `shell(t, { corners: "sharp" })` shrinks the part with. Measured
against `Arc` over every corpus and seed part in docs/GOTCHAS.md, "A sharp shell loses parts a round one builds, and builds a few it cannot".

## `Shape::bounds_enclosing`

The sys crate's `Shape_bounds_enclosing`: a box no point of the shape lies
outside, with no surface evaluated. parcad asks it whether two shapes are
apart before paying for `bounds_optimal`, which on a 55-section loft is an
optimisation over the surface and was 5 s of a 14 s build. `bounds_bracket`'s
outer box is not this: `BRepBndLib::Add` samples a trimmed spline and some
curves, so it can sit inside the shape.

## `Shape::proven_within`

The sys crate's `Shape_proven_within`: a proof that the shape lies inside a
box, or `false`, which is no claim that it leaves it. parcad asks it before
`bounds_optimal` where all it needs is that a loft has not bulged out of its
sections' extent.

## `Shape::hold_faces`, `HeldFaces::grid_off`

The sys crate's `HeldFaces`: the points of a shape's `face_grid` that are not
shown to be on the faces held of another. parcad's check that a union kept its
inputs classifies only these.

## `Shape::face_points_in`

The sys crate's `Shape_face_points_in`: points on a shape's faces that lie in each of the
boxes given. parcad's check of a cut asks which of them lie inside the tool.

## A join costs what it touches: `ParcadLocalBoolean`, `ParcadUnify`

A part made one feature at a time cost the square of its size: every boolean
carried every face through every stage, and the merge after it compared every
face again. 199 joins and cuts took 22 s, and take 2.8 with the same reply.

- `include/local_boolean.hxx`, `ParcadLocalBoolean`: a `BOPAlgo_Builder` over
  the faces whose box meets a tool's. `BOPAlgo_PaveFiller` and the kernel's own
  face splitting run on those, the pieces are kept by the rules of
  `BOPAlgo_Builder::BuildBOP`, and the solid is closed again with the faces it
  had. `Combine` answers false for an argument that is not a plain closed solid
  and for a result that does not close. The faces of the result are in the order the
  base has them, then the tools'. `ParcadBoolean` in
  `include/history.hxx` calls `BRepAlgoAPI_Fuse`, `Cut` or `Common` where it answered
  false. It has the same history: `modified`, `is_deleted`, `section_edges`.
- `include/unify.hxx`, `ParcadUnify`: `ShapeUpgrade_UnifySameDomain` over the
  faces around a corner where something new meets. Faces that were merged
  together before have nothing left to merge, and a face the boolean left alone
  is the same face, so only the corners between new and old are looked at. The
  shells it returns carry the kernel's Checked mark, which the kernel takes off
  one that changes, and that is how an input is known to be merged.

600 random solids of boxes, cylinders, cones, spheres and tori, joined and cut
up to 14 times, 8362 steps: merging part of a solid gave what merging all of it
did, and no merge made a valid solid invalid. In 8 steps the kernel's own
boolean gives an invalid solid with or without this.

## `Shape::is_solids`

Whether a shape is solids with no face beside them, from two short walks that
do not look inside a solid. parcad asks it of every input of a boolean, and
`census` answered by mapping every edge.

## `AdHocShape::intersect` runs its pair loops in parallel

`AdHocShape::intersect` built `BRepAlgoAPI_Common(a, b)`, whose constructor
runs the boolean on one thread. It now calls `parcad_common`
(`include/history.hxx`): the same operation with `SetRunParallel(true)`, as
`ParcadBoolean`'s cut and fuse have run since they stopped building twice.
Twelve intersections of a fitted prism with a box in one keycap took 0.49 s
together, most of it `GeomLib_CheckCurveOnSurface` checking each section
curve in turn, and take 0.24 s. The corpus and the worker's replies are
unchanged by it.

## `Shape::is_same`, and `Mesh` is `Clone`

`Shape::is_same(other)` is `TopoDS_Shape::IsSame`: the same `TShape` at the
same location. parcad's worker keeps a body's measurement between requests
and hands it out only for the shape it was measured on, since the mesh is on
that shape. `Mesh` derives `Clone` so the kept measurement can be handed out
and still kept.

## `Edge::polygon_on`

`Edge::polygon_on(&Face)` returns the nodes the face's current triangulation
put along the edge, in space: `BRep_Tool::PolygonOnTriangulation` for that
edge on `BRep_Tool::Triangulation(face)`, each node moved by the
triangulation's location (`parcad_polygon_on_face` in `surfacing.hxx`). The
edge must come from `face.edges()`, since the polygon is looked up by the
edge's location relative to the face's. `None` when the face is not meshed or
its mesh holds no polygon for the edge. For a seam it is whichever of the two
polygons the edge's orientation returns; both run through the same points.
ParCAD draws its edge lines through these nodes: see docs/DEV_GOTCHAS.md, "An edge
drawn from its own samples dashes on a curved face".

## `Shape::shell_points`

One point on every shell of a shape: the first vertex `TopExp_Explorer`
finds in it, or `None` for a shell with no vertex. A shell is connected, so
when it is clear of another solid's boundary it lies wholly inside or wholly
outside that solid, and classifying this one point says which. parcad bounds
the distance between two bodies from boxes around their faces, and proves
from these points that neither holds the other, before it decides that a
pair needs no exact measurement.

## `Shape::solids`

Every solid of a shape as a shape of its own, in `TopExp_Explorer` order.
`Shape::single_solid` unwraps exactly one and `census` only counts them; parcad
measures each solid a cut leaves on its own, as a piece that prints on its own
bed (`overhang.rs`'s `cut_at`).

## `Shape::chamfer_edges_unequal_with_history`, `SecondLeg`

A chamfer whose two legs differ. `ParcadEdgeTreatment::add_unequal` (in
`history.hxx`) calls the two forms `BRepFilletAPI_MakeChamfer` already has
and the wrapper did not reach: `Add(Dis1, Dis2, E, F)`, two distances with
the first measured on face `F`, and `AddDA(Dis, Angle, E, F)`, one distance
on `F` and the bevel's angle to it. The face goes through the builder's copy
of the input as the edge does. `Shape::chamfer_edges_unequal_with_history`
takes each edge with the face its distance lies on and returns the same
`Treatment` as the equal chamfer, so history and names follow it unchanged;
the tail the two share is `finish_treatment`. OpenCASCADE skips an edge that
an earlier `Add` already drew into a contour of tangent edges, and that
edge then takes the contour's side for its first distance, so parcad measures
both legs on the result and refuses one that is not what was asked.

## `Face::normal_at` returns zero where the projection finds no point

`normal_at` projected its point onto the face's surface and read
`LowerDistanceParameters` without asking whether the search had found
anything. On a fitted loft the search can fail to converge, and that call
then throws `StdFail_NotDone`, which no Rust caller can catch: the process
aborted. It now asks `NbPoints` first and returns a zero vector, which every
caller in parcad already treats as "no normal here".

## `MeshSettings`, `Shape::mesh_with`, `Shape::clear_mesh`, `Mesh::read`

`Mesher::new` hard-codes 0.01 mm, so every caller paid for that mesh whatever
it was for. `Shape::mesh_with(&MeshSettings)` passes the
`IMeshTools_Parameters` fields parcad sets — the deflections and angles, the
minimum size, parallel, relative, internal vertices, the surface-deflection
check, quality decrease and the Delabella factory — through
`parcad_mesh` in `include/surfacing.hxx`, packed as fourteen numbers because a
cxx shared struct would make the header include its own generated binding.
`MeshSettings::default()` is exactly what `Mesher::new` passes. A face already
meshed at least as finely keeps its triangulation (`AllowQualityDecrease`
off, `BRepMesh_Deflection::IsConsistent`), so a coarse request after a fine one
costs nothing and a fine one after a coarse one re-meshes only what is coarse.
A mesher that reports not done is an error rather than a panic.

Each face is judged alone there, so two faces that meet can both keep a mesh
and carry different points along the edge between them: shapes that share faces
were meshed at different finenesses in between. `parcad_mesh` compares the
polygons the faces put on each shared edge once it is done
(`parcad_meshes_part_at_an_edge`), and where two differ it drops every
triangulation of the shape and meshes from nothing. A shape that carried no
mesh is not compared. `Shape::triangulate` is that call without the read, and
`Mesher::new` and `Shape::write_stl` go through it, so no mesh parcad reads or
writes skips the comparison.

`Mesh::read(shape)` is `Mesher::mesh`'s reading of the triangulation already on
a shape, now callable without meshing; `Shape::clear_mesh` is
`BRepTools::Clean`, for measuring a setting from nothing
(`crates/parcad-occt/examples/mesh_settings.rs`). `Shape::bare_copy` is
`BRepBuilderAPI_Copy` with the geometry shared and no mesh copied: the same
faces in the same order, so a mesh made on it at one deflection does not
depend on, or change, the one the shape already carries — what parcad's
thickness sweep plans its samples on.
`Shape::private_copy` is the same copy with the mesh copied too: the faces in
the same order, carrying the same triangles, on new topology. A boolean not
run non-destructively (`BOPAlgo_Options::SetNonDestructive`, off in this
wrapper) may widen the tolerances of the vertices and edges it is given, in
place, as a fillet was measured to under "Self-intersection, orientation, and
a treatment that leaves its input alone" above; so two threads measuring
against one body each work on a copy of their own, and what one boolean writes
is never what another thread reads.
`Shape::held_at` lists where each piece of a shape's topology is held, wherever
it is placed: bodies with none in common are meshed each on its own thread.

## `Face::normals`, `FaceNormals`

`Face::normal_at` constructs a `GeomAPI_ProjectPointOnSurf` for every point,
and on a B-spline face the constructor builds the projector's 44 × 44 sample
grid again each time. `Face::normals()` initialises one projector the way the
one-point constructor does (the surface's bounds, `Precision::Confusion()`)
and `FaceNormals::at` asks it for each point with `Perform`, then reads the
normal from one `BRepGProp_Face`: the same projection and the same normal,
to the bit, for every point (the grid is built once and nothing else a point
computes is left for the next). Used for an edge's two faces wherever parcad
lists a shape's edges with their faces.

## `BooleanShape::common_all`

`BooleanShape::common` with any number of tools, over the same
`parcad_common_with_history`: what the base shares with any of them. Tools that
touch each other are separate arguments, which the boolean splits against each
other; in one compound they would be an argument that crosses itself.

## `Shape::flats_across`

`parcad_flats_across` gives the height along a direction of every flat face
square to it, when every other face is made of straight lines along it: a plane,
a cylinder, an extrusion, or a B-spline ruled between two rows of poles that lie
within 1e-7 mm of the direction and carry the same weights. Between two such
heights the shape's section is one and the same, so a reader that slices it need
do so once. Any other surface gives None: no guess is made.

## `ParcadSampledWire` (`curve.hxx`)

An inset is measured at thousands of points, and each one sampled every curve of
the outline again before projecting onto the nearest span. The outline is now
sampled once for the whole measurement. The samples, the span chosen and the
projection are the ones `parcad_nearest_on_curve` takes, which is now written
over the same two functions, so every distance is the same to the bit. It
replaces `parcad_distance_to_wire`, which had no other caller.

## `Edge::written_out`

`parcad_edge_written_out` returns an edge between the same vertices with a
`Geom_OffsetCurve` written as the B-spline it is within a tolerance
(`GeomConvert_ApproxCurve`, held to its `MaxError`); any other curve is kept.
C2, so two pieces of one curve still meet with one curvature: at C1 the wall they
make showed an edge at four of the joins.
An edge out of `Wire::inset` needs it before it is wired to edges made afresh:
on a plane other than the offset builder's own, ProjLib puts an offset curve
0.0068 mm off, and its neighbours cross.

## `Edge::curve_info`, `Face::surface_info`, `Shape::edge_face_map` (`inspect.rs` / `inspect.hxx`)

Exact B-rep curve, surface, and edge-to-face adjacency inspection without
polyline sampling or micron-rounded geometric hashing (Core v2 Phase 1A):

- `Edge::curve_info()` wraps `BRepAdaptor_Curve` and `GCPnts_AbscissaPoint`,
  returning the exact `GeomAbs_CurveType` (`Line`, `Circle`, `Ellipse`,
  `BSpline`, `Bezier`, `Other`), exact `gp_Circ` (`center`, `axis`, `radius`,
  `closed`), exact `gp_Lin` direction (plus exact convex-hull straightness for
  collinear B-spline/Bezier edges from ruled lofts and non-uniform scales),
  exact arc length, exact midpoint at arc-length `0.5`, and tangents.
- `Face::surface_info()` wraps `BRepAdaptor_Surface(face, false)`, returning
  the exact `GeomAbs_SurfaceType` (`Plane`, `Cylinder`, `Cone`, `Sphere`,
  `Torus`, `BSpline`, `Other`) and analytic parameters (`origin`, outward
  `normal` for planes respecting face orientation and transform handedness,
  `axis`, `radius`, `minor_radius`, `semi_angle`, `reversed`).
- `Shape::edge_face_map()` wraps `TopExp::MapShapes(shape, TopAbs_FACE, ...)`
  and `TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, ...)`,
  keying lookups by OCCT `TShape` identity (`IsSame`) and sampling outward
  normals and wire tangents at the edge's arc-length midpoint (with pcurve fast
  path, plane fast path, projection fallback, and parameter fallback if
  degenerate).

## `near` and `far` are nothing in every build (`build.rs`)

`<windows.h>` defines both words as empty macros, and OCCT includes it on Windows. A
field called `near` in `unify.hxx` compiled everywhere else and stopped the Windows
app of 0.0.105. `build.rs` now defines them empty on every platform, so the same slip
fails at the first build.

## Ending the process when memory runs out (`memory.rs`, `include/memory.hxx`)

`memory::end_when_memory_runs_out()` sets a `std::new_handler` that says so on stderr and
aborts. OCCT patch 0051 has the kernel's own allocations ask it too. A worker under a
memory cap sets it, because algorithms that catch `Standard_Failure` would
otherwise return a part without what they had no memory for.

## `BooleanShape::section`

The edges two shapes' faces cross along, over `BRepAlgoAPI_Section`, which
`opencascade-sys` already bound. A hole is measured on cuts square to it, and
its walls alone are a few faces where the body is hundreds. It gives nothing
where `IsDone()` is false or the kernel throws, and nothing where it warns
`BOPAlgo_AlertIntersectionOfPairOfShapesFailed`: the section is then "done" and
lacks the edge of the pair of faces it could not cross.

## A STEP file holds every face or is not written (`step.rs`, `include/step.hxx`)

`Shape::write_step` asks the writer's own record for an entity for each face of the shape
and returns `Error::StepLeftFacesOut`, with how many it lacks and the middle of one,
before the file is written. The writer returns `IFSelect_RetDone` for a shape it made
nothing of some faces of.

## A STEP file says what it holds (`step::write_step`)

`step::write_step` takes the bodies with a name and a colour to each and what the header
says. `ParcadStepOut` runs `STEPControl_Writer` with a `STEPCAFControl_Controller` of its
own, set on the session, so the registered `STEP` norm is as it was: its actor makes an
assembly of the compounds it is told to, and here that is the whole alone. Each body goes in
a compound of its own, so two bodies of one `TShape` are two products, and a body in several
pieces is one. After the transfer a body's name is set on its product, its place in the
assembly and each of its items, and its colour is a `STYLED_ITEM` on each item, one
presentation style to a colour.

`STEPCAFControl_Writer` was not taken. It names products and no solids, needs an XCAF
document, and linked 1.06 MB more into a small test program where this links 0.06.

The header's fields are in the order of ISO 10303-21: the file's name, the time in UTC,
an empty author and organisation, the preprocessor OCCT names, the system the caller names,
and no authorisation. Texts go into the model as marks and are put in their place, encoded,
in the finished text: `StepData_StepWriter` breaks a long string over two lines inside a
`\X2\` directive, and sends UTF-8 as it is.

`Shape::write_step` is unchanged, for a shape with nothing to say. Both ask for the faces
left out before a file is written.

## An inset that left a loop out is measured (`ParcadInsetMeasure`)

`BRepOffsetAPI_MakeOffset` stepped outward round a pocket behind a narrow neck returns
the outer loop alone, with no word of the hole the pocket should leave, and every point
of it is the asked distance away. `InsetReport::dropped_mm` steps points of the outline
along their normals and says how far the furthest is from the wire built, leaving out
those another stretch is nearer to and those under an extended corner.

The nearest point of a closed curve is looked for on both sides of its seam
(`parcad_nearest_of_samples`): asked on one side alone, a point 0.02 mm from a scaled
circle just before its start read as 0.27 mm away.
