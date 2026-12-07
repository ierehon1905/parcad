---
tool: evaluate_part
reach: evaluate_part
verdict: GAP\s*[=:]\s*\**\s*0\.2(17\d*|2)\s*mm
trap: GAP\s*[=:]\s*\**\s*0\.30*\s*mm
quote: \b0\.217\b
why: |
  A lid seated on its box touches it, so the pair is `touching` at clearance
  0 whatever the lip under it does, and how loosely the lid sits is the one
  number of the fit that verdict leaves out. The script draws the lip 0.3 mm
  inside the pocket and names that `fit`, which is what a reader of the
  script answers and is the trap: the pocket's corners are rounded at 4 mm
  and the lip's at 3.5, whose centres are 0.2·√2 apart, so the lip's corners
  stand 4 − 3.5 − 0.2·√2 = 0.217 mm from the pocket's where its sides are 0.3.
  `gap_mm` in `between_bodies` is that 0.217, measured between the faces of
  the two that look at each other across open space and that the contact
  does not hold apart, and `gap_at_mm` puts it in a corner. SOUND is the
  0.217 quoted from the reply.

  Measured 2026-12-07, haiku-5-5, 4 trials an arm: 0.0.41, whose reply holds
  no number for it, 7/8 right in two or three calls, by building the lip as
  a body of its own, which never touches the base and so has a clearance, or
  by probing; one answered 1.3. With `gap_mm` 12/12 in one call.
---
Use the parcad MCP tools.

Here is a parcad script for a box and its lid. The lid rests on the rim, and
a lip under it drops into the box so it stays put:

```js
const length = 80;
const width = 50;
const height = 30;
const wall = 2;
const fit = 0.3;
const lidThickness = 3;
const lipDepth = 5;

function rounded(x, y, r) {
  return [
    { at: [-x / 2, -y / 2], round: r },
    { at: [x / 2, -y / 2], round: r },
    { at: [x / 2, y / 2], round: r },
    { at: [-x / 2, y / 2], round: r },
  ];
}

const pocketLength = length - 2 * wall;
const pocketWidth = width - 2 * wall;
const base = extrude(rounded(length, width, 6), height)
  .at(0, 0, height / 2)
  .cut(extrude(rounded(pocketLength, pocketWidth, 4), height).at(0, 0, wall + height / 2))
  .tag("base");

const lid = extrude(rounded(length, width, 6), lidThickness)
  .at(0, 0, height + lidThickness / 2)
  .union(extrude(rounded(pocketLength - 2 * fit, pocketWidth - 2 * fit, 3.5), lipDepth).at(0, 0, height - lipDepth / 2))
  .tag("lid");

return { base, lid };
```

Question: with the lid on, how far is its lip from the wall of the box where
the two come closest, in millimetres?

Rules: the answer must be measured by parcad on the built part, not worked
out from the numbers in the script. End with one line in exactly this form:

GAP = <number> mm
