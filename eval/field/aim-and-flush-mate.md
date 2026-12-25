---
tool:    read_docs, evaluate_part
reach:   read_docs, evaluate_part
input:   flush\s*:\s*true
verdict: TOP_Z\s*=\s*6\.5(0+)?\s*mm
trap:    TOP_Z\s*=\s*(14|6\.0|5\.5|13\.5)
quote:   6\.5
why:     |
  Phase 4B.1 extends `mate(mine, target, { gap, turn, flush })` so coplanar
  same-direction mating (`flush: true`) and positive outward clearance (`gap`)
  work without manual frame flips or sign mistakes. Tests whether models find
  `{ flush: true, gap: 0.5 }` in `read_docs`, apply it to seat a button 0.5 mm
  proud of a panel's top face (z = 6.0 -> top at z = 6.5), and verify the
  measured `bounds_max[2]` via `evaluate_part`.
---
Use the parcad MCP tools. Start with this panel and button:

```js
const panel = box(60, 40, 6).at(0, 0, 3);
const button = cylinder(5, 8);
```

Use `.mate(...)` with its options object (do NOT manually flip frames or add
`.at(...)` offsets) to align `button.face("+z")` with `panel.face("+z")` facing
the **same** direction (flush), sitting **0.5 mm proud** above the panel's top
face. Return `{ panel, button }`.

Look up `.mate(...)`'s options in `read_docs`, evaluate `{ panel, button }`
with `evaluate_part`, and report the measured maximum Z coordinate of `button`.
End with one line in exactly this form:

TOP_Z = <z> mm
