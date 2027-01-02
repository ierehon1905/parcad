# Changes from upstream occt-sys 0.2.0

LGPL-2.1, unchanged. Our own crates are AGPL-3.0; this one is not, and
modifications to it stay under its licence.

**The OCCT this ships is 8.0.2, not the 7.7.1 the upstream crate shipped.**

## Why vendor at all

This crate is the OpenCASCADE C++ kernel itself — `OCCT/` is source that cmake
compiles from scratch, not a prebuilt library. Three separate things needed it
in the tree rather than in the cargo registry cache:

1. **Patching OCCT.** A cargo registry checkout is checksum-verified and may be
   re-extracted at any time; edits to it are neither durable nor reviewable.
2. **Upgrading OCCT.** The published crates cannot do it. `opencascade-sys` was
   last released in August 2023 at 0.2.0 and pins `occt-sys = 0.2` (OCCT 7.7.1);
   `occt-sys` itself reached 0.6.0 (OCCT 7.8.1) but no binding crate consumes
   it. There is no version number to bump.
3. **Diagnosing anything.** `BRepCheck` was unbound, so there was no way to ask
   OpenCASCADE whether a shape it reported `IsDone()` on was actually valid. See
   `vendor/opencascade-sys/PARCAD-CHANGES.md`.

## How to patch OCCT

**`OCCT/` is a pristine upstream export and stays that way.** Changes go in
`patches/` as numbered diffs; `build.rs` copies the tree into `OUT_DIR` and
applies them there. See `patches/README.md` for the procedure.

This is the ordinary way to carry local changes to a vendored C++ dependency —
Debian, Buildroot, Yocto and Nixpkgs all do it — and it is what makes an upgrade
tractable: drop in the new tag, rebuild, and any patch that no longer fits fails
the build by name instead of disappearing into a tree that can no longer be
diffed against upstream.

OpenCASCADE used to ship its own version of this, `BUILD_PATCH`, which upstream
`occt-sys` relied on. It was removed in 7.9 — present in 7.7.1 and 7.8.1, gone
from `occt_toolkit.cmake` in 7.9.0 and from `CMakeLists.txt` by 7.9.3. The
staging step replaces it and does not depend on the OCCT version.

Anything we change should be offered upstream at
<https://github.com/Open-Cascade-SAS/OCCT>.

## The 8.0.2 upgrade

Imported from the official `V8_0_2` tag (2026-11-22), 36 commits over 8.0.1,
by `tools/occt-import.sh`. All twelve patches applied with no offset, none of
what they fix is fixed upstream, and no wrapper call changed.

The corpus was recorded in full on both kernels with the same Rust on top.
Every size, face, edge, curve and body count of its 310 cases is the same.
What moved is meshes, and the overhang, area and volume read off them. Two
parts of one upstream change (#1741) account for nearly all of it:

- A triangle's circumcircle is computed from its edges where it was computed
  from absolute coordinates, which cancelled. Kept. The largest move is
  `untitled2-v1`, 266 918 triangles to 278 906, no further from its surface.
- A free mesh point beside a fixed edge is no longer skipped. That gave a
  domed shell a third more triangles, one in ten of them a needle under a
  degree, and nothing closer to the surface. `patches/0013` puts the rule back.

Undoing both leaves `blade-shade` 10 triangles and `walled-shallow-shade` 6
away from 8.0.1, not traced further. The pleated shade's count varies by a few
dozen from run to run, as it did on 8.0.1.

8.0.2 does not build a root fillet on a twisted blade that 8.0.1 refused.

## The 8.0.1 upgrade

Imported from the official `V8_0_1` tag. Four things had to change, none of
them ours to argue with:

- **`src/` is now modular.** Packages moved from `src/<Package>` to
  `src/<Module>/<Toolkit>/<Package>` — `ChFi3d` is at
  `src/ModelingAlgorithms/TKFillet/ChFi3d`.
- **Data exchange runs through XCAF.** `TKDESTEP` and `TKDESTL` — which
  replaced `TKSTEP`/`TKSTEPAttr`/`TKSTEPBase`/`TKSTEP209` and `TKSTL` — now
  depend on `TKXCAF`, which depends on `TKV3d` and `TKService`. STEP and STL are
  not optional for parcad, so the `Visualization` and `ApplicationFramework`
  modules can no longer be trimmed out of the build. OCCT 7.7 had no such
  dependency, which is why upstream `occt-sys` could strip both and why its
  `patch/` directory existed at all.
- **`patch/` is deleted.** Everything in it was build configuration — trimmed
  `MODULES`/`PACKAGES`/`FILES` lists plus two empty stub headers — and its whole
  purpose was trimming the visualisation toolkits out of a 7.7 build. No
  algorithm code was ever in there. Replaced by `patches/`, which is for
  algorithm changes and nothing else.
- **`build.rs` stages and patches** instead of passing `BUILD_PATCH`, and
  disables the Draw module by flag.

## Deleted from the imported tree

Only non-source directories, none of which affect the build: `tests/` (75 MB),
`data/` (54 MB), `dox/` (16 MB), `.github/` and `samples/`. Everything under
`src/` is present and unmodified, including modules we do not compile — Draw is
switched off with `BUILD_MODULE_Draw=FALSE` rather than deleted, so that
`src/MODULES.cmake` needs no edit and the tree stays byte-identical to upstream.

The `exclude` list in `Cargo.toml` is a packaging directive for crates.io and
has no effect on a path dependency. It is left alone, and is now stale.

## `PARCAD_OCCT_PREBUILT`: reuse an install another checkout already built

`build.rs` accepts a `PARCAD_OCCT_PREBUILT` environment variable naming the
`out/` directory of a finished occt-sys build (the one holding `lib/` and
`include/`). When set, staging and cmake are skipped entirely and that install
is linked instead. The point is second checkouts: a git worktree of this repo
has a different OUT_DIR hash for byte-identical sources, so without this it
re-runs the full ~10-minute OCCT build to produce the same libraries.

The variable is an assertion by the caller that the install came from the same
`OCCT/` tree and `patches/` series — nothing verifies that, and a mismatched
install links and is silently wrong, like any stale prebuilt library.
`tools/build-worker.sh` knows to check optimisation flags under the prebuilt
directory when the variable is set.

## The library directory is found, not assumed

OCCT's install rules add a per-configuration letter to the library directory
under MSVC, so the Debug-configured build this crate always runs installs to
`libd/` on Windows and to `lib/` everywhere else. `build.rs` exports whichever
of `lib`, `libd`, `libi` holds `TKernel`, for a fresh build and for
`PARCAD_OCCT_PREBUILT` alike.

## Changes to OCCT itself

Every patch in `patches/` has an entry here; that folder is the count.

`patches/0013-skip-a-point-that-crowds-a-fixed-edge.patch`: the mesher skips a
free point lying nearer a face's boundary edge than a fifth of that edge's
length, because it would only make a needle with it. 8.0.2 dropped the line
that told it so and left the skip unreachable. Measured on a dome lofted
through 40 circles: 50 794 triangles, 10.7 % of them under one degree, against
38 200 and 0.60 % with the rule back, the worst sag 0.010 mm either way. Not
yet reported upstream.

`patches/0012-map-a-solid-s-edges-only-when-a-ray-meets-one.patch`:
`BRepClass3d_SClassifier::Perform` mapped every edge of the solid to its faces
(`TopExp::MapShapesAndAncestors`) for each point it classified and freed the
map on return, though it reads the map only for an edge the point's ray passes
through, to find the faces either side. Most rays meet no edge. The map is now
built the first time one does, within the same call and from the same shape,
so it holds the same entries whenever it is read. Building and freeing it was
62 % of the classifier's time in a union's kept-input check (a text label sunk
0.2 mm into a plate: 9.3 k of 15.4 k samples), and every point-in-solid test
goes through it. Measured: that label's build 424 ms against 361 ms, medians
of five interleaved, and the corpus unchanged. Not yet reported upstream.

`patches/0024-take-an-arc-of-constant-v-last.patch`: the same adaptive integral
refines each boundary arc to `Eps` times the largest arc met so far. A wall's top
and bottom edges run along V = const and contribute nothing; a boolean leaves
their curves on the surface with rounding noise in V, and one of those met first
was refined to a share of that noise, to the last subdivision. They are taken
after the arcs that contribute, or left out where the strip they sweep is under a
billionth of the face. Two letters let into a plate: 24 s to 4.4 s with the
changes in `crates/parcad-occt/src/dropped_in.rs`, their volumes equal to 2e-14.
Not yet reported upstream.

`patches/0011-integrate-faces-side-by-side.patch`: `BRepGProp`'s adaptive
`SurfaceProperties` and `VolumeProperties` integrate a shape face by face
about one point and add each face's result to the shape's as they go, on one
thread: 1.2 s for a keycap of 215 B-spline faces, every time it was measured.
No face's integral reads another's, so with an `Eps` the faces are listed in
the loop's order, integrated with `OSD_Parallel`, each with a face, a domain
and an integrator of its own, and added in that order: the additions one
thread makes, of the same numbers. A shape holding a face with no surface or
no wire, and a shape of one face, take the loop as it was; the non-adaptive
calls and the triangulation paths are untouched. Measured: those two integrals
0.17 s in place of 1.2 s, and the volume, area and centroid of the keycap and
of each of an assembly's 25 bodies equal to the last digit of the reply. Not
yet reported upstream.

`patches/0010-say-where-a-classifier-aims.patch`: `BRepClass3d_SolidExplorer`
aims each point's ray from a parameter along a face's edge, puts it back after
every face it tries, and moves it only when a point finds no face of the solid
to aim at, which is also the only pass that replaces a face's intersector. So
that parameter is all one classification leaves for the next. The patch adds
`AimParameter()`, which returns it, and nothing else. With it the sys crate
classifies a union's guard points in runs on separate threads, each with an
explorer of its own, and keeps the answers only when no run's parameter moved:
then every point was classified from the state one run would have had. A run
that moved it makes the whole list one run, as before. The overhang pass keeps
one explorer loaded on the same evidence (`SolidProbe`). Measured on a
keycap's rebuild after an edit: the guard's classification 1.2 s of 3.4 s
before the part is drawn, 0.3 s after, and the replies for it and for a
25-body assembly the same parsed JSON, timings apart. Not yet reported
upstream.

`patches/0009-skip-an-edge-proven-clear-of-a-face.patch`: a boolean
intersects every edge with every face whose boxes overlap
(`BOPAlgo_PaveFiller::PerformEF`), and on a B-spline face an edge that runs
beside it without meeting it starts a root search from every facet it passes
within a deflection of, each of which fails only when its iterations run out:
21,805 searches and 0.64 s for one circle 0.12 mm from one band of a lofted
skin, and 5.2 of the 6.6 thread-seconds a keycap's last cut spent on its
1,172 pairs went on the 855 with no common part. The patch adds
`IntTools_Apart.hxx`, a proof that two pieces are apart: each is enclosed in
a box certain to hold it (a Bezier piece by its control points, weights
positive; a line, circle, ellipse, plane, cylinder, cone, sphere or torus
piece by its corners grown by its second derivative's bound, bend x step^2 / 8),
and a pair of boxes that does not separate is halved, nearer half first, until
it does or 20,000 comparisons or 128 halvings are spent. The depth is a limit
of its own because the proof runs on the boolean's pool threads, whose stacks
are 512 KB: a Bezier patch that closes on itself, split by the distance
between its ends, halved the wrong way without shrinking and crashed four
corpus parts before the split went by the length of the control net. Nothing is sampled; no proof is no
claim. `BOPAlgo_EdgeFace::Perform` asks for it at ten times the pair's
tolerances and no less than 0.001 mm, and answers "done, no common part" on
a proof, as `IntTools_EdgeFace` does for such a pair. The least distance that
an intersection without a common part would have measured is kept as half
the proven gap, negated, and `ProcessExistingPaveBlocks` runs the intersection
after all (`MeasuredEdgeFace`) only where that gap cannot answer its
comparison; on nothing measured did it need to.

Measured: 806 of those 1,172 pairs proven in 39 ms; that cut 1.75 s before
and 0.87 s after, the keycap's union with its wheels 0.74 s and 0.32 s. The
worker's reply for the keycap and for a 25-body assembly, 2.3 MB and 4.7 MB
of JSON, are byte for byte what they were, timings apart, and the corpus
passes unchanged. `PARCAD_APART_VERIFY=1` runs every proof and then the
intersection it would have replaced, and reports on stderr any the
intersection disagrees with; `PARCAD_APART_VERIFY=measure` skips as usual and
measures every negated gap where it is read. Both reported nothing over the
corpus and gave the same replies. The header also carries `Holds`, the same
enclosures proving a piece inside a box, which `Shape_proven_within` in the
sys crate uses. A pair that does meet and runs close on the way still pays
for the failing searches; docs/DEV_GOTCHAS.md, "An edge beside a B-spline
face cost a boolean thousands of searches", has what was tried for those. Not yet reported upstream.

`patches/0008-offset-a-curve-past-a-re-entrant-corner.patch`:
`BRepOffsetAPI_MakeOffset` with `GeomAbs_Intersection` joins failed, at
every distance, on any closed outline in which a B-spline met its neighbour
at a re-entrant corner — a tray drawn round a spline rim, the first user part
to want one — with the result wire not closed and `Perform` not done. Two
causes. `Bisector_Bisec::Perform` falls back to a half-line when
`Bisector_BisecCC` finds no equidistant polygon, which at a re-entrant
corner between a curve and anything it never does (the equidistant points
lie beyond the curve's end), and the fallback's direction, the negated sum
of the two tangents, bisects the salient side: the half-line left the domain,
no parallel met it, and the medial axis of a closed contour ran to infinity.
It now turns round when the cross product of the tangents says the corner
is re-entrant, which is the case the analytic bissectrice of two lines
already handles. And `BRepFill_OffsetWire`'s `MakeOffset` extends a line's
parallel to infinity and a circle's to a full turn under intersection
joins, so two parallels meeting at a re-entrant corner reach their crossing,
but left a curve's parallel at the curve's own range; it is now the parallel
of the curve continued along its end tangent by a straight piece run at the
curve's end speed (one C1 B-spline), long enough for a turn of 178.9°, at
the ends that need it: `DivergingCorners` reads the spine once and marks
each edge end where the offset turns away from the neighbour (re-entrant
for an inward offset, salient for an outward one) or meets a cusp. Nowhere
else is a parallel touched, to the pole — a first version extended every
curve end and the 3D approximation of a parallel running onto the straight
piece, where its speed jumps with the curvature, came back eight times its
poles: `fitted-ring`'s 185-pole wall read 1480 and the volume integral ran
out its 20 s budget. The two fixes agree exactly: the corner lands on the
bisector of the tangents `distance / cos(turn / 2)` from the outline's
corner, where two lines put it. Measured on a 200 × 125 outline closing on
a cubic Bezier at a 9.46° re-entrant corner, inset 10: corner at
(40.8276, 115), 10.034 from (40, 125), and the same outline with the corner
salient unchanged at 13 poles; on the spline tray, inset 18, seven edges;
on a closed 9-pole fit of a circle, the same ten pieces of 6 or 7 poles as
before. Salient corners, tangent joins, `GeomAbs_Arc` joins and polylines
never reach either path. parcad measures every inset against its outline
afterwards (`vendor/opencascade/include/curve.hxx`, `ParcadInsetMeasure`),
so a wrong corner is refused rather than built. Not yet offered upstream.

`patches/0006-curvature-continuous-fillet-section.patch`: a fourth
`ChFi3d_FilletShape`, `ChFi3d_CurvatureContinuous`, behind parcad's
`.smooth()`. The fillet keeps the rolling ball's contact lines, walking,
extremities and corners; only the cross-section changes, from the circle to
the Bezier that leaves each contact point along the circle's tangent
with the face's own normal curvature in that direction, so the blend is G2 to
its faces where a fillet is G1 (Pegna and Wolter's linkage curve theorem is why
one transverse direction suffices). `SetSectionReach` puts the section's middle
on the arc a ball that many times smaller would roll: `.smooth(r)` rolls a ball
of 1.53 r, so the blend is as round as `fillet(r)` and starts 1.53 times further
out, eases in, runs along an arc and eases out. Until 2027-01-01 it was a quintic
between the contact lines of r itself, G2 by measure and wrong to the eye: two
humps of curvature with a dip between.
`BlendFunc_ConstRad` builds the section and its two derivatives along the
spine as central differences of the pole function at contact data carried to
first and second order, exact to O(h²); the shape travels on
`ChFiDS_FilSpine` with the reach, so `ChFi3d_KParticular` keeps the analytic cylinder and
torus for the circular shapes only; a variable radius, a blend along a face
boundary or a circular simulation is marked `ChFiDS_SectionNotApplicable` and
abandoned rather than given a circle. Measured on a box's four uprights, its
top loop, a boss's root and rim, a bar half buried along a plate (where the
matched curvature is 1/6) and a prism's edge from 15° to 172°: every rail G2 to
2e-13/mm or better, and to 4e-6/mm round a tube that leans out of a plate; one
hill of curvature on each, every solid valid, the circular shapes unchanged. Where three such
edges meet, the generic corner patch sits 2.8° off tangent, which is why
`backend.rs` refuses that selection before asking. Held by
`eval/cases/smooth-*.json`, `refuse-smooth-corner.json` and the planter
saucer; research_notes/g2-blend.md has the prior art. Not yet offered
upstream; it is additive and should be, once the three-edge corner has a G2
construction.

`patches/0007-fillet-touch-on-a-face-edge.patch`: a fillet or chamfer
whose contact curve on a support face ends exactly on another edge of that
face — a through hole whose rim is tangent to the fillet's foot — built
`IsDone()` with the trimmed face's outer wire touching its inner one at a
point no vertex marked: every curve right, the volume right, `BRepCheck`
rejecting the face. `ChFi3d_FilDS` now intersects each contact curve with
the edges of the face it is drawn on, the test `BRepCheck_Face` itself
runs, and writes a touch as a data-structure point with a leaving and an
entering interference on the curve and on the edge, so the builder cuts
both there. Two things in the builder it relies on had to follow: a pave
pair of one vertex at one parameter no longer counts as a closed edge cut
there (it had rotated the rim to start at the touch and lost the half past
its seam vertex), and a face in the data structure is rebuilt when an edge
of it carries geometry (the hole's cylinder had kept the whole rim while the
floor had its pieces). Measured on a 40 × 30 × 5 base, a fin, a Ø5 hole and
a 2 mm fillet: 7303.330 mm³ touching and clear alike, 35 edges against 33,
one vertex at the contact; held by `eval/cases/fillet-ends-on-a-hole-rim.json`
and its two controls. The header carries the measurements; docs/DEV_GOTCHAS.md,
"A fillet that ends exactly on a hole's rim", the mechanism. Not yet
offered upstream.

`patches/0014-fillet-foot-touches-an-edge-anywhere.patch`: what 0007 left. A
fillet whose foot just touches an outer edge of its face built `IsDone()` with
the right volume and a faulty solid; one that touches a corner of the face, or
another fillet's foot, was not done. The search for touches now runs after the
stripe is written (`ChFi3d_TouchesOfStripe`), over a foot made of all its
curves, so a touch at the foot's start, at a vertex of the face and between two
circles is recorded too, where the two curves are within tolerance of each other
on the face, in millimetres.
`TopOpeBRepDS_BuildTool::PCurve` moves a piece's pcurve by whole periods only,
and on a copy; it had moved the shared one by the part of a turn the piece
starts at. `TopOpeBRepBuild_Builder::MakeFaces` splits a face whose boundary
passes a vertex more than once with `BOPAlgo_BuilderFace`. At a corner the walk
goes on round it (`PerformSetOfSurfOnElSpine`), and
`BRepBlend_SurfRstLineBuilder` reads two parameters from the right place.
`ChFi3d_StripeEdgeInter` lets through two feet that only touch, and
`ChFi3d_TouchesOfStripes` gives them one point. The pieces of a closed foot are
sorted without losing one. The header has the table of what was measured, each
part in 60 orientations with volumes the kernel did not supply, and what is
still refused. Held by
`a_foot_meeting_an_edge_a_corner_or_another_foot_builds_or_is_refused_as_documented`
and the `eval/cases/*-touches-*` cases; docs/DEV_GOTCHAS.md, "A foot that touches
the plate's own edge", the mechanism. Not yet offered upstream.

`patches/0015-separate-the-chords-of-curves-that-run-close.patch`: a fillet's
foot touching a round plate's rim from inside is a valid solid, and 14 of 400
random ones meshed open. `BRepMesh_FaceChecker` ignores boundary segments that
cross at under 5°, and beside the contact the rim's chord crossed the foot's
first segments at 0.8 to 2.2°, so the triangles of the plate's top did not close
there. The checker now records those crossings, and segments that only touch,
without changing its verdict, and `BRepMesh_ModelHealer::separateCloseCurves`
adds to the chord at fault the point of its curve opposite the node it passed on
the wrong side. A face with neither goes through as before. The header has the
counts at five deflections. Held by
`a_foot_meeting_an_edge_a_corner_or_another_foot_builds_or_is_refused_as_documented`,
which meshes every part it builds, and
`eval/cases/fillet-touches-a-round-plate-rim-askew.json`. Not yet offered
upstream.

`patches/0016-tell-a-seam-vertex-from-itself-a-turn-away.patch`: a lead-in on
the rim of a port whose flat floor is tangent to the bore under it came back
with the port's wall unorientable, and so did a slab cut off the same block. The
bore's hole in the wall touches the floor's circle at a point that is on the
wall's seam, and no seam edge ends there, the hole having taken that part of it.
`BOPAlgo_WireSplitter` compared places in (u, v) only at a vertex an edge closed
on the face ends at, so it walked from one side of the seam to the other and
closed the circle as a wire alone. On a periodic or closed surface it now
compares them too at a vertex whose edges end more than half a turn apart. A
chamfer or fillet reaches it through 0014, which hands a face pinched at a
vertex to `BOPAlgo_BuilderFace`; a second boolean reaches it with no treatment
at all, in a file no other patch touches. The header has the counts. Held by
`a_port_wall_pinched_on_its_seam_is_built_again_whole` and
`eval/cases/lead-in-over-a-tangent-floor.json`; docs/DEV_GOTCHAS.md, "A vertex on
the seam that no seam edge reaches", the mechanism. Not yet offered upstream.

`patches/0017-look-up-solved-sections-in-a-map.patch`,
`patches/0018-fit-a-blend-short-of-the-fold-it-stopped-on.patch` and
`patches/0019-turn-a-fillet-s-seam-away-from-its-corner.patch`: one fillet on a
23-edge outline took 31 s, and was built, refused or broken by where in space
the solid stood. The time went into bisecting a linked list of solved sections
(`BRepBlend_AppFuncRoot`), now a map, for the same surface. The answer moved for
two reasons at the corners that turn inwards: a walk past the corner stopped on
a fold of the extrapolated wall, where no polynomial fits, and is now fitted
again short of it (`ChFi3d_Builder::CompleteData`); and the corner's curve began
on the seam of the fillet's own cylinder, and is now found again with the seam
turned away where it came out a whole turn wrong (`ChFi3d_ComputeCurves`). 33 of
150 builds were sound before and 150 are now. Held by
`eval/cases/fillet-wherever-it-stands.json`; docs/DEV_GOTCHAS.md, "A fillet built or
refused by where the solid stood", the mechanism. Not yet offered upstream.

`patches/0020-keep-build-state-per-thread.patch`: parcad's worker builds a
part's bodies on several threads, and about twenty file-level variables that
8.0 had left shared could be read by one build while another wrote them: the
maps and flags `TopOpeBRepBuild` keeps while a fillet is put together, three
tables in `FEmTool`, `BRepLib::Plane()` and the message texts of `BOPAlgo`. Each
is now the thread's own, or made once before any thread can ask. One thread
computes what it did. Held by `serve::ahead`'s tests and by
`crates/parcad-occt/examples/side_by_side.rs`; docs/ARCHITECTURE.md, "Built side
by side". Not yet offered upstream.

`patches/0025-count-the-default-allocator-per-thread.patch`: every list, map and
sequence made without an allocator of its own holds a handle to the one
`NCollection_BaseAllocator::CommonBaseAllocator` returns, and that was one object
for the process: threads that make collections waited in turn to count on it. It
is each thread's own now, freed with the thread and the last collection made
there; it holds no state, so any of them frees what another allocated. A part cut
by many booleans took a quarter less wall time and half the CPU, one of a single
body the same. Measured values are unchanged. Header inside the patch, with the
figures; not yet offered upstream.

`patches/0021-let-two-plate-boundaries-meet-at-their-ends.patch` and
`patches/0022-carry-a-crease-round-a-corner-patch.patch`: a post's rounded corner
under a wider cap, or over a wider foot, where the ledge between them stays sharp.
`ChFi3d_Builder::PerformMoreThreeCorner` fills it with a `GeomPlate` surface.
`GeomPlate_BuildPlateSurface::Intersect` missed, on the last bits, that two
boundaries end at one point, and the plate's system was singular: one solid with
one 1 mm fillet was sound on arm64 macOS and ran into itself on x86_64 Linux. Two
ends that coincide now meet. The plate was also held tangent to a fillet at a
point where its next boundary lies on the face across the sharp edge, which no
surface can be, so it missed its boundary by a tenth of the radius everywhere; it
is now held to that fillet's position only, and the crease goes on round the
corner. Held by `eval/cases/rounds-under-a-flared-cap.json` and
`eval/cases/rounds-over-a-tapered-foot.json`; docs/DEV_GOTCHAS.md, "A rounded
corner beside a sharp ledge came out as anything". Not yet reported upstream.

`patches/0023-cut-a-sharp-edge-where-its-chamfer-ends.patch`: the same corner with
chamfers, which failed at every size tried. `PerformMoreThreeCorner` cut the ledge
where the furthest strip ends, 0.0003 mm past the end of the chamfer beside it, and
the boundary between the two was too short for the plate to follow. The ledge is
cut at the chamfer's end when the gap is under a twentieth of the corner. 0022 also
releases a plate held tangent to two chamfers that meet at an angle. Held by
`eval/cases/chamfers-beside-a-sharp-ledge.json` and
`eval/cases/refuse-chamfers-past-their-room.json`. Not yet reported upstream.

`patches/0004-concat-closed-chain-appends.patch`: `Geom2dConvert::ConcatC1`
joins each piece of a chain with `CompCurveToBSplineCurve::Add`, whose `After`
argument defaults to `false`; on a chain that closes, the last piece meets both
ends and was prepended, so the concatenation started one piece late. Found
through `ShapeUpgrade_UnifySameDomain`, merging the two arcs of a bead's
intersection circle on a sphere: the new edge's pcurves ran a whole arc behind
its 3D circle, and the bead was lost — loudly from 6° to 52°, and silently,
0.19–0.76 mm off in a BRepCheck-valid solid, from 53° to 56°. The 3D twin
`GeomConvert::ConcatC1` already passes `true` at the same step; the 2D copy now
does too. Held by `eval/cases/beads-on-a-sphere.json`; the mechanism is in
docs/DEV_GOTCHAS.md, "A closed chain of 2D curves concatenates starting at its last
piece". Not yet offered upstream; present on master as of 2026-09-18.

`patches/0003-mesh-deflection-at-the-foot.patch`: BRepMesh judges a B-spline
face's mesh by where its elements are rather than where their parameters are.
The deflection control samples each link and triangle at the foot of the
perpendicular from its own middle instead of at its parametric middle, and
the NURBS range splitter no longer adds a row of nodes for a knot where the
normal is singular when that knot is on the face's boundary. Found on
certified involute gears, whose flanks start at rest on the base circle: 20300
triangles for a gear a fitted flank meshes in 1916, now 1996. Over the eval
corpus triangles fell 12.6 % and mesh time 11 %, no part's measured
deviation from its surface grew, and seven parts the old check had left
outside the 0.01 mm deflection are now inside it. The header carries the
measurements; docs/DEV_GOTCHAS.md, "A curve that starts slowly meshed in ten
times the triangles", the mechanism. Not yet offered upstream.

`patches/0005-split-edges-where-the-normal-turns.patch`: the edge
tessellator splits a boundary segment along which the face's normal turns
by more than `AngleInterior`, the bound the deflection control holds every
interior link to. A straight ruling of a twisted wall was one link however
far the normal turned along it, so the triangle standing on it always had
a side spanning the whole turn; the interior split that side at its middle
every pass, each new apex half as near the ruling, until the pass cap —
which on x86_64 left the two walls' last nodes 0.0008 mm from the ruling,
inside parcad's 0.001 mm weld, fused into one vertex, and
`untriangle-v3` was refused there as not watertight. A node on the edge is
shared by both faces by construction, and with the ruling's nodes within
`AngleInterior` of each other no Delaunay triangle can reach from an apex
near the ruling to a far ruling node. The header carries the measurements;
docs/DEV_GOTCHAS.md, "A twisted wall's straight edge was one link", the
mechanism. Not yet offered upstream.

`patches/0002-unify-merge-must-not-abort.patch`: edge unification in
`ShapeUpgrade_UnifySameDomain` no longer aborts wholesale when a single
chain cannot build its union edge — the reachable case being a chain through
an edge that lies along a cylinder's parametric seam, whose two pcurves a
concatenation cannot both join. Found when parcad's `clean()` pass gained
real merge tolerances (see `vendor/opencascade/PARCAD-CHANGES.md`) and the
retainer's seam-side tangent generator became a merge candidate: the merge
threw "Courbes non jointives" and killed an otherwise valid build. The chain
is now left split instead. On the retainer the throw is no longer reachable —
`clean()` heals the stale dual representation first and the chain merges —
so the patch remains as hardening against the next such chain.

`patches/0001-tangent-pinch-corner.patch`: a corner treatment for
fillet spines that end on an exact tangency, `ChFi3d_Builder::PerformTangentPinch`,
dispatched from `PerformFilletOnVertex` ahead of the generic corner code. The
patch header carries the full account — what it fixes, how it was measured, and
its upstream status; the behaviour is held down by `eval/cases/tangent-blend.json`,
`eval/cases/tangent-blend-retainer.json` and their control
`eval/cases/blend-runs-off-the-edge.json`, and the history of the defect is in
docs/GOTCHAS.md, "A blend that ends on a face it is tangent to".

Two earlier conclusions recorded here did not survive contact with the fix, and
are corrected rather than erased:

- **"The tangent configuration has no non-degenerate answer to build" was
  wrong.** The fillet's width does fall to zero at the tangency, but the
  correct topology is not a face whose wire touches itself: it is the toroidal
  face trimmed by the grazing plane, ending at a vertex on its inner contact
  circle — an ordinary vertex where the trim curve and the contact circle meet
  at a finite angle. Where the spine passes through the tangency the two
  crescents share that apex; where it stops there, the extended grazing face
  and the support meet along the tangent generator, an edge like any other.
  Fusion 360's own export is this exact construction, torus trimmed by planes.

- **An earlier debug patch, `0001-debug-chfi3d-corners.patch`, was deleted**
  after establishing (on OCCT 7.7.1) the path `PerformExtremity` →
  `PerformOneCorner` → `PerformIntersectionAtEnd` → `PerformMoreThreeCorner`.
  On 8.0.1 that route is real for the single-stripe form (the retainer);
  the two-stripe form reaches `PerformMoreThreeCorner` directly from
  `PerformFilletOnVertex`. Both end in the same GeomPlate corner cap, which is
  what the fix replaces. `ChFi3d_ExtendSurface` remains not involved.

What has not changed: OCCT still answers `IsDone() == true` while handing back
broken geometry for fillet failures outside this configuration — the open
"fillet returns a faulty shape" family (#172, #691, #692, #694, #736, #899,
#900, #1177, #1371, #1427, #1430). parcad's own gates (`check_blend`, the
worker's watertight backstop) stay, because they do not depend on knowing why a
shape is wrong. The patch has not yet been offered upstream; it should be.

`patches/0026` to `0034`: hollowing a part that has a blend across a sharp edge. The
ball that makes the blend rests on the edge for a while and leaves a crease there, and
five separate steps took such a part wrong: the crease was recorded as smooth (0026);
the offset faces were taken in the order of their addresses, so one part built or
failed from run to run (0027); a crease past the end of a face refused the face
(0028); a line that ends where two faces turn tangent stopped short of its corner
(0029); and a blend was pinched at its waist (0030). A sixth was in the question
whether a point is inside the solid, which one sound part answered wrong (0031). With
`MakeThickSolidByJoinSharp` crossing every pair of faces that can meet
(`../opencascade-sys/PARCAD-CHANGES.md`, 0032), 222 of 243 positions of a tube on a
cylinder or a box hollow to 1 mm through every check ParCAD makes, where 95 did.
16 have no blend to begin with, one has a blend that is not a valid solid, and the
last 4 fold over themselves, the blend being tighter than the wall is thick. Two more
came of trying other bodies: on a cone the offset began beside its seam (0034, 32 of
32 places where 2 did), and a surface that closes to a point stopped the process now
and then when several threads read it (0033). 0027 is upstream's pull requests 1718
and 1600; the others are not yet reported upstream.

`patches/0035`: a union of equal shapes that mirror each other. Two such ellipsoids are
tangent where they cross, at two points, and four arcs of the crossing meet at each. The
arcs stopped up to 0.0006 mm short of one another, or one of them was missing, so the
faces were never cut and an operand was dropped, or both came back whole. The arcs now
end on the exact point. Where that point is a pole, as for shapes turned about their own
middle, the walk threw and nothing was cut; and a closed crossing lost the piece between
two seams that lie close together. Both are walked now. Not yet reported upstream.

`patches/0036` to `0038`: the same part hollowed in less time. A steam top of three
tubes blended to a bell took 5.9 s, and much of it worked the same patches of its
B-spline faces out again: once for every row of a grid (0036), once for every step
along a knot line (0037), and once more while a B-spline was fitted to every line the
mesher looked at (0038). 0036 and 0037 return the same bits; 0038 reads the exact
point where it read one within 1e-7. None is reported upstream yet.

`patches/0039` to `0044`: a part built one feature at a time. The same-domain merge
after every boolean could make a valid solid invalid or leave part of a face out, on
round faces mostly, and it did not give the same result for the faces around a change
as for the whole solid. 0039 to 0041 make it exact, which is what lets the wrapper
merge only what a boolean changed (`../opencascade/PARCAD-CHANGES.md`, "A join costs
what it touches"). 0042 to 0044 do the same for the question whether a point is inside
the solid: nothing is prepared for a face that no ray comes to, and a ray is measured
against a spline edge only where the poles of the edge come near it. None is reported
upstream yet.

`patches/0045` and `0046`: two wrong answers that came out while the above was compared
with formulas. The line in which a plane met the inner wall of a bell ran past the tip of
the wall and was 2 mm off there, so half a bell came out with both halves of its wall. And
a ray that only touches a wall, or meets two at one place, gave a point the wrong side: a
boolean picks what to keep by such points, and our own checks ask for them too.

`patches/0047`: two holes of a merged face that touch in a corner stayed one wire where the
merge began to follow the edges in that corner, and the mesher then left the face empty.
Merging only what a boolean changed gives the edges in another order, which is how it came up.

`patches/0048`: two upright pins that touch along a line came out as one solid with the second
inside out, where each stands a little past the other. It came up in random parts, and was so
before any of the above.

`patches/0049`: a hole that touches the outline of its face in one point left the face without
triangles, and the part was refused. Most of the random parts the kernel still refused were
that: a wall tangent to the inside of a ring, or to its flat side.

`patches/0050`: a boolean looked at other faces of a part that had been drawn than of one that
had not, so an edit in a worker that keeps its parts could end in other bits than a new worker's.

`patches/0052`: a STEP file lacked every face with an edge on an offset curve, which is what an
inset of a Bezier or a spline is, and the writer reported success.

`patches/0053`: a smoothed edge sharper than about 27° ended on a flat face along a line that
missed by millimetres, and the solid was called valid. It came up when a longer section made the
mesh refuse what an older one had let through with the wrong volume. Two smoothed edges that
meet at a corner went the same way: whether a lid built, and to the right volume, went by its
radius.

`patches/0054`: the same silence with another cause. A short edge with a leaning end was given
a blend too short to reach it, 10 mm³ wrong on a part 10 mm tall, and the solid was valid.

`patches/0056` and `0057`: a pointed dome, a lens or a drilled ellipsoid came back from its own
STEP file as another part, or none. For the first two the file was wrong; for the third it was
sound and OCCT's reader is at fault, so the file is now written in the form that reader gets right.
