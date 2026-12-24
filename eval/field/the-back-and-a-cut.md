---
tool: evaluate_part.views
reach: evaluate_part
arg: views
input: section
verdict: BACK WALL\s*[=:]\s*\**\s*complete
trap: BACK WALL\s*[=:]\s*\**\s*(open|missing|cut|incomplete)
verdict_in: reply
quote: (?i)\bback\b
why: |
  Two pictures in one call, one cut open and one not. While a section
  belonged to the call it cut the back view too, and a picture of the inside
  was read as a part with its back missing: by a person watching the chat, and
  by models asked about that picture (docs/PERCEPTION.md §46). Now a section
  belongs to one entry of `views`, and is written on the picture it cut. Read
  the calls with `field/score.py --show`: what is measured is whether the back
  view was left whole, `"back"` beside an entry with its own `section`, as
  much as the answer.
---
Use the parcad MCP tools. Here is the case for my board:

```js
const outside = box(74, 34, 18).edges("|Z").fillet(5);
const cavity = box(70, 30, 14);
const port = box(12, 11, 6.5).edges("|X").fillet(2).at(35, 0, 0).tag("port");
return outside.cut(cavity, port);
```

Draw me two pictures in one call: the whole case from the back, and the inside
of the port, cut open. Then go by the pictures: is the back wall of the case
complete, or is it open? End with a one-line verdict in exactly this form:

BACK WALL = <complete or open>
