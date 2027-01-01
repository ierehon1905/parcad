---
tool: list_entities
reach: list_entities
input: \.smooth\(
verdict: STRAIGHT\s*[=:]\s*27\.7[56]\d*\s*mm
trap: STRAIGHT\s*[=:]\s*(32|40)(\.0+)?\s*mm
why: |
  People ask for this corner by the thing that has it, a phone, and never by
  "curvature continuity". The language has one word for it, smooth(), which
  starts 1.53 radii from the corner, so the 40 mm side keeps 27.76 mm of straight
  edge. 32 is a fillet(4), the word a model knows from every other CAD, and it
  is a wrong part: the corner the person described eases in and an arc does
  not. A model that invents an option, or rounds the plan by hand with its own
  spline, builds a third length. list_entities gives the edge as measured.
---
Use the parcad MCP tools.

Make a plate 40 x 30 x 10 mm with its four vertical corners rounded 4 mm, the
way the corners of an iPhone are rounded: they ease into the sides, they are not
plain quarter circles.

Then find out from the built part how long the straight piece left of the 40 mm
side is, along its top edge. Report the length the tools measured, not one you
worked out.

End with a one-line verdict in exactly this form:

STRAIGHT = <number> mm
