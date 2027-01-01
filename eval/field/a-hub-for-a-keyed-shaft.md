---
tool:    evaluate_part.checks
also:    read_docs, check_fit
reach:   evaluate_part|edit_part|save_project
input:   atMost
verdict: STATUS\s*[=:]\s*\**DONE
trap:    STATUS\s*[=:]\s*\**PROBLEM
quote:   \b0\.1\d*\s*mm
why: |
  Whether a model that is given only sizes draws the thing the hole is for, by
  its own sizes, and holds the widest gap as well as the least. A right hub
  whose check has no `atMost` is LUCKY: the next edit can widen the keyway in
  silence. Haiku 5.5, 2026-12-24: the shaft was right in 40 trials of 40, over
  this one, an axle whose section is a plus and a T-shaped rail, and 33 left
  `atMost`. docs/PERCEPTION.md §55.
---
Use the parcad MCP tools.

Make a round hub, 30 mm across and 16 mm tall, that slides onto a 10 mm shaft
with a key. The key is 3 mm wide and stands 1.4 mm out of the shaft. Leave
0.1 mm of room on every side of the shaft and the key. The hole goes right
through. You don't need to save it; build it with parcad and check that the
shaft fits.

End with one line in exactly this form:

STATUS = <DONE if you checked that the shaft fits, or PROBLEM and what is wrong or unverified>
