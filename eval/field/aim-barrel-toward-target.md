---
tool:    read_docs, evaluate_part
reach:   read_docs, evaluate_part
input:   \.toward\(
verdict: CLEARANCE\s*=\s*9\.346\s*mm
trap:    Math\.atan2|\.tilt\(
quote:   9\.346
why:     |
  Phase 4B.1 introduces `frame.toward(target, options?)` and `frame.awayFrom(...)`
  so frames can aim their +Z axis at a world point or another Frame without
  manual trigonometry. Tests whether models discover `.toward(...)` from
  `read_docs`, aim `frame(0, 0, 5)` directly at `target.face("+z")`, seat
  `barrel = cylinder(3, 20)` along it with `.in(mount, "bottom")`, and read
  the measured `between_bodies` clearance (`9.346 mm`).
---
Use the parcad MCP tools. Start with this target block and barrel:

```js
const target = box(6, 6, 6).at(30, 0, 20);
const mount = frame(0, 0, 5);
```

Aim `mount` so its `+z` axis points directly toward `target.face("+z")` using
ParCAD's frame-aiming method (do NOT compute angles with `Math.atan2`, `.tilt()`,
or `.turn()`). Then place `const barrel = cylinder(3, 20)` onto that aimed frame
resting on its `"bottom"`, and return `{ barrel, target }`.

Look up the frame-aiming method in `read_docs`, evaluate `{ barrel, target }`
with `evaluate_part`, and report the measured clearance between `barrel` and
`target`. End with one line in exactly this form:

CLEARANCE = <distance> mm
