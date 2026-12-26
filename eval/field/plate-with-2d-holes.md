---
tool:    read_docs, evaluate_part
reach:   read_docs, evaluate_part
input:   holes\s*:
verdict: VOLUME\s*=\s*8971\.68\d*\s*mm
trap:    VOLUME\s*=\s*9600
quote:   8971\.68
why:     |
  Phase 4A.1 introduces 2D regions with holes via `extrude({ outer, holes }, h)`.
  Tests whether models discover the `{ outer, holes }` signature from `read_docs`
  and build a perforated plate in one extrusion call (no 3D `.cut()`), reporting
  the exact measured volume `8971.681 mm³`.
---
Use the parcad MCP tools. Build a 60 × 40 × 4 mm rectangular plate centred at
the origin in XY (from -30..30 in X and -20..20 in Y) with two Ø10 mm circular
through-holes centred at (-15, 0) and (+15, 0).

Constraint: cut both holes in 2D inside a single `extrude(...)` call — do NOT
use 3D `.cut(...)` or `cut(...)`. Look up the exact `extrude` syntax with
`read_docs`, evaluate the script with `evaluate_part`, and confirm it builds
cleanly as one solid.

End with one line in exactly this form (using the volume measured by parcad):

VOLUME = <volume> mm³
