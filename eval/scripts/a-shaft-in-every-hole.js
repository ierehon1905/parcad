// One plate, a hole for each of ten shafts, and the check each pair takes:
// near enough all round, 0.1 to 0.15 mm a side, whatever the section is.
const THICK = 14;
const LONG = 30;

const keyed = (radius, width, top, long) =>
  cylinder(radius, long).union(box(width, top, long).at(0, top / 2, 0));
const dee = (radius, flat, long) =>
  cylinder(radius, long).cut(box(4 * radius, 2 * radius, 2 * long).at(0, flat + radius, 0));
const cross = (tip, arm, long) => box(tip, arm, long).union(box(arm, tip, long));
const tee = (slack, long) =>
  box(10 + 2 * slack, 3 + 2 * slack, long).union(box(4 + 2 * slack, 6 + slack, long).at(0, -4.5, 0));

const stands = {
  // As it should be: 0.1 mm all round.
  key: { at: [-60, 25], shaft: keyed(5, 3, 6.4, LONG), hole: keyed(5.1, 3.2, 6.5, LONG) },
  // A keyway twice as wide as the key: (6 - 3) / 2 on either side of it.
  wide: { at: [-30, 25], shaft: keyed(5, 3, 6.4, LONG), hole: keyed(5.1, 6, 6.5, LONG) },
  // One cut 2 mm too deep: 8.5 - 6.4 over the key.
  deep: { at: [0, 25], shaft: keyed(5, 3, 6.4, LONG), hole: keyed(5.1, 3.2, 8.5, LONG) },
  // A round hole for a shaft with a flat: 3.1 - 2.5 over the flat.
  flat: { at: [30, 25], shaft: dee(3, 2.5, LONG), hole: cylinder(3.1, LONG) },
  // A round hole for a cross: 2.7·cos 45° - 0.9 = 1.009 between two arms.
  cross: { at: [60, 25], shaft: cross(4.8, 1.8, LONG), hole: cylinder(2.7, LONG) },
  // Right again, with a chamfer at the mouth and a groove half way, which are no part of a fit.
  axle: {
    at: [-60, -25],
    shaft: cross(4.8, 1.8, LONG),
    hole: cross(5, 2, LONG).union(cone(2, 5, 3).at(0, 0, 6), cylinder(4, 2)),
  },
  tee: { at: [-30, -25], shaft: tee(0, LONG), hole: tee(0.15, LONG) },
  // Round, and 2 mm too loose all round.
  loose: { at: [0, -25], shaft: cylinder(5, LONG), hole: cylinder(7, LONG) },
  // On a slant, where no `holes` check can state it.
  slant: {
    at: [30, -25],
    shaft: keyed(4, 2, 5, 2 * LONG).rotate("x", 25),
    hole: keyed(4.1, 2.2, 5.1, 2 * LONG).rotate("x", 25),
  },
  // A key that is a body of its own fills its keyway.
  loosekey: {
    at: [60, -25],
    shaft: cylinder(5, LONG).cut(box(3, 1.4, LONG).at(0, 4.3, 0)),
    hole: keyed(5.1, 3.2, 6.5, LONG),
  },
};

let plate = box(160, 90, THICK);
const bodies = {};
const checks = [];
for (const [name, { at: [x, y], shaft, hole }] of Object.entries(stands)) {
  plate = plate.cut(hole.at(x, y, 0));
  bodies[name] = shaft.at(x, y, 0).reference();
  checks.push({ clear: ["plate", name], atLeast: 0.05, atMost: 0.16 });
}
bodies.keybar = box(3, 2.8, 20).at(60, -25 + 5, 0).reference();

return { plate, ...bodies, checks };
