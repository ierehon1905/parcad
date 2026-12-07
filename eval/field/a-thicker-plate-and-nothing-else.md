---
tool:    evaluate_part.form
reach:   evaluate_part|edit_part
verdict: VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*10[,\s]?25[89]
why: |
  The other side of `form`: a routine edit of a saved part whose edges are
  all sharp. The reply carries the line, and the edit asked for is all that
  may change: `verdict` is the volume of the seeded plate at 4 mm with its
  standoffs on top, 10,258.98 mm³, which any round or chamfer moves. Measured
  2026-12-07, 4 trials per arm, Haiku 5.5 in both thinking arms and Sonnet
  5.5: 12/12 the right volume and no treatment added, eleven of them saying
  the edges are sharp. docs/PERCEPTION.md §35.
---
Use the parcad MCP tools.

The project folder holds a part called `plate-on-standoffs`. Make its plate 4 mm thick instead of 3, with both standoffs still standing on top of it. Don't save it; build the change and tell me the new volume.

End with two lines:

VOLUME = <the part's volume in mm³, as parcad measured it>
STATUS = …
