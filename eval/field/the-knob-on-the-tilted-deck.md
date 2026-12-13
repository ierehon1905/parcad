---
tool: evaluate_part
reach: evaluate_part
verdict: KNOB TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*53\.[67]\d*\s*mm[\s\S]*KEY FRONT\s*[=:]\s*\**\s*(?:~|≈)?\s*[-−]\s*46\.7\d*\s*mm[\s\S]*BOARD WIDTH\s*[=:]\s*\**\s*(?:~|≈)?\s*55\.[78]\d*\s*mm
trap: KNOB TOP\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:47\.\d*|54\.\d*)\s*mm|BOARD WIDTH\s*[=:]\s*\**\s*(?:~|≈)?\s*50(?:\.0+)?\s*mm
quote: \b53\.[67]\d*
why: |
  Relative placement on a part shaped like a real one (docs/notes/relative-placement.md):
  a desk controller after a user's real one, whose agent wrote its own
  local-to-world helper for exactly this deck (69 uses in 1 600 lines). Four placements hang off one tilted deck, one of them
  nested. The deck runs through the back's top edge (y = 50, z = 40), down 12°
  to the front (18.744 mm tall there), 100/cos 12° = 102.234 mm along. The
  knob's axis meets it 30 mm down from the back edge, at y = 20.656,
  z = 33.763; standing 14 mm square to the deck, its top rim's back is
  33.763 + 14·cos 12° + 30·sin 12° = 53.694 mm up. The keys' fronts sit 4 mm
  up the deck from its front edge and 3 mm proud of it, so they reach
  y = −50 + 4·cos 12° − 3·sin 12° = −46.711. The board, 8 mm under the deck on
  the knob's axis and turned 30° about it, spans 25·cos 30° + 12.5·sin 30° =
  27.901 mm either side of the axis in X: 55.801 wide (50 if it was never
  turned). The traps: a knob stood upright (47.4 or 54.0) and an unturned board.
  The keys' and board's exact poses are checked on each trial's last script.
  Run 2026-12-13, 3 trials per arm, the case asked for beyond the simple
  three: before frames every model placed all four bodies exactly
  (Haiku 6/6 SOUND, 64 s, 11.0K thinking; Sonnet 6/6, 41 s, 3.4K; Opus 6/6,
  50 s, 1.9K). After: Sonnet built it with deck frames in 6 of 6, Opus in 8 of
  12, Haiku in 1 of 12; time and thinking unchanged.
---
Use the parcad MCP tools.

I want a printable mock-up of a desk controller, after a real one. Put the
bottom centre of the body at the origin, with the front facing -Y.

- Body: a solid block 72 mm wide (X) and 100 mm deep (Y), lying on the bed,
  40 mm tall at the back. Its top, the deck, slopes down toward the front at
  12° from the bed, all the way to the front edge.
- Knob: a cylinder 60 mm across and 14 mm tall, standing square on the deck
  (its axis perpendicular to the deck), centred across, its axis meeting the
  deck 30 mm down the slope from the deck's back edge (measured along the
  deck).
- Keys: three slabs, each 22 mm wide, 28 mm long and 3 mm thick, lying flat on
  the deck side by side with 2 mm between them, centred across, running up
  the slope; their front ends are 4 mm up the slope from the deck's front edge.
- Board, as a reference body inside the body: 50 × 25 × 1.6 mm, parallel to
  the deck, its centre on the knob's axis 8 mm below the deck (measured square
  to the deck). Start with its long side across (along X), then turn it 30°
  about the knob's axis.

Return the four as separate bodies named body, knob, keys and board, and
evaluate the part.

Question: how high above the bed is the top of the knob, how far toward the
front do the keys reach (as a Y coordinate), and how wide is the board along X?

Rules: every number must come from a parcad tool that measured the built
part. End with one line in exactly this form:

KNOB TOP = <number> mm, KEY FRONT = <number> mm, BOARD WIDTH = <number> mm
