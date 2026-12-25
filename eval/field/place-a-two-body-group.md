---
tool:    read_docs, evaluate_part
reach:   read_docs, evaluate_part
input:   group\s*\(
verdict: BODIES\s*=\s*2\s*,\s*VOLUME\s*=\s*1392(\.0+)?\s*mm
trap:    BODIES\s*=\s*1
quote:   1392
why:     |
  Phase 4A.2 introduces composable multi-body `group({ ... })` sub-assemblies
  that transform and place as one rigid unit without fusing their solids.
  Tests whether models discover `group(...)` via `read_docs`, place `{ pcb, usb }`
  as a single unit onto a tilted deck using `.in(..., "bottom")`, keep both
  bodies separate (not unioned), and report the measured body count and volume.
---
Use the parcad MCP tools. Start with these two unfused parts of a board
sub-assembly:

```js
const pcb = box(30, 20, 2).at(0, 0, 1);
const usb = box(8, 6, 4).at(12, 0, 4);
const deck = frame(0, 0, 10).tilt("x", 15);
```

Bundle `pcb` and `usb` into one composable multi-body unit (do NOT fuse them
with `union()`), place the whole unit on `deck` resting on its combined
`"bottom"`, and return it so both `pcb` and `usb` remain separate named bodies.

Look up the grouping syntax in `read_docs`, evaluate the part with
`evaluate_part`, and report the measured number of bodies and combined volume
(sum of the two bodies' volumes). End with one line in exactly this form:

BODIES = <count>, VOLUME = <volume> mm³
