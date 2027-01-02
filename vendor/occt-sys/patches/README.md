# Patches applied to OpenCASCADE

`../OCCT` is a pristine export of an upstream tag and must stay that way. Every
change parcad makes to the kernel lives here, as a numbered `NNNN-name.patch`,
and `build.rs` applies them in filename order to a staged copy under `OUT_DIR`.

That separation is the whole point: after dropping in a new OCCT tag, a patch
that no longer fits fails the build loudly instead of vanishing into a tree
nobody can diff against upstream any more.

## Adding one

1. Edit the staged tree or a scratch copy until the change is right, measuring
   the result — `PARCAD_CHECK_VALIDITY=1` and the `eval/` corpus, not eyeballing.
2. Produce the diff against the pristine tree:

   ```
   diff -ru vendor/occt-sys/OCCT <your-edited-tree> \
     > vendor/occt-sys/patches/0001-short-name.patch
   ```

   Paths must be `-p1`-strippable, i.e. `a/src/...` / `b/src/...` or the
   equivalent from `diff -ru` run one level above the tree.
3. Give the patch a header comment saying what it fixes, how it was measured,
   and its upstream status — issue number if reported, "not yet reported" if
   not. A patch nobody offered upstream is a patch we carry forever.
4. Record it in `../PARCAD-CHANGES.md`.
5. Run `tools/gcc-check-patches.sh`. clang on a Mac takes code that GCC 11 refuses,
   and the hosted server is built with GCC 11.

## Upgrading OCCT

Replace `../OCCT` with the new tag's export, then build. Any patch that rejects
names itself in the error. Rebase it, or delete it if upstream fixed the bug —
and if it is gone upstream, say so in `PARCAD-CHANGES.md` rather than silently
dropping it.

## Current series

- `0001-tangent-pinch-corner.patch` — a corner treatment for fillet spines
  that end on an exact tangency, where the fillet pinches to a point and the
  generic corner code returns broken geometry with `IsDone() == true`. The
  header inside the patch says what it fixes, how it was measured, and that
  it has not yet been offered upstream. See `../PARCAD-CHANGES.md`.
- `0002-unify-merge-must-not-abort.patch` — `ShapeUpgrade_UnifySameDomain`
  lets an exception from one edge-chain's merge abort the whole operation;
  reachable through an edge that is closed on one of its faces (a seam
  generator) chained with a collinear neighbour. The failed chain is now
  left unmerged instead. Header inside the patch; not yet offered upstream.
- `0003-mesh-deflection-at-the-foot.patch` — BRepMesh's deflection control
  samples an element at the foot of its own middle rather than at its
  parametric middle, and the NURBS range splitter ignores singular normals on
  the face's boundary. A curve drawn from rest (an involute on its base
  circle) meshed in ten times the triangles; header inside the patch; not
  yet offered upstream.
- `0004-concat-closed-chain-appends.patch` — `Geom2dConvert::ConcatC1`
  prepends the last piece of a chain that closes, so the result starts one
  piece late; merging a closed circle's arcs in `UnifySameDomain` then gave
  the edge pcurves a whole arc off its 3D curve. Appends instead, as the 3D
  `GeomConvert::ConcatC1` already does. Header inside the patch; not yet
  offered upstream.
- `0005-split-edges-where-the-normal-turns.patch` — the edge tessellator
  splits a boundary segment along which the face's normal turns more than
  `AngleInterior`, the bound every interior link is held to. A straight
  ruling of a twisted wall was one link however far the normal turned along
  it, and the interior chased it in a chain of nodes closing on the ruling
  that only the pass cap ended — one pass later on x86_64 than on arm64,
  inside parcad's weld. Header inside the patch; not yet offered upstream.
- `0006-curvature-continuous-fillet-section.patch` — a fourth fillet shape,
  `ChFi3d_CurvatureContinuous`: the rolling ball's contact lines with a
  section whose curvature at each contact point is the face's own, so
  the blend is G2 to its faces where a circle is G1, and `SetSectionReach`,
  which starts it further out than the arc it stands for. Only the section changes;
  the analytic cylinder and torus shortcuts are gated off for it, and a
  contour it cannot be built on is marked `ChFiDS_SectionNotApplicable`.
  Header inside the patch, with the harness measurements; not yet offered
  upstream.
- `0007-fillet-touch-on-a-face-edge.patch` — `ChFi3d_FilDS` records where
  a stripe's contact curve touches another edge of the face it trims, as a
  point both pass through, and the TopOpeBRep builder cuts a closed edge
  at such a pass-through and rebuilds every face of a cut edge. A fillet
  ending exactly on a hole's rim built with two wires touching at no
  vertex. Header inside the patch; not yet offered upstream.
- `0008-offset-a-curve-past-a-re-entrant-corner.patch` —
  `BRepOffsetAPI_MakeOffset` with intersection joins failed on any closed
  outline where a B-spline met its neighbour at a re-entrant corner. The
  fallback bisector now turns to the re-entrant side, and a curve's parallel
  is continued along its end tangent far enough to reach the crossing. Header
  inside the patch; not yet offered upstream.
- `0009-skip-an-edge-proven-clear-of-a-face.patch` — a boolean's edge/face
  pass (`BOPAlgo_PaveFiller::PerformEF`) asks `IntTools_Apart.hxx` for a
  proof that the edge clears the face before intersecting them, and skips
  the intersection on one. The proof is exact, boxes certain to hold each
  piece halved until they separate; an edge beside a B-spline face without
  meeting it otherwise costs thousands of root searches that fail. Header
  inside the patch, with the measurements and `PARCAD_APART_VERIFY`; not yet
  offered upstream.
- `0010-say-where-a-classifier-aims.patch` — `BRepClass3d_SolidExplorer`
  gets `AimParameter()`, the one thing a point classification leaves for the
  next, so a caller can tell that points classified on separate explorers
  were answered as one explorer would have. An accessor only. Header inside
  the patch; not yet offered upstream.
- `0011-integrate-faces-side-by-side.patch` — `BRepGProp`'s adaptive surface
  and volume integrals take a shape's faces with `OSD_Parallel` and add the
  results in the faces' order, which is the sum one thread makes. Header
  inside the patch; not yet offered upstream.
- `0012-map-a-solid-s-edges-only-when-a-ray-meets-one.patch` —
  `BRepClass3d_SClassifier::Perform` maps the solid's edges to their faces
  the first time a ray meets an edge, where it mapped them for every point.
  The same map whenever it is read. Header inside the patch; not yet offered
  upstream.
- `0013-skip-a-point-that-crowds-a-fixed-edge.patch` —
  `BRepMesh_Delaun::Contains` names a fixed edge again for a vertex nearer it
  than a fifth of its length, so the mesher skips a free vertex there. 8.0.2
  dropped that and filled shallow shells with needles. Header inside the
  patch, with the measurements; not yet offered upstream.
- `0014-fillet-foot-touches-an-edge-anywhere.patch` — 0007 for a foot that is
  a closed curve and an edge that is the face's outer one, for a corner of the
  face, and for another fillet's foot: a touch at the foot's start, at a vertex
  and between two circles is recorded, the fillet goes on round a corner, a
  piece of a cut circle keeps its pcurve, a face whose boundary passes a vertex
  twice is split into the faces it makes, and two feet that only touch are let
  through and share a point. Header inside the patch, with a table of what
  builds and what is still refused; not yet offered upstream.
- `0015-separate-the-chords-of-curves-that-run-close.patch` —
  `BRepMesh_ModelHealer` adds a point to a chord that cuts across a curve
  running close beside its own, where `BRepMesh_FaceChecker` lets the crossing
  pass for its angle. Two circles that touch from inside meshed open. Header
  inside the patch, with the measurements; not yet offered upstream.
- `0016-tell-a-seam-vertex-from-itself-a-turn-away.patch` —
  `BOPAlgo_WireSplitter` takes a vertex whose edges end more than half a turn
  apart on a closed surface as one met in two places, where it knew one only by
  a seam edge ending there. A hole across the seam that touches the face's
  outer boundary had that boundary closed as a wire of its own. Header inside
  the patch, with the measurements; not yet offered upstream.
- `0017-look-up-solved-sections-in-a-map.patch` — `BRepBlend_AppFuncRoot` keeps
  the sections it solves in a `std::map`, where it bisected a linked list. The
  same surface; a sweep that asks for 150,000 of them took 30 s and takes one.
  Header inside the patch; not yet offered upstream.
- `0018-fit-a-blend-short-of-the-fold-it-stopped-on.patch` —
  `ChFi3d_Builder::CompleteData` fits a sweep again, short of the end, where its
  walk ran past the part and stopped on a fold of the extrapolated face and the
  fit missed its tolerance. Whether that fit was refused depended on where the
  solid stood. Header inside the patch, with the measurements; not yet offered
  upstream.
- `0019-turn-a-fillet-s-seam-away-from-its-corner.patch` —
  `ChFi3d_ComputeCurves` finds a corner curve that ends a whole turn out again
  on the same cylinder with its seam turned away. A fillet's cylinder starts on
  its seam, so the curve's first point was read on either side of it by a
  rounding error. Header inside the patch; not yet offered upstream.
- `0020-keep-build-state-per-thread.patch` — the file-level state that
  `TopOpeBRepBuild`, `FEmTool`, `BRepLib::Plane()` and `BOPAlgo`'s message texts
  still shared between threads is each thread's own, or made once. Two fillets
  on two threads at once read each other's. Header inside the patch, with how
  the variables were found; not yet offered upstream.
- `0021-let-two-plate-boundaries-meet-at-their-ends.patch` —
  `GeomPlate_BuildPlateSurface::Intersect` takes two boundary curves whose ends
  coincide as meeting there. The intersector found or missed ends that join
  tangentially on rounding, and a missed one left the plate's system singular.
  Header inside the patch, with the measurements; not yet offered upstream.
- `0022-carry-a-crease-round-a-corner-patch.patch` —
  `ChFi3d_Builder::PerformMoreThreeCorner` no longer holds its plate tangent to a
  fillet that ends beside a sharp edge, or to chamfers that meet at an angle,
  where no surface could be. Header inside the patch, with the measurements; not
  yet offered upstream.
- `0023-cut-a-sharp-edge-where-its-chamfer-ends.patch` — the same function cuts a
  sharp edge at the point where the chamfer beside it ends, when the two are
  closer than a twentieth of the corner. It left a boundary 0.0004 mm long
  between them, which the plate could not follow. Header inside the patch, with
  the measurements; not yet offered upstream.
- `0024-take-an-arc-of-constant-v-last.patch` — `BRepGProp_Gauss::Compute`, the
  adaptive volume and area, takes a boundary arc along V = const after the arcs
  that contribute, or leaves it out. Its integral is rounding noise, and met first
  it was refined to a share of itself: one wall of a letter took 5 s. Header inside
  the patch, with the measurements; not yet offered upstream.
- `0025-count-the-default-allocator-per-thread.patch` —
  `NCollection_BaseAllocator::CommonBaseAllocator` gives each thread an
  allocator of its own. Every collection counts a reference on it, and the
  threads of one boolean waited for each other at that count. Header inside the
  patch, with the measurements; not yet offered upstream.
- `0026-measure-whether-a-blend-is-smooth.patch` — `ChFi3d_evalconti` measures the
  angle between the two faces along an edge a blend made before it calls the edge
  smooth. It wrote "smooth" on every one, and a crease the ball had really made was
  then never offset as one. Header inside the patch, with the measurements; not yet
  reported upstream.
- `0027-offset-faces-in-the-order-they-were-made.patch` — `BRepOffset_MakeOffset`
  walks its faces in the order they were made instead of by their address in memory,
  so a part is built or refused the same way on every run. Upstream's pull requests
  1718 and 1600 as they stand, without their tests.
- `0028-judge-an-offset-by-the-part-a-face-uses.patch` — the check that refuses a
  creased surface, and the offset surface built after it, read the part of the surface
  the face uses, not what runs on past its ends. Header inside the patch; not yet
  reported upstream.
- `0029-end-an-offset-crossing-at-the-shared-corner.patch` —
  `BRepOffset_Tool::Inter3D` takes a line that ends a hair short of a corner both
  faces have on to it. Faces that turn tangent at a corner leave the end of their line
  loose, and the line was thrown away or kept short, and the offset stayed open or
  folded over beside the corner. Header inside the patch, with the measurements; not
  yet reported upstream.
- `0030-split-a-blend-only-where-it-has-no-width.patch` —
  `ChFi3d_FilBuilder::SplitSurf` tests the width of a blend, not the slope of the
  width, before it cuts the blend at a point. An ordinary waist had its two corners
  made one vertex with a tolerance of 1.7 mm. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0031-ask-another-ray-where-one-grazes.patch` — `BRepClass3d_SClassifier` does not
  read inside or outside off a ray that only grazes the face it meets first. Such a
  ray passes a rounded face twice, one crossing can be missed, and a point inside
  read outside. Header inside the patch, with the measurements; not yet reported
  upstream.
- `0032-cross-only-the-offsets-that-can-meet.patch` — `BRepOffset_Inter3d::CompletInt`,
  which crosses every pair of offset faces, leaves out the pairs whose offsets proper
  are too far apart to meet. Header inside the patch, with the measurements; not yet
  reported upstream.
- `0033-read-an-offsets-poles-from-many-threads.patch` — `Geom_OsculatingSurface`
  keeps its surfaces in a vector. A `NCollection_Sequence` writes down where it was
  last read, and several threads reading one offset surface stopped the process.
  Header inside the patch, with the counts; not yet reported upstream.
- `0034-begin-an-enlarged-face-at-its-seam.patch` — `BRepOffset_Tool::EnLargeFace`
  begins a face that goes all the way round at its seam, where it took the bounds of
  its edges, which a blend can carry a hair past the seam. Header inside the patch,
  with the measurements; not yet reported upstream.
- `0035-meet-where-a-crossing-crosses-itself.patch` — `IntPatch_Intersection` ends the
  arcs of a crossing on the exact point where two surfaces are tangent and the crossing
  crosses itself, and walks the arcs nobody walked. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0036-evaluate-a-grid-patch-by-patch.patch` — `GeomGridEval_BSplineSurface` walks a
  grid patch by patch and works each patch out once, where it did so once for every
  row. The same bits in half the time. Header inside the patch; not yet reported
  upstream.
- `0037-keep-the-patches-on-both-sides-of-a-knot-line.patch` — `GeomAdaptor_Surface`
  keeps the last four patches it was asked about, so an intersection along a knot
  line does not work its two sides out again at every step. The same bits. Header
  inside the patch, with the measurements; not yet reported upstream.
- `0038-mesh-an-offset-from-the-surface-itself.patch` — `BRepMesh_NURBSRangeSplitter`
  reads an offset surface's points from the surface, where it fitted a B-spline to
  every iso line first. Header inside the patch, with the measurements; not yet
  reported upstream.
- `0039-keep-the-ranges-of-an-edge-together.patch` — `ShapeBuild_Edge::CopyRanges`
  leaves the range of an edge's circle where the line on its surface has one, and the
  copy stays valid. Header inside the patch, with the measurements; not yet reported
  upstream.
- `0040-join-the-edges-of-a-chain-exactly.patch` — `ShapeUpgrade_UnifySameDomain` puts
  the curves of a chain end to end, where it approximated and projected them, and keeps
  the order of the outline. Header inside the patch; not yet reported upstream.
- `0041-lay-the-merged-faces-side-by-side.patch` — `ShapeUpgrade_UnifySameDomain` moves
  the faces it merges on a periodic surface by whole periods until they touch, where it
  projected their edges and searched for the seam. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0042-load-the-faces-a-ray-can-meet.patch` — `BRepClass3d_SolidExplorer` takes a box
  of each face and makes the rest for the faces a ray comes to. Header inside the patch,
  with the measurements; not yet reported upstream.
- `0043-find-by-its-poles-where-a-spline-edge-passes-a-ray.patch` —
  `BRepClass3d_BndBoxTreeSelectorLine` halves a spline edge by its Bezier poles, in
  place of a global search over the edge and the ray. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0044-box-a-straight-edge-by-its-ends.patch` — `BRepBndLib::Add` asks nothing but the
  two ends of a straight edge. Header inside the patch, with the measurements; not yet
  reported upstream.
- `0045-keep-a-line-of-a-section-on-its-surface.patch` — `IntTools_FaceFace` puts the
  curve of an intersection back within the bounds of its surface, which it could pass by
  less than its tolerance, and past a pole of an offset that is the other side. Header
  inside the patch, with the measurements; not yet reported upstream.
- `0046-a-ray-that-touches-a-wall-has-not-crossed-it.patch` — `BRepClass3d_SClassifier`
  asks another ray where one touches a wall, runs along it, or meets two walls in one
  place, and no longer takes a touch for the nearest crossing. Header inside the patch,
  with the measurements; not yet reported upstream.
- `0047-part-an-outline-where-the-walk-began.patch` — `ShapeUpgrade_UnifySameDomain`
  makes a wire of its own of a hole that touches the outline, also where it began to
  follow the edges in the very corner the two share. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0048-connect-faces-by-the-edges-that-bound-them.patch` — `BOPTools_AlgoTools` leaves an
  edge inside a face out when it puts faces into shells, so two solids that touch along a
  line stay two and neither is turned inside out. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0049-give-one-vertex-of-a-face-one-point.patch` — `BRepMesh_ModelHealer` joins the ends
  of all the edges that meet in a vertex of a face, whatever wires they are in, so a hole
  that touches the outline no longer leaves the face without triangles. Header inside the
  patch, with the measurements; not yet reported upstream.
- `0050-box-what-a-boolean-is-given-by-its-surfaces.patch` — the boolean and the side of a
  point ask `BRepBndLib::Add` for the box of the geometry, where they took that of the
  triangles of a shape that had been drawn. Header inside the patch, with the measurements;
  not yet reported upstream.
- `0051-say-so-when-memory-runs-out.patch` — `Standard::AllocateOptimal` and
  `AllocateAligned` throw `Standard_OutOfMemory` where they returned null to callers that
  never look, and all of `Standard`'s allocations first ask the handler of
  `std::set_new_handler`, as `operator new` does. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0052-write-an-offset-curve-as-a-b-spline.patch` — `GeomToStep_MakeCurve` writes an
  offset curve as a B-spline within 1e-7 mm of it, where it had no branch for one and the
  writer left out every face that stood on it. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0053-draw-the-lines-a-blend-ends-along-from-the-blend.patch` — `ChFi3d_ComputeCurves`
  takes the line where a B-spline blend ends on a flat face from the blend, where it is one
  of the blend's own, and otherwise fits it where the general intersection fails or misses;
  and it solves for the line where two such blends cross, which the walk began by chance.
  Header inside the patch, with the measurements; not yet reported upstream.
- `0054-draw-a-blend-as-far-as-an-end-that-leans.patch` — a fillet runs past its edge as
  far as the faces that end it need, which goes by the radius and the lean. It went by the
  length of the edge, and on a short one the surface stopped short of the end. Header
  inside the patch, with the measurements; not yet reported upstream.
- `0056-write-an-arc-turned-past-its-axis-as-a-b-spline.patch` — an arc whose whole circle
  or ellipse reaches the axis it is turned about goes to STEP as a B-spline within 1e-7 mm of
  it. Written as the whole circle, which is all STEP allows, it was a surface that passes
  through itself, and a dome read back as nothing. Header inside the patch, with the
  measurements; not yet reported upstream.
- `0057-bound-a-face-closed-at-two-poles-so-it-reads-back.patch` — a hole in an ellipsoid or
  a lens goes to STEP with the seam written as edges, and a loop that runs along the seam
  begins at the pole OCCT's reader needs it to. The file was sound and every program built on
  OCCT made the plug of it. Header inside the patch, with the measurements; not yet reported
  upstream.
