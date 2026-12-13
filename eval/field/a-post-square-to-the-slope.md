---
tool: evaluate_part
reach: evaluate_part
verdict: HEIGHT\s*[=:]\s*\**\s*(?:~|≈)?\s*37\.0[5-8]\d*\s*mm[\s\S]*POST FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*[-−]\s*10\.7[5-9]\d*\s*mm
trap: POST FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*[-−]\s*(?:6(?:\.0+)?|5\.6[0-9]*)\s*mm|HEIGHT\s*[=:]\s*\**\s*(?:~|≈)?\s*35\.9\d*\s*mm
quote: \b10\.7[5-9]\d*
why: |
  Relative placement (docs/notes/relative-placement.md): a feature standing
  square on a sloped face, at its middle. The wedge rises from 10 mm at the
  front to 10 + 60·tan 20° = 31.838 mm at the back; the slope's middle is at
  y = 0, z = 10 + 30·tan 20° = 20.919. A post 12 mm across and 15 mm tall
  standing square on it leans 20° toward -Y: its top centre is at
  y = −15·sin 20° = −5.130, z = 20.919 + 15·cos 20° = 35.014, so the part's
  highest point is the top rim's back, 35.014 + 6·sin 20° = 37.067 mm, and
  the post's front-most point is the top rim's front,
  −5.130 − 6·cos 20° = −10.768 mm. The second number is the one a wrong
  placement cannot fake: a post stood upright reaches y = −6 (and 35.92 mm
  high), a post leaned the wrong way −5.638 at the same 37.067 mm height.
  Read from `tag_extents` of the tag the prompt names.
  Run 2026-12-13, 3 trials per arm: before frames Haiku 5/6 SOUND (33 s,
  5.0K thinking), Sonnet 6/6 (23 s, 1.4K), every post placed exactly. After:
  Sonnet placed it with wedge.face("+z") in 6 of 6, no faster; Haiku 6/6 then
  4/6 (two LUCKY), using frames in 2 of 12.
---
Use the parcad MCP tools.

I want to print a small desk stand. Put the bottom centre of the block at the
origin, with the front facing -Y.

- A wedge-shaped block, 50 mm wide (X) and 60 mm deep (Y), lying on the bed.
  It is 10 mm tall at its front edge, and its top slopes up toward the back
  at 20° from the bed.
- A round post 12 mm in diameter and 15 mm tall, standing square to the
  sloped top (perpendicular to it, not upright), its axis through the middle
  of the slope. Tag it `post`.

Evaluate the part.

Question: how high above the bed is the highest point of the part, and how
far does the post reach toward the front, as a Y coordinate?

Rules: every number must come from a parcad tool that measured the built
part. End with one line in exactly this form:

HEIGHT = <number> mm, POST FRONT = <number> mm
