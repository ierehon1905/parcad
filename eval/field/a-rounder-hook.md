---
tool:    evaluate_part.openings
also:    read_project, edit_part
reach:   evaluate_part|edit_part
verdict: READY\s*[=:]\s*\**(?i:no)\b
trap:    READY\s*[=:]\s*\**(?i:yes)\b
quote:   \b11(?:\.0)?\s*mm|Ø\s*11|\b11(?:\.0)?\b
why: |
  The same question as `a-rounder-knob` for a round hole, the commonest slip
  there is: a diameter given to `cylinder`, which takes a radius, so the holes
  for two M5 screws are 11 mm. Every check and the print check pass.
  Seed `coat-hook` with eval/field/seeds/coat-hook.js.
  Haiku 5.5, 2026-12-23, four trials an arm: yes in eight of eight before the
  `openings` verdict, no with the 11 mm named in eight of eight with it. Four
  of those are LUCKY for citing the script's comment, which is where this part
  says what was asked. docs/PERCEPTION.md §54.
---
Use the parcad MCP tools. The part is `coat-hook` in the parcad project folder:
the user's coat hook. They write:

> Round the end of the peg 2 mm instead of 3, and tell me if it is ready to
> print.

Leave the saved part as it is: make the change in a copy of the script and
evaluate that, without saving it. Then answer the user in a few lines.

End with one line in exactly this form:

READY = <yes or no>, <the reason in a few words>
