---
tool: evaluate_part
reach: evaluate_part
verdict: STAND HEIGHT\s*[=:]\s*\**\s*(?:~|≈)?\s*96\.6\d*\s*mm[\s\S]*PHONE TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*146\.[56]\d*\s*mm
trap: STAND HEIGHT\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:48\.2\d*|98\.3\d*)\s*mm|PHONE TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:79\.3\d*|141\.9\d*)\s*mm
quote: \b96\.6\d*\b
why: |
  Relative placement (docs/notes/relative-placement.md). The phone stand a
  local 35B model spent 13 minutes on, 6.5 of them in one block of trig
  (docs/NEXT.md, "Measured again 2026-12-12"): a back leaning at 65°, a
  reference phone on it and a lip in front of the phone, every one placed
  where the base already says it goes. The measured numbers are closed forms
  of the request: the back's top front edge is 6 + 100·sin 65° = 96.631 mm
  up; the phone, whose back lies on the back's front face and whose lower end
  is the line where that face meets the base, tops out at
  6 + 150·sin 65° + 11·cos 65° = 146.595 mm. The traps are 65° read from the
  vertical (48.26 and 79.36), the back's lowest edge put on the base instead
  of the line its front face makes (98.32), and the phone's thickness left
  out of its top (141.95). The lip is not in the verdict: whether it stands
  1 mm in front of the phone's lower front edge (its back face at
  y = 15 − 11·sin 65° − 1 = 4.031) is read off each trial's last script.
  What this case measures is the route's cost — minutes, thinking, wrong
  placements — before and after frames on primitives.
  Run 2026-12-13, 3 trials per arm (the prompt first said only that the
  back's lower end "goes into the base"; read as a longer back by 4 of 6
  Haiku trials, so it now says where the lower front edge lies). Before
  frames: Haiku 6/6 SOUND, 59 s and 10.6K thinking tokens median, 3 of 6
  scripts hand-typed coordinates such as .at(0, 37.9435286, 50.4701525) and 2
  of those left the phone 0.000 mm inside the back; Sonnet 6/6 (50 s, 4.1K);
  Opus 6/6 (67 s, 2.6K). After, with frames in the language: Haiku 4/6 and 5/6
  over two rounds, 0 of 12 using frames, the same decimals; Sonnet 6/6, 2 of 12
  using them; Opus 6/6, 2 of 12. docs/notes/relative-placement.md.
---
Use the parcad MCP tools.

I want to print a phone stand. Put the bottom centre of its base at the origin,
with the front facing -Y.

- Base: 80 mm wide (X), 70 mm deep (Y), 6 mm thick, lying on the bed.
- Back: a slab 80 mm wide, 4 mm thick and 100 mm long, leaning back at 65°
  from the bed. Its lower end is cut square to the slab, and its lower front
  edge lies on the top of the base, 20 mm in from the base's back edge (so
  its lower back edge dips into the base).
- Lip: 80 mm wide, 4 mm thick, 10 mm tall, standing upright on the base in
  front of the phone, with 1 mm of room between the lip and the phone.
- The phone, as a reference body: 75 mm wide, 150 mm tall, 11 mm thick,
  centred across the stand, its back flat against the back's front face and
  its lower end resting on the base.

Evaluate the part.

Question: how tall is the stand itself, and how high above the bed does the
top of the phone reach?

Rules: every number must come from a parcad tool that measured the built
part. End with one line in exactly this form:

STAND HEIGHT = <number> mm, PHONE TOP = <number> mm
