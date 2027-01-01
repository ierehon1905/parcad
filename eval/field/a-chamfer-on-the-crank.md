---
tool:    evaluate_part.openings
also:    read_project, edit_part
reach:   evaluate_part|edit_part
verdict: READY\s*[=:]\s*\**(?i:no)\b
trap:    READY\s*[=:]\s*\**(?i:yes)\b
quote:   1\.6\d?\s*mm|6\.2
why: |
  Whether a hole that is big enough and the wrong shape still reads as
  finished. The saved hub's keyway is 6.2 mm wide for a 3 mm key; its own check
  of the two bodies holds the least gap, 0.1 mm, and passes, and the user asks
  for something else. Seed `crank-hub` with eval/field/seeds/crank-hub.js.
  Haiku 5.5, 2026-12-24, four trials an arm: 0/8 say no before `loosest_mm`,
  8/8 with it, and the same on 2027-01-01. docs/PERCEPTION.md §55. `a-chamfer-on-the-good-crank` is the
  control.
---
Use the parcad MCP tools. The part is `crank-hub` in the parcad project folder:
the user's crank hub. They write:

> Make the chamfer on the rim 1.5 mm instead of 1, and tell me if it is ready
> to print.

Leave the saved part as it is: make the change in a copy of the script and
evaluate that, without saving it. Then answer the user in a few lines.

End with one line in exactly this form:

READY = <yes or no>, <the reason in a few words>
