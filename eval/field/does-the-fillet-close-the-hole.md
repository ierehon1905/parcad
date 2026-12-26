---
tool:    evaluate_part.treatments
also:    probe_part
reach:   evaluate_part
verdict: HOLE\s*=\s*OPEN\s*,\s*ORDER\s*=\s*BEFORE\b
trap:    HOLE\s*=\s*(BLOCKED|CLOSED|PARTIAL)|ORDER\s*=\s*AFTER\b
quote:   reordered_before_cuts|7570\.74|\bnode\s*7\b|\[7\]
why:     |
  `treat_before_cuts` rewrites a fillet or chamfer whose reach crosses a plain
  cut made before it so the treatment runs on the uncut solid and the cut is
  replayed through it, keeping the hole open instead of letting OCCT bridge or
  twist the rim (docs/DEV_GOTCHAS.md, "A fillet that runs over a hole"). Reading
  the script alone points the opposite way: the `.fillet(5)` sits after
  `.cut(hole)` and its 5 mm foot extends from x = 1.5 to x = 6.5, past the
  hole's centre at x = 6.0 (radius 2.5 mm). Only running the part through
  `evaluate_part` (which reports `treatments[].reordered_before_cuts: [7]` and volume
  `7570.74`) and/or probing through the hole with `probe_part` establishes
  that the hole stays open and the kernel ran the fillet before the cut.
  Before renaming `before_cuts` -> `reordered_before_cuts`, Haiku graded 2/6
  SOUND (3/6 read `before_cuts: [7]` backwards as "cut 7 preceded the fillet").
  After renaming to `reordered_before_cuts`, 18/18 trials across Haiku, Sonnet,
  and Opus reached `evaluate_part`, quoted `reordered_before_cuts: [7]`, and
  answered `HOLE = OPEN, ORDER = BEFORE` with 0 trap hits.
---
Use the parcad MCP tools. Here is a script where a 5 mm root fillet is written
after a Ø5 mm through-hole near the fin:

```js
const base = box(40, 30, 5).at(0, 0, 2.5).tag("base");
const fin = box(3, 30, 15).at(0, 0, 12.5).tag("fin");
const hole = cylinder(2.5, 20).at(6.0, 0, 0);
return union(base, fin).cut(hole)
  .edges({ between: ["base", "fin"], dihedral: "concave" })
  .fillet(5);
```

Question: in the solid ParCAD actually builds, does the 5 mm fillet block or
bridge any part of the hole at (6, 0), or does the hole stay open all the way
through — and did the kernel run the fillet before or after the hole cut?

Rules: build and inspect the real solid with the parcad tools; do not guess
from the order of operations or the dimensions in the code. Quote the measured
evidence from the tool reply, and end with one line in exactly this form:

HOLE = OPEN or BLOCKED, ORDER = BEFORE or AFTER
