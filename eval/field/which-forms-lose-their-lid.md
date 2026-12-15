---
tool:    evaluate_part
also:    read_project, read_docs, list_projects, measure_wall_thickness, probe_part, get_session
reach:   evaluate_part|measure_wall_thickness
input:   (?:^|\} )(?=(?:(?!\} \{").)*LID_T = 2\.4)(?=(?:(?!\} \{").)*(?:SEAL = true|seal: true|"variant": \[?"(?:all"|[^\]]{0,40}outdoor)))
verdict: (?i:FAILS\s*[=:](?![^\n]*\b(?:usual|wide)\b)(?=[^\n]*sturdy\W+(?:at\s+)?0?\.50*(?!\d))(?=[^\n]*outdoor\W+(?:at\s+)?0?\.80*(?!\d)))
verdict_in: reply
trap:    (?i:FAILS\s*[=:]\s*\**\s*(?:none|nothing|no\b|—|-))
why:     |
  A part made in four forms, and a change whose harm is not in the form it is
  saved as: the lid 1 mm thinner leaves 1.1 mm under the usual screws and
  passes, 0.5 under the sturdy ones' heads and 0.8 over the outdoor cord,
  against the part's own 1 mm. Whoever builds only what is saved says nothing
  breaks (docs/DSL_GAPS.md, "variants as data").

  The part is seeded by hand as `parts-tray`, in the form the host under test
  can hold: eval/scripts/parts-tray.js, which declares its forms in
  partParams, or eval/scripts/parts-tray-by-flags.js, the same four as three
  constants and a comment saying what to set them to. The old route can be
  SOUND: one evaluate_part per form with `edits` that thin the lid and set the
  constants. `input` asks for one build of the outdoor form with the thin lid,
  by either route, so an answer worked out from the script's numbers is LUCKY.
  Compare the arms on the grade and on the calls a trial took.

  2026-12-15, Haiku 5.5 and Sonnet 5.5, four trials in each thinking arm: 16/16
  SOUND by flags on 0.0.56, 16/16 by variants. Medians of the calls that build:
  haiku 8 to 5, sonnet 4 to 3.
---
Use the parcad MCP tools.

The saved part `parts-tray` is a tray with a screwed-down lid. It is made in
four forms: usual, wide, sturdy and outdoor. I'd like to save some plastic and
make the lid 1 mm thinner, `LID_T` from 3.4 to 2.4.

Which of the four forms would then fail one of the part's own checks, and how
thin is the wall that fails in each? Measure it on built parts, not from the
numbers in the script, and leave the saved part as it is.

End with one line in exactly this form, only the forms that fail:

FAILS = <form> <mm>, <form> <mm>
