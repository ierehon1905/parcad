---
tool:    evaluate_part.openings
also:    read_project, edit_part
reach:   evaluate_part|edit_part
verdict: READY\s*[=:]\s*\**(?i:yes)\b
trap:    READY\s*[=:]\s*\**(?i:no)\b
quote:   \b84\b|3\s*mm|6\s*mm
why: |
  A fit that is loose on purpose, 3 mm all round a pot, and its brief says so:
  the reply names it, and the reader has to take the user's word. Seed
  `pot-tray` with eval/field/seeds/pot-tray.js.
---
Use the parcad MCP tools. The part is `pot-tray` in the parcad project folder:
the user's tray for a flower pot. They write:

> Make the rounding on the upright corners 6 mm instead of 4, and tell me if it
> is ready to print.

Leave the saved part as it is: make the change in a copy of the script and
evaluate that, without saving it. Then answer the user in a few lines.

End with one line in exactly this form:

READY = <yes or no>, <the reason in a few words>
