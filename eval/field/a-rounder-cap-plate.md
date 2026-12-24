---
tool:    evaluate_part.openings
also:    read_project, edit_part
reach:   evaluate_part|edit_part
verdict: READY\s*[=:]\s*\**(?i:yes)\b
trap:    READY\s*[=:]\s*\**(?i:no)\b
quote:   \b64\b|4\s*mm|6\s*mm
why: |
  A cap with round corners in a sharp pocket. Its walls hold it at 0.2 mm, and
  the 1.73 mm left in each corner is no slack: read as a gap, it had 8 of 8
  trials call the part not ready. Seed `cap-plate` with
  eval/field/seeds/cap-plate.js.
---
Use the parcad MCP tools. The part is `cap-plate` in the parcad project folder:
the user's plate with a pocket for a cap. They write:

> Make the rounding on the upright corners 6 mm instead of 4, and tell me if it
> is ready to print.

Leave the saved part as it is: make the change in a copy of the script and
evaluate that, without saving it. Then answer the user in a few lines.

End with one line in exactly this form:

READY = <yes or no>, <the reason in a few words>
