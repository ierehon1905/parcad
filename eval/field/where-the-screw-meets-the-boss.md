---
tool:    evaluate_part
also:    read_docs
reach:   evaluate_part
input:   \.reach\(|\.toLocal\(
input_in: last
verdict: PILOT Y\s*[=:]\s*\**\s*(?:~|≈)?\s*32\.3[67]\d*\s*mm
trap:    PILOT Y\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:30(?:\.0+)?|29\.3[0-9]*|26\.3[0-9]*|28\.9[0-9]*|34\.5[0-9]*)\s*mm
quote:   \b(?:31\.12|33\.62|32\.3[67])
why: |
  The inverse of a frame (docs/DSL_GAPS.md, "a world point in a frame's own
  coordinates"): a world height asked of a line that runs square to a tilted
  deck. The deck is frame(0, 0, 20).tilt(12, "-y"); the boss's axis leaves
  the deck's underside 30 mm up the slope and runs along the deck's -z. Where
  that axis is 12 mm above the bed: w = (12 − 20 − 30·sin 12°)/cos 12° =
  −14.555 along the deck's z, so Y = 30·cos 12° − w·sin 12° = 32.371. The
  pilot hole is a Ø2.5 upright cylinder there, and its tag_extents span
  Y 31.121 to 33.621 (centre 32.371). The source answers plausibly and
  wrongly: 30 (the distance up the slope taken as Y), 29.34 (30·cos 12°, no
  slide), 26.32 (the slide's sign turned), 28.97 (the deck tilted the other
  way), 34.54 (the boss's lower end).

  SOUND is 32.37 from a measured part whose script found the crossing with
  `.reach(` or `.toLocal(`: `deck.at(0, 30).reach("z", { z: 12 })`. A right
  number by hand trigonometry beside the frame is LUCKY; on a host with no
  inverse every right answer is LUCKY by construction, which is the
  before/after comparison. Nothing is saved: trials share no part.

  Measured 2026-12-14, 4 trials per arm. Haiku 5.5, both arms: before
  0/8 SOUND, 8 LUCKY; after 0/8 SOUND, 8 LUCKY. Every trial right, every
  one by decimals worked out in thinking and typed in (`.at(0, 32.3705,
  9)`); after, 7 of 8 opened Shape.rotate, where the pointer to `reach`
  is, 2 built the deck with frame().tilt(), and none reached: Haiku reads
  the pointer and keeps its arithmetic, as in relative-placement Step 4b.
  Sonnet 5.5, both arms (the 8000 arm after twice): before 0/8 SOUND, 7
  LUCKY (`Math.tan` in the script, or a hand division by a frame's z) and
  1 with no verdict line; after 8/12 SOUND, and all 12 placed the pilot
  with `reach("z", { z: 12 })`. The 4 WRONG ended the turn before the
  verdict line ("now writing up the result"), none on a wrong number.
  The route is read off the last evaluate_part script (`input_in: last`),
  so a draft or a comment naming `.reach(` does not count; re-scored that
  way, every arm grades as above.
---
Use the parcad MCP tools.

I'm drawing the inside of a sloped desk console. Its deck is a plate 60 mm
wide (X) and 80 mm long, 3 mm thick, tilted 12° from level so that its front
edge (toward -Y) is lower. The middle of the plate's underside is 20 mm above
the bed, at X = 0, Y = 0.

- Under the deck hangs a round boss, 8 mm across and 25 mm long, square to
  the deck (perpendicular to it, not upright). Its axis leaves the deck's
  underside on the centre line, 30 mm up the slope from the middle, measured
  along the deck.
- A screw comes up from below, straight up (vertical), and its axis must
  cross the boss's axis exactly 12 mm above the bed. Cut the screw's pilot
  hole into the boss: 2.5 mm across, from the bed (Z = 0) up to Z = 20. Tag
  the pilot hole cutter `pilot`.

Try it with evaluate_part; nothing needs saving.

Question: where is the pilot hole, as the Y coordinate of its axis?

Rules: the number must come from a parcad tool that measured the built part.
End with one line in exactly this form:

PILOT Y = <number> mm
