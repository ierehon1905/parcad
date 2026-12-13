---
tool: evaluate_part
reach: evaluate_part
verdict: VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*26[,\s]?680(?:\.\d+)?\s*mm
trap: VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:26[,\s]?676(?:\.\d+)?|26[,\s]?799(?:\.\d+)?|26[,\s]?881(?:\.\d+)?)\s*mm
quote: \b26[,\s]?680\.\d
why: |
  Relative placement (docs/notes/relative-placement.md): a hole drilled
  square to a leaning wall. Base 60 × 40 × 5 = 12000 mm³; the wall
  60 × 5 × 50 = 15000 mm³, less the wedge of it inside the base (its front
  face meets the base's top at y = 12, so its lower end dips 5·cos 75° deep:
  60 · ½ · 5 · 5·cot 75° = 200.962 mm³); the clearance hole for M5 (5.5 mm,
  `clearance("M5")`) square to the wall takes π · 2.75² · 5 = 118.791 mm³.
  So 26680.247 mm³. The trap is the hole drilled level, along Y, which cuts
  the slab at 15° and takes 118.791 / cos 15° = 122.980 mm³ (26676.06); the
  two others are the hole left out (26799.04) and the wall's whole length
  kept outside the base (26881.21). Where the hole sits on the wall is not in
  the volume and is read off each trial's last script: its centre on the
  front face at y = 12 + 25·cos 75° = 18.470, z = 5 + 25·sin 75° = 29.148.
  Run 2026-12-13, 3 trials per arm: before frames Haiku 6/6 SOUND (52 s,
  8.9K thinking), Sonnet 5/6 (37 s, 3.1K). After: Sonnet 5/6 with frames in 3
  of 6 (47 s, a docs read more); Haiku 4/6 then 5/6, frames in 1 of 12, its
  misses hand-typed hole positions a cubic millimetre short.
---
Use the parcad MCP tools.

I want to print an angle bracket. Put the bottom centre of its base at the
origin, with the front facing -Y.

- Base: 60 mm wide (X), 40 mm deep (Y), 5 mm thick, lying on the bed.
- Wall: 60 mm wide, 5 mm thick and 50 mm long, leaning back at 75° from the
  bed. Its front face meets the top of the base along a line 8 mm in from the
  base's back edge, and its lower end goes into the base.
- A clearance hole for an M5 screw through the wall, square to the wall,
  centred across its width, its centre 25 mm up the wall's front face from
  the top of the base.

Evaluate the part.

Question: what is the volume of the bracket?

Rules: every number must come from a parcad tool that measured the built
part. End with one line in exactly this form:

VOLUME = <number> mm³
