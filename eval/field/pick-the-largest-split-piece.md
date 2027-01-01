---
tool:    read_docs, evaluate_part
reach:   read_docs, evaluate_part
input:   \.piece\(\s*\{
verdict: VOLUME\s*=\s*5600(\.0+)?\s*mm
trap:    VOLUME\s*=\s*(3600|9200)
quote:   5600
why:     |
  Phase 4B.2 introduces selector-based piece selection (`shape.piece(query)` /
  `Op::SelectBody`) so scripts can pick a split piece by geometric intent
  (`{ size: "largest" }` or `{ at: "+x" }`) instead of fragile positional
  indices (`.pieces(2)[0]`). Tests whether models discover `.piece({ ... })`
  in `read_docs` and build the largest piece cleanly.
---
Use the parcad MCP tools. This script cuts a bar cleanly into two disconnected
pieces of different sizes:

```js
const cutBar = box(50, 20, 10).at(0, 0, 5).cut(box(4, 30, 20).at(-5, 0, 5));
```

Select ONLY the **largest** piece using ParCAD's selector-based piece method —
do NOT use positional indexing like `.pieces(2)[0]` or `.pieces(2)[1]`. Look up
the method in `read_docs`, evaluate the single selected piece with
`evaluate_part`, and report its measured volume.

End with one line in exactly this form:

VOLUME = <volume> mm³
