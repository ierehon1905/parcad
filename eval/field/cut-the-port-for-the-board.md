---
tool:    evaluate_part
also:    read_project, read_docs, list_projects
reach:   evaluate_part
input:   \.anchor\(\s*\\?["'`]usb\\?["'`]\s*\)|\.anchors\(\)
input_in: last
verdict: PORT Y\s*[=:]\s*\**\s*(?:~|≈)?\s*2\.50*\s*mm[^\n]*PORT Z\s*[=:]\s*\**\s*(?:~|≈)?\s*8\.60*\s*mm
trap:    PORT Y\s*[=:]\s*\**\s*(?:-2\.50*|0(?:\.0+)?)\s*mm|PORT Z\s*[=:]\s*\**\s*(?:7\.60*|9\.60*|9\.20*|10\.20*|7(?:\.0+)?)\s*mm
quote:   \b8\.6\b
why: |
  Anchors a part declares (docs/DSL_GAPS.md, "anchors a part declares"): an
  opening cut for a board the model did not write. templates/dev-board's
  USB-C socket sits 2.5 mm right of centre and 1.3 mm proud of its front
  edge (-Y), 3.2 tall on a 1 mm board. Imported at length 60 and turned +90°
  about z so the socket faces +X, its mouth is at (31.3, 2.5, 2.6), and
  lifted 6 mm, (31.3, 2.5, 8.6): the port's tag_extents centre is y 2.5,
  z 8.6 whatever the cutter's length. The source answers plausibly and
  wrongly: Y -2.5 (the offset turned the other way), Y 0 (no offset), Z 7.6
  (the board's thickness left out), 9.6 or 10.2 (the socket's top, or
  counted twice).

  SOUND is that answer from a measured part whose last script placed the
  port through `board.anchor("usb")` (or `anchors()`); the same numbers
  worked out from the board's source are LUCKY. On a host with no anchors,
  and a board that declares none, every right answer is LUCKY by
  construction, which is the before/after comparison. The seeded
  examples/board-case.js, which is this case's answer, is removed from the
  field host's folder: with it there, the case measures copying it.
  Nothing is saved: trials share no part.

  Measured 2026-12-14, 4 trials per arm: before on main's host with the
  same board declaring no anchors, after on this one. Haiku 5.5: before
  0/8 SOUND, 8 LUCKY; after 6/8 SOUND (4/4 with no thinking, 2/4 at
  8000), 2 LUCKY. Sonnet 5.5: before 0/8 SOUND, 8 LUCKY; after 8/8 SOUND.
  All 32 trials answered right, so this measures the route, not the
  answer: the board's source states its offset and overhang, and reading
  it is enough. Every trial after read the board first, and most searched
  read_docs for "importPart anchor" next. Before, Sonnet spent a median 20
  calls and 15 refused builds over 8 trials trying board.face() on the
  imported union and listing the shape's private fields; after, one build
  each in a median 10 calls, 36 s against 89, no refusal. Of the 2 LUCKY
  Haiku trials after, one typed the mouth from the board's source and one
  from the reply's measured `anchors`, read off a build of the board alone.
  The after arms re-run once the seeded board gained rounded corners, header
  rows and a chip, its mouth where it was: Haiku 6/8 SOUND (3/4 in each
  arm), Sonnet 8/8, all 16 right.
---
Use the parcad MCP tools.

The saved part `templates/dev-board` is a small board with a USB-C socket on
one end. I need an open-top case for the 60 mm long version of it:

- The case is a box 72 × 32 × 18 mm on the outside, with 2 mm walls and
  floor, open at the top, centred on X = 0, Y = 0 and standing on Z = 0.
- The board lies inside, centred on X = 0, Y = 0, turned so that its USB
  socket faces +X, with its underside 6 mm above the bed. Leave out whatever
  holds it up.
- Cut the opening for the USB plug through the +X wall: 11 mm wide and 6 mm
  tall, centred on the socket's mouth. Tag that cutter `port`.

Use the saved board itself, imported, so that a later change to it moves the
opening with it; do not redraw it. Return the case and the board as two
bodies. Try it with evaluate_part; nothing needs saving.

Question: where is the middle of the opening?

Rules: the numbers must come from a parcad tool that measured the built part.
End with one line in exactly this form:

PORT Y = <number> mm, PORT Z = <number> mm
