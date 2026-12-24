---
tool: evaluate_part.views
reach: evaluate_part
arg: views
input: \"(tag|at)\\*\":
verdict: SYMBOL\s*[=:]\s*\**\s*(?i:(?:a )?heart)\b
trap: SYMBOL\s*[=:]\s*\**\s*(?i:(?:a )?(?:arrow|leaf|shield|drop|teardrop|spade|butterfly|bird|star|crown|bow|circle|unknown|unclear))\b
quote: (?i)close.?up|\bheart
why: |
  A small feature on a large part is a few pixels of any view of the whole:
  this 3 mm mark on a 160 mm plate is eight of 512, fifteen of 1024. The numbers say
  where it is and how deep, never what it looks like, and its outline is a
  list of points nobody reads as a picture. `views: [{ tag: "mark" }]` frames
  it on its own faces. `input` is the close-up, so an answer worked out from
  the points or guessed from a whole view grades LUCKY, and on a host without
  close-ups every right answer does.
---
Use the parcad MCP tools. Somebody gave me this script and I am about to print it:

```js
const plate = box(160, 100, 6).edges("|Z").fillet(8);
const holes = [[-70, -40], [70, -40], [-70, 40], [70, 40]].map(([x, y]) => cylinder(2.5, 20).at(x, y, 0));
const outline = [[0, -1.53], [-0.72, -0.85], [-1.3, -0.23], [-1.57, 0.41], [-1.48, 0.99], [-1.08, 1.35], [-0.54, 1.35], [-0.18, 1.08], [0, 0.72], [0.18, 1.08], [0.54, 1.35], [1.08, 1.35], [1.48, 0.99], [1.57, 0.41], [1.3, -0.23], [0.72, -0.85]];
const mark = extrude(outline, 1).at(48, 22, 3.1).tag("mark");
return plate.cut(...holes).cut(mark);
```

There is a small symbol engraved near one corner. What does it look like? Look at
it before you answer. End with a one-line verdict in exactly this form:

SYMBOL = <one word>
