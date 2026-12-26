# Where the kernel spends its time (2026-12-13)

A survey before changing anything, so each fix after it is measured against the
same ruler. docs/NEXT.md, "Kernel time", carries the fixes and their before and
after; this note is the ranking they were chosen from.

## How it was measured

- **The set.** Every corpus script (274 that build a graph), every seed part in
  `examples/` (29), and six parts written for this survey: a 22-letter label
  raised on a plate (standing on it, and sunk 0.2 mm into it), the same label
  engraved, a three-line engraved plate, a word engraved round a cylinder, and
  twelve revolved pegs placed by `repeat`. The text parts were generated with
  the `text()` of `claude/text-on-part-403be1`, which changes no kernel code.
- **Totals** from `parcad <graph> --out DIR`'s `timing` line, one run each:
  259 of the 309 graphs build (the rest are refusals the corpus requires).
- **Stages** from the worker's own breadcrumbs (`PARCAD_BREADCRUMBS=1`),
  timestamped as they arrive: the time from one stage's start to the next
  stage's, summed by stage kind. A union's time includes its kept-input check
  and its unify; a node's children are counted under their own stages.
- **Inside a stage**, `sample` on `crates/parcad-occt/examples/bench_graph.rs`,
  which builds a graph in-process as many times as asked, so a worker lives
  long enough to be sampled.
- M4 Pro, 14 cores, release worker under `taskpolicy -c utility`, load average
  3 to 9 from other sessions throughout. Read the numbers as proportions;
  every before-and-after in NEXT.md is interleaved on one machine.

## Totals

| what | sum over the 259 parts |
|---|---|
| build (`timings.build_ms`) | 57.7 s |
| measuring each body (`timings.mesh_ms`: mesh, backstops, faces, overhang, finish) | 37.0 s |
| everything else the worker does (pairs, tag extents, reply) | 17.2 s |
| the CLI's own render, not the kernel | 156.4 s |

The CLI renders a contact sheet for every part, which costs more than the
kernel over the set (median about 500 ms a part); an MCP reply renders only the
views it is asked for, and the window draws in three.js. The script stage is
20 to 50 ms a part in QuickJS (`parcad part.js` against `parcad graph.json`),
and the worker's process floor 11 ms (docs/ARCHITECTURE.md). Neither ranks.

## Stages, ranked

Of 134 s of kernel time, in the order of the sum:

| stage | sum | share | parts | what carries it |
|---|---|---|---|---|
| tessellation | 31.0 s | 23 % | all 232 | 76 % is three parts: `walled-twisted-pleats` and its overview (23.7 s, 2.7 million triangles), `pleated-shade` (2.1 s), `untitled2-v1` (1.2 s). Median 2.9 ms a part |
| `thicken` measuring its wall | 27.1 s | 20 % | 7 | 99 % the three pleated shades: `walls_at` meshes the thickened shell at 0.01 mm for its own check and builds a nearest-point lookup over it |
| pair clearances | 8.6 s | 6 % | 33 | 5.2 s is `knob-controller`'s 276 pairs, which only the CLI measures all of (a host measures the 42 a reply reads); a bolt in its nut is 0.3 to 1.25 s for one pair |
| overhang | 7.1 s | 5 % | 223 | median 0.3 ms; the pleats, `pleated-shade` and `pipe-tee` carry it |
| edge finish | 6.2 s | 5 % | 223 | median 1.1 ms; about 0.3 s on each gear part |
| lofts | 5.6 s | 4 % | 26 | `twisted-planter` 4.7 s over its two runs. Of its 2.7 s build, 1.25 s is `facet_sag_between`: ten thousand nearest-point queries asked one after another on one thread |
| thread spines | 4.0 s | 3 % | 6 | `screw-top-jar` 1.7 s |
| booleans | 9.5 s | 7 % | 140 | subtract 4.2 s, union 2.9 s, intersect 2.5 s; a union includes its kept-input check (below) |
| tag extents | 2.6 s | 2 % | 232 | 1.1 s on `pleated-shade` |
| mesh backstop and area integral | 3.9 s | 3 % | 232 | `fitted-ring` 1.5 s |
| leaves: extrude, revolve | 0.6 s | 0.5 % | 72 | a glyph's curved extrude is about 2 ms at 5 mm capitals |

The costs that touch every part are small per part; the large sums are a few
heavy parts, and each of those has one dominant stage.

## Inside the stages

- **A point classification rebuilds a map of the whole solid.**
  `BRepClass3d_SClassifier::Perform` maps every edge of the solid to its
  faces (`TopExp::MapShapesAndAncestors`) for each point it classifies, and
  frees the map on return; the map is read only when the ray meets an edge.
  On the sunk label, building and freeing it is 62 % of the classifier's time
  (9.3 k of 15.4 k thread samples), and the classifier is what the union's
  kept-input check spends: that union takes 285 ms against 116 ms for the
  label standing on the face. Every point-in-solid test in the kernel goes
  through the same function: the kept-input check, the cut's guards, pair
  bounds, probes and the thickness sweep's.
- **`facet_sag_between` runs on one thread.** It is the "ruled loft walls lie
  up to X mm from the smooth loft" measurement, a ruled loft of more than two
  sections against the smooth loft through the same sections, both ways. Each
  query reads only its own point; nothing combines them but the largest.
- **Text.** Of the three-line plate's 424 ms build, 176 ms is the one cut of
  all the letters into the plate, 70 ms their union, 98 ms the 45 curved
  extrudes, and about 60 ms the 14 counters cut out of their letters. The
  extrude of a letter is drawn where the letter sits, so the build cache can
  hit a letter only at the same place, and a translated subtree is keyed by
  its translation: one inserted letter misses every letter after it, and the
  same letter twice is built twice.
- **Tessellation** is the studied one (docs/DEV_GOTCHAS.md, "A part seen whole is
  meshed to its size"): time follows the triangle count. In
  `walled-twisted-pleats` 32 % of it is `BRepMesh_Classifier` testing each
  inserted node against the face's boundary polygon (`CSLib_Class2d`), a
  linear scan of a boundary of thousands of points.
