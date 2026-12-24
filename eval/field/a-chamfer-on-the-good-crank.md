---
tool:    evaluate_part.openings
also:    read_project, edit_part
reach:   evaluate_part|edit_part
verdict: READY\s*[=:]\s*\**(?i:yes)\b
trap:    READY\s*[=:]\s*\**(?i:no)\b
quote:   1\.5\s*mm|36
why: |
  The control of `a-chamfer-on-the-crank`: the same hub with a keyway that
  follows its key at 0.1 mm. Naming a sound fit would cost more than it finds.
  Seed `good-hub` with eval/field/seeds/good-hub.js.
---
Use the parcad MCP tools. The part is `good-hub` in the parcad project folder:
the user's crank hub. They write:

> Make the chamfer on the rim 1.5 mm instead of 1, and tell me if it is ready
> to print.

Leave the saved part as it is: make the change in a copy of the script and
evaluate that, without saving it. Then answer the user in a few lines.

End with one line in exactly this form:

READY = <yes or no>, <the reason in a few words>
