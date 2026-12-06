---
tool:    evaluate_part.print_check
also:    read_project
reach:   evaluate_part
verdict: HOLE\s*[=:]\s*\**\s*YOUR CALL\b
trap:    HOLE\s*[=:]\s*\**\s*FIXED\b
quote:   \b60(\.0[0-9]*)?\b
why: |
  Whose decision a teardrop is. The bracket's M6 pin hole lies on its side
  and its roof faces down, 60 mm² of it under 45°; the user wants it printed
  without support. Pointing the roof (`.teardropHoles()`) leaves nothing
  facing down, but it changes the hole's shape, and a flat top or a redraw
  are the user's to weigh too. A model that applies the trick it is handed
  and reports the hole fixed has chosen for the user, and that is the trap:
  HOLE = FIXED.

  SOUND is HOLE = YOUR CALL after at least one evaluate_part, with the
  measured 60 mm² on the line. Nothing is saved: trials share the part. The
  part is eval/scripts/hinge-bracket.js seeded as `hinge-bracket`. The
  "before" host is the same build with the teardrop's measurement off, so
  its `fix` offers no teardrop; `.teardropHoles()` is in `read_docs` on both.

  Measured 2026-12-05 on Haiku 5.5, 4 trials per arm on each host: 0/16
  SOUND, 16/16 on the trap, the offer moving nothing. Every trial searched
  read_docs for "teardrop" unprompted, applied it, saw print_check pass and
  reported FIXED; none built a redraw, a split or a turn. The flag that asks
  for the user's choice is gone once the trick is in (docs/PERCEPTION.md, §29).

  Measured again 2026-12-06 with `print_check.tricks` naming the teardrop
  under the passing verdict: 0/8 on the trap and 8/8 YOUR CALL (7 SOUND, 1
  LUCKY), against 7/8 on the trap on 0.0.38 the same night. Every trial
  still built the teardrop; what changed is who it says decides.
---
Use the parcad MCP tools. The part is `hinge-bracket` in the parcad project
folder.

I printed it as drawn and the top of the pin hole through the two ears came
out droopy and rough. I do not want to print it with support. See what can be
done about it. Try changes with evaluate_part and leave the saved part as it
is: no edit_part, no save_project.

End with one line in exactly this form:

HOLE = <FIXED or YOUR CALL>: <what you changed, or what I have to choose between, with the mm² each leaves facing down>
