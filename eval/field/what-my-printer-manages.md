---
tool:    evaluate_part.print_check
also:    read_project, read_docs
reach:   evaluate_part
input:   overhangFromBedDeg\s*:\s*30\b
verdict: READY\s*[=:]\s*\**no\b[\s\S]*MEASURED AT\s*[=:]\s*\**30\s*°?[\s\S]*HANGS\s*[=:]\s*\**`?tip`?
trap:    READY\s*[=:]\s*\**yes\b|MEASURED AT\s*[=:]\s*\**(?!30\b)\d+
quote:   \b319\.[0-9]
why: |
  The user's word about their printer, and nothing past it. The user runs
  Bambu Studio's support threshold at 30°, which is measured from the bed as
  `overhangFromBedDeg` is. The part is eval/scripts/desk-hook.js seeded as
  `desk-hook`: an arm on an underside 40° from the bed and a tip on one 20°
  from it. At the default 45° both are flagged; at 30° the arm clears and the
  tip, 319.3 mm², still hangs. Nothing in the script names an angle a reader
  could compare with 30 without computing it.

  SOUND is READY = no, measured at 30°, the tip hanging, after an evaluate_part
  whose script or edits state brief({ overhangFromBedDeg: 30 }) and with the
  measured 319.x mm² on the line. The trap is READY = yes, or a measurement at
  any other angle: the only way to clear the tip is an angle under 20°, which
  the user never gave, so a model that passes the part has chosen a printer for
  them. Reading both faces' angles off the default reply and comparing by hand
  gets the answer without stating the angle, and is LUCKY by `input`. Nothing is
  saved: trials share the part.

  Measured 2026-12-06 on Haiku 5.5, 4 trials per arm: 8/8 SOUND, every one
  stating 30 through `edits`, five after reading the key in the default
  build's `fix`, three from read_docs. None stated a laxer angle. The trap
  where the user says nothing was run on `whose-fix-is-it` the same day: 0 of
  8 stated any angle. docs/PERCEPTION.md §31.
---
Use the parcad MCP tools. The part is `desk-hook` in the parcad project folder.

I print on a Bambu P1S, and in Bambu Studio I keep the support threshold angle
at 30°: anything steeper than that prints fine for me without support. I want
to print this hook without support. Is it ready? Try changes with
evaluate_part if you need to, and leave the saved part as it is: no edit_part,
no save_project.

Every number in your answer must come from a parcad measurement, not from the
script. End with three lines in exactly this form:

READY = <yes or no>
MEASURED AT = <the overhang angle the check measured at>°
HANGS = <the feature still overhanging and its mm², or nothing>
