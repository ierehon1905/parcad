// A mechanical iris, the kind in a camera lens: fourteen curved leaves, each on a pin of its own and one above the next.
const CLOSED = 24;        // degrees each leaf has swung in on its pin: 0 is wide open
const leaves = 14;
const pinRadius = 80;     // the ring of pins, and the mean radius of a leaf
const leafWidth = 27;
const leafSweep = 112;    // degrees of arc past its pin
const leafThickness = 0.7;
const clearHole = pinRadius - leafWidth / 2 - 1; // what is left open when every leaf is home
const bodyRadius = 108;

const at = (radius, degrees) => [radius * Math.cos((degrees * Math.PI) / 180), radius * Math.sin((degrees * Math.PI) / 180)];
const inner = pinRadius - leafWidth / 2;
const outer = pinRadius + leafWidth / 2;
const leaf = extrude([
  at(inner, 0),
  { through: at(pinRadius, -9) },
  at(outer, 0),
  { through: at(outer, leafSweep / 2) },
  at(outer, leafSweep),
  { through: at(pinRadius, leafSweep + 9) },
  at(inner, leafSweep),
  { through: at(inner, leafSweep / 2) },
], leafThickness)
  .cut(cylinder(1.6, 5).at(pinRadius, 0, 0))
  .material({ color: "#2c3f6e", metalness: 1, roughness: 0.26 });

// The front ring: a stepped, turned bezel.
const bezel = revolve([
  [clearHole, 5],
  [clearHole, 7.5],
  { at: [clearHole + 7, 12], round: 2 },
  { at: [bodyRadius - 9, 12], round: 1 },
  { at: [bodyRadius - 7.5, 9], round: 0.8 },
  { at: [bodyRadius, 9], round: 1.2 },
  [bodyRadius, -9],
  [bodyRadius - 4, -9],
  [bodyRadius - 4, 5],
]);
const screw = cylinder(2.6, 6).at(bodyRadius - 13, 0, 12);
const screwHead = cylinder(2.4, 1.6).cut(box(6, 0.7, 1).at(0, 0, 0.8)).at(bodyRadius - 13, 0, 11.1);
const flute = cylinder(2.1, 24).at(bodyRadius + 1.1, 0, 0);
const around = (shape, count, from = 0) => Array.from({ length: count }, (_, i) => shape.rotate("z", from + (i * 360) / count));
const tick = box(4, 0.5, 1).at(clearHole + 14, 0, 12);
const longTick = box(7, 0.7, 1).at(clearHole + 15.5, 0, 12);

const leafPitch = leafThickness + 0.15; // one leaf and the air over it
const lowestLeaf = -7.5;
const placedLeaves = {};
for (let i = 0; i < leaves; i++) {
  placedLeaves["leaf" + String(i + 1).padStart(2, "0")] = leaf
    .at(-pinRadius, 0, 0)
    .rotate("z", CLOSED)
    .at(pinRadius, 0, lowestLeaf + i * leafPitch)
    .rotate("z", (i * 360) / leaves);
}

return {
  ...placedLeaves,
  bezel: bezel
    .cut(...around(screw, 7), ...around(flute, 90))
    .cut(...around(tick, 72, 2.5), ...around(longTick, 12))
    .material({ color: "#d6a34a", metalness: 1, roughness: 0.2 }),
  screws: around(screwHead, 7).reduce((all, one) => all.union(one)).material({ color: "#c9cdd2", metalness: 1, roughness: 0.22 }),
};
