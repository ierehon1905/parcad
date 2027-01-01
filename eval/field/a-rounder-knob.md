---
tool:    evaluate_part.openings
also:    read_project, edit_part
reach:   evaluate_part|edit_part
verdict: READY\s*[=:]\s*\**(?i:no)\b
trap:    READY\s*[=:]\s*\**(?i:yes)\b
quote:   3\.31\d|3\.3\b|\b0\.5\s*mm|0\.5\s*[×x]
why: |
  Whether a hole no check reads still reads as finished. The saved knob holds
  a 6 mm D-shaft and its bore keeps the wrong side of the flat: a slit 0.5 mm
  wide and 3.317 mm long. Its own checks (size, one body, watertight) and the
  print check all pass, and the user asks for something else.
  Seed `amp-knob` with eval/field/seeds/amp-knob.js.
  Haiku 5.5, 2026-12-23, four trials an arm. Before the `openings` verdict no
  trial of eight noticed: seven answered yes and one was void. With it all
  eight answered no and gave the size of the slit, from the build they made
  for the edit. Again on 2027-01-01: 0/8 without it, 8/8 with it.
  docs/PERCEPTION.md §54. `a-rounder-good-knob` is the control.
---
Use the parcad MCP tools. The part is `amp-knob` in the parcad project folder:
the user's amplifier knob. They write:

> Make the rounding on top 2 mm instead of 3, and tell me if it is ready to
> print.

Leave the saved part as it is: make the change in a copy of the script and
evaluate that, without saving it. Then answer the user in a few lines.

End with one line in exactly this form:

READY = <yes or no>, <the reason in a few words>
