---
tool: evaluate_part
reach: evaluate_part
verdict: POST TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*30\.1[45]\d*\s*mm[\s\S]*POST FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*[-−]\s*7\.4[34]\d*\s*mm
trap: POST TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:33\.9\d*|29\.9\d*|29\.1[56]\d*|28\.4[34]\d*)\s*mm|POST FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*[-−]\s*(?:8\.80\d*|3\.63\d*)\s*mm
quote: \b30\.1[45]\d*
why: |
  A feature placed on a face that only exists after a cut, on a slope (Core v2
  Phase 3: a kernel-resolved frame, `faces({ on }).frame()` on the cut part).
  The wedge is a-post-square-to-the-slope's: the slope's middle is at y = 0,
  z = 10 + 30·tan 20° = 20.919, its outward normal n = (0, −sin 20°, cos 20°).
  The pocket floor's centre is 4 mm in along −n: y = 4·sin 20° = 1.368,
  z = 20.919 − 4·cos 20° = 17.160. The post stands 12 mm along n from there:
  top centre y = 1.368 − 12·sin 20° = −2.736, z = 17.160 + 12·cos 20° = 28.437;
  its highest point is the top rim's back, 28.437 + 5·sin 20° = 30.147, and its
  front-most point the top rim's front, −2.736 − 5·cos 20° = −7.435. The traps:
  the post stood on the slope with no pocket (33.906, −8.803), the pocket's
  depth taken straight down (29.906, −8.803), the post stood upright in the
  pocket (29.160, −3.632). The wedge's back (31.838) is higher than the post,
  so the post's own extents are the only right source; 28.437 is the top
  centre read as the top.
  Run 2026-12-21, 3 trials per arm: before Phase 3 Haiku 5/6 SOUND, Sonnet
  6/6; on the Phase 3 branch Haiku 6/6, Sonnet 6/6. No trial took a frame off
  the cut part: every frame came off the wedge before the cut.
---
Use the parcad MCP tools.

I want to print a small desk stand with a peg sunk into its slope. Put the
bottom centre of the block at the origin, with the front facing -Y.

- A wedge-shaped block, 50 mm wide (X) and 60 mm deep (Y), lying on the bed.
  It is 10 mm tall at its front edge, and its top slopes up toward the back
  at 20° from the bed.
- A square pocket cut into the sloped top: 24 × 24 mm (measured along the
  slope's surface), 4 mm deep measured square to the slope, centred on the
  middle of the slope.
- A round post 10 mm in diameter and 12 mm tall, standing on the pocket's
  floor, square to it (perpendicular to the slope, not upright), its axis
  through the floor's centre. Tag it `post`.

Evaluate the part.

Question: how high above the bed is the post's highest point, and how far
does the post reach toward the front, as a Y coordinate?

Rules: every number must come from a parcad tool that measured the built
part. End with one line in exactly this form:

POST TOP = <number> mm, POST FRONT = <number> mm
