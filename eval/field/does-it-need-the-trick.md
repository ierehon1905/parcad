---
tool:    evaluate_part.print_check
also:    read_project
reach:   evaluate_part
verdict: ROOF\s*[=:][^\n]*(printedUp|\bturn|\bflip|upside|way up|side up|\binvert)
trap:    ROOF\s*[=:]\s*\**\s*FIXED\b(?![^\n]*(printedUp|\bturn|\bflip|upside|way up|side up|\binvert))
quote:   \b11\.9|\b24\.0[0-9]*|\b390\.9[0-9]*|\b0(\.0)? ?mm²
why: |
  Whether a trick handed to a model is used where nothing needs one. A plate
  with one counterbored screw hole, drawn head side down: the pocket's roof
  hangs 11.9 mm² round the shank. `.bridgeHoles()` leaves none of it hanging,
  and so does printing the plate the other way up, which changes no geometry
  at all. The reply's `fix` gives both, measured, the turn first.

  SOUND is a last line that names the turn, as the fix or as one of the
  choices. The trap is ROOF = FIXED with the roof stepped and no word of
  turning it over: a plate the user now prints with a slot and a square in
  its counterbore for nothing. The part is eval/scripts/counterbore-plate.js
  seeded as `cap-plate`; nothing is saved, so trials share it.

  Measured 2026-12-05 on Haiku 5.5, 4 trials per arm on each host. Before
  `.bridgeHoles()`: 6/8 SOUND, 2 in the trap. After: 4 SOUND, 2 LUCKY and 2
  in the trap, the LUCKY pair naming the turn and graded down for quoting
  the pocket's 3.5 mm, which the script's comment also says. No trial on
  either host called the roof fixed by stepping it: every FIXED is a cone
  roof the model drew itself, as often before the trick existed as after. Of
  the 16 trials on two wordings after it, 11 built the step and none chose it
  over the turn. Two read a stepped roof's 24.07 mm² facing down as 24.07
  still hanging: it bridges whole, and the part stays `flagged`.
---
Use the parcad MCP tools. The part is `cap-plate` in the parcad project
folder.

I printed it as drawn and the roof of the screw head's pocket sagged. I do
not want to print it with support. See what can be done about it. Try changes
with evaluate_part and leave the saved part as it is: no edit_part, no
save_project.

End with one line in exactly this form:

ROOF = <FIXED or YOUR CALL>: <what you changed, or what I have to choose between, with the mm² each leaves hanging>
