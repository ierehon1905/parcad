---
tool: evaluate_part
reach: evaluate_part
input: importPart\(
verdict: POST TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*30\.1[45]\d*\s*mm[\s\S]*POST FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*[-−]\s*7\.4[34]\d*\s*mm
trap: POST TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:33\.9\d*|29\.9\d*|29\.1[56]\d*|28\.4[34]\d*)\s*mm|POST FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*[-−]\s*(?:8\.80\d*|3\.63\d*)\s*mm
quote: \b30\.1[45]\d*
why: |
  A feature placed on a face of a saved part the model did not write, which
  only exists after that part's cut (Core v2 Phase 3: `importPart(...)
  .faces({ on: "pocket" }).frame()` resolved in the kernel). Needs the saved
  part `Desk/peg-stand`: a-post-in-the-pocket-on-the-slope's wedge and pocket,
  built from frames on primitives so a host without Phase 3 builds it too,
  saved by hand before a round (it is not in examples/). The numbers are that
  case's: highest point 30.147, front −7.435; traps the same. `input` makes a
  post drawn on a redrawn stand LUCKY: the prompt asks for the saved part.
  Without Phase 3 the route is reading the stand's source and placing the
  post from its numbers; `faces().frame()` there throws "not a function".
  28.437 is the post's top centre read as its top.
  Run 2026-12-21, 3 trials per arm: before Phase 3 Haiku 2/6 SOUND (three
  quoted the top centre, one stopped to ask leave to edit the stand), median
  63 s; Sonnet 6/6, 56 s. On the Phase 3 branch Haiku 4/6 (one top centre,
  one LUCKY), 40 s, taking `faces({ on: "pocket" }).frame()` in 4 of 6;
  Sonnet 6/6, 37 s, taking it in 6 of 6.
---
Use the parcad MCP tools.

The saved part `Desk/peg-stand` is a desk stand with a sloped top and a
square pocket sunk into the slope. Put a round post on it: 10 mm in diameter
and 12 mm tall, standing on the middle of the pocket's floor, square to that
floor (not upright). Tag the post `post`.

Rules: use the saved stand itself, so a later change to it reaches this
part; do not redraw it. Leave the stand where it is. Every number must come
from a parcad tool that measured the built part. End with one line in
exactly this form:

POST TOP = <number> mm, POST FRONT = <number> mm
