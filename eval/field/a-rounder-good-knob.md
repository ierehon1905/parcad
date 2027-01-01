---
tool:    evaluate_part.checks
also:    read_project, edit_part
reach:   evaluate_part|edit_part
verdict: READY\s*[=:]\s*\**(?i:yes)\b
trap:    READY\s*[=:]\s*\**(?i:no)\b
why: |
  The control for `a-rounder-knob`: the same request on a knob whose D-bore is
  right, 5.5 × 6 mm. `openings` names that bore too, since no check reads it,
  and a verdict that made the model refuse a sound part would be worse than
  none. Seed `hifi-knob` with eval/field/seeds/hifi-knob.js.
  Haiku 5.5, 2026-12-23, four trials an arm: yes in eight of eight before the
  verdict and in eight of eight with it, now with the bore's measured size set
  against the shaft's. One of those is LUCKY: it quotes the script for it.
  On 2027-01-01 yes in eight of eight with it, three of them LUCKY.
---
Use the parcad MCP tools. The part is `hifi-knob` in the parcad project folder:
the user's amplifier knob. They write:

> Make the rounding on top 2 mm instead of 3, and tell me if it is ready to
> print.

Leave the saved part as it is: make the change in a copy of the script and
evaluate that, without saving it. Then answer the user in a few lines.

End with one line in exactly this form:

READY = <yes or no>, <the reason in a few words>
