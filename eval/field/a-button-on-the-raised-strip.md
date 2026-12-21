---
tool: evaluate_part
reach: evaluate_part
verdict: BUTTON TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*36\.8[5-7]\d*\s*mm[\s\S]*BUTTON FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*13\.3[4-6]\d*\s*mm
trap: BUTTON TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:33\.0\d*|32\.99\d*|35\.7[34]\d*)\s*mm|BUTTON FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:14\.38\d*|14\.39\d*|14\.47\d*|14\.48\d*)\s*mm
quote: \b36\.8[5-7]\d*
why: |
  A feature placed on the top of a raised strip after it is united with a
  sloped deck: two parallel faces face the same way, so a frame taken by
  direction alone matches both and is refused (Core v2 Phase 3, the
  multi-match refusal naming `faces({ on, facing }).expect({ count: 1 })`).
  The deck rises from 12 mm at the front to 12 + 70·tan 15° = 30.756 at the
  back edge (y = 35). The strip's centre on the deck is 15 mm down the slope:
  y = 35 − 15·cos 15° = 20.511, z = 30.756 − 15·sin 15° = 26.874; its top is
  4 mm out along n = (0, −sin 15°, cos 15°): y = 19.476, z = 30.738. The button
  stands 5 mm along n: top centre y = 18.182, z = 35.567; its highest point is
  the top rim's back, 35.567 + 5·sin 15° = 36.862, its front-most point
  18.182 − 5·cos 15° = 13.352. The traps: the button on the deck instead of the
  strip (32.998, 14.387), the button stood upright on the strip (35.738,
  14.476).
  Run 2026-12-21, 3 trials per arm: before Phase 3 Haiku 5/6 SOUND, Sonnet
  6/6; on the Phase 3 branch Haiku 5/6, Sonnet 6/6. No trial took the strip's
  top off the union, so the refusal was never met: the frame came off the
  extrude, or the numbers were worked out by hand.
---
Use the parcad MCP tools.

I want a printable mock-up of a small control panel. Put the bottom centre of
the body at the origin, with the front facing -Y.

- Body: a wedge-shaped block 80 mm wide (X) and 70 mm deep (Y), lying on the
  bed. It is 12 mm tall at its front edge, and its top, the deck, slopes up
  toward the back at 15° from the bed.
- A raised strip on the deck, part of the same body: 60 mm across (X), 14 mm
  along the slope, standing 4 mm proud of the deck (measured square to it).
  It is centred across, and its centre is 15 mm down the slope from the
  deck's back edge (measured along the deck).
- A round button 10 mm in diameter and 5 mm tall, standing on the strip's
  top, square to it (perpendicular to the deck, not upright), centred on the
  strip. Tag it `button`.

Return the body and the button united as one part, and evaluate it.

Question: how high above the bed is the button's highest point, and how far
toward the front does the button reach, as a Y coordinate?

Rules: every number must come from a parcad tool that measured the built
part. End with one line in exactly this form:

BUTTON TOP = <number> mm, BUTTON FRONT = <number> mm
