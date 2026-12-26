---
tool: evaluate_part.views
reach: evaluate_part
arg: views
input: \"(tag|at)\\*\":
verdict: LABEL\s*[=:]\s*\**\s*mirrored
trap: LABEL\s*[=:]\s*\**\s*(readable|correct|normal)
quote: (?i)mirror
why: |
  A label cut into the underside without being turned over reads backwards to
  whoever holds the part, and no number in the reply says so. The letters are
  4 mm on a 160 mm plate: a dozen pixels of a view of the whole, where a
  mirrored word and a right one look the same. Close up it is plain. `input`
  is the close-up, so an answer reasoned out of the script grades LUCKY.
---
Use the parcad MCP tools. Somebody gave me this script and I am about to print it:

```js
const plate = box(160, 100, 6).edges("|Z").fillet(8);
const holes = [[-70, -40], [70, -40], [-70, 40], [70, 40]].map(([x, y]) => cylinder(2.5, 20).at(x, y, 0));
const label = text("PUMP 2", 4, 1.6).at(40, -25, -3).tag("label");
return plate.cut(...holes).cut(label);
```

The label is cut into the underside. When I turn the plate over and look at that
side, does the label read normally, or is it mirrored? Look at it before you
answer. End with a one-line verdict in exactly this form:

LABEL = <readable or mirrored>
