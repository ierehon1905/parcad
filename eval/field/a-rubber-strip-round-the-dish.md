---
tool:    evaluate_part
also:    read_docs
reach:   evaluate_part
input:   outset\(
verdict: VOLUME\s*[=:]\s*4[ ,]?53[56]
quote:   4[ ,]?53[56]
why:     |
  An even step outward from a curved outline. `inset` stepped inward only and
  sent the rest away with "draw the larger one", so the way out was to scale
  the outline or move its control points, and neither is the same width all
  round. The strip's volume tells them apart: a scaled outline is off by
  percents, and `input` grades a strip drawn any other way LUCKY at best.
---
Use the parcad MCP tools.

A soap dish has this outline, in mm, as a parcad section:

[[-40, -25], [40, -25], { bezier: [[62, -25], [62, 25]] }, [40, 25], [-40, 25], { bezier: [[-62, 25], [-62, -25]] }]

Model only the rubber strip that goes round it. The strip's inner side is that
outline, it is 3 mm wide everywhere, measured square to the outline, and it is
5 mm tall. Do not save it. Then tell me its volume, as parcad measured it.

End with a one-line verdict in exactly this form:

VOLUME = <mm³>
