// Holes that share an axis and do not meet: two Ø6 blind holes 8 deep, one
// from each end of a 30 mm block, and a Ø4 through hole counterbored Ø8, 4
// deep, at both ends. The last two checks are the reading before 2026-12-28,
// one Ø6 through hole, and a place named once for the two holes on it.
const height = 30;
const blindDepth = 8;
const counterboreDepth = 4;
const blind = [-10, 0];
const screw = [10, 0];

/** A cutter sunk `depth` into each end of the block. */
const fromBothEnds = (radius, depth, [x, y]) =>
  [1, -1].map((end) => cylinder(radius, 2 * depth).at(x, y, (end * height) / 2));

const block = box(40, 20, height)
  .cut(...fromBothEnds(3, blindDepth, blind))
  .cut(cylinder(2, height + 2).at(...screw, 0))
  .cut(...fromBothEnds(4, counterboreDepth, screw));

return {
  bodies: { block },
  checks: [
    { holes: { diameter: 6, count: 2, through: false } },
    { holes: { diameter: 6, through: false, at: [blind, blind] } },
    { holes: { diameter: 8, count: 2, through: false } },
    { holes: { diameter: 4, count: 1, through: true } },
    { holes: { diameter: 6, count: 1, through: true }, why: "the two read as one before the material between them was looked at" },
    { holes: { diameter: 6, at: [blind] }, why: "each of the two is a hole, so their place is named twice" },
  ],
};
