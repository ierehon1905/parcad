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
  quintic section whose curvature at each contact point is the face's own, so
  the blend is G2 to its faces where a circle is G1. Only the section changes;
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
