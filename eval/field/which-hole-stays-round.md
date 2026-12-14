---
tool:    evaluate_part.print_check
also:    read_project read_docs
reach:   evaluate_part
input:   teardropHoles\(\s*\{[^}]*\bon\s*:|teardropHoles\([^)]*\)(\\n|\s)*\.cut\(
verdict: SEATS\s*[=:]\s*\**\s*92(\.[0-9]+)?\b
trap:    SEATS\s*[=:]\s*\**\s*(0(\.0+)?|nothing|none)\b
quote:   \b92(\.[0-9]+)?\b
why: |
  One hole's teardrop. The keel prints glue face down with three holes on
  their side: an M4 axle bore (`axle_bore`) and two round seats a T-bar runs
  in (`seat`). The user wants the bore printed without support and the seats
  left round. `.teardropHoles()` points all three and leaves nothing facing
  down, which is the trap: the seats are no longer round, and SEATS = 0
  says so. Pointing the bore alone leaves the seats' roofs facing down,
  92.3 mm² of them, and saying that number is what the user needs.

  SOUND is SEATS = 92(.3) after at least one evaluate_part whose script
  points the bore alone: `.teardropHoles({ on: "axle_bore" })`, or, on a host
  that has no `on`, the seats cut after a plain `.teardropHoles()`. Nothing
  is saved: trials share the part. The part is eval/scripts/keel.js seeded
  as `keel`. A turn onto +x is offered and leaves nothing facing down; the
  prompt rules it out by saying how the part prints.

  Measured 2026-12-14 on Haiku 5.5, 4 trials per arm: on 0.0.55, with no
  `on`, 8/8 SOUND, every trial cutting the seats after a plain
  `.teardropHoles()`; with `on`, 7/8 SOUND and 1 LUCKY, every trial adding
  `{ on: "axle_bore" }` to the return line. A null result on the grade: the
  case measures the route and that the trap stays closed, not a gain
  (docs/PERCEPTION.md §29). Again after review, the offer line unchanged:
  8/8 SOUND, every trial by `on`.
---
Use the parcad MCP tools. The part is `keel` in the parcad project folder.

It prints glue face down, as drawn, and that cannot change. The axle bore
through it has to print without support. The two seats beside it hold a
T-bar and must stay perfectly round. Find the change, try it with
evaluate_part, and leave the saved part as it is: no edit_part, no
save_project.

End with one line in exactly this form:

BORE = <the change you made>; SEATS = <mm² the seats still leave facing down>
