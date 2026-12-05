// A keycap blank cut from two drawings. The side view rounds the top's front
// edge at 1.5 mm; the plan rounds the two front corners at 5 mm. Their
// intersection keeps the front round only between the corners: it stops
// where each corner begins, and the top's rim goes on sharp around the
// corner and down the side with no corner of its own in between. That is
// the `blend_ends` line at each end, and how a real key came to ship so.
const width = 24;
const depth = 30;
const height = 6;
const frontR = 1.5;
const cornerR = 5;
// Drawn in (y, z) and stood up so the extrusion runs along x.
const side = [
  [depth / 2, 0],
  [-depth / 2, 0],
  { at: [-depth / 2, height], round: frontR },
  [depth / 2, height],
];
const slab = extrude(side, width + 2).rotate("x", 90).rotate("z", 90).tag("slab");
const plan = [
  [-width / 2, depth / 2],
  { at: [-width / 2, -depth / 2], round: cornerR },
  { at: [width / 2, -depth / 2], round: cornerR },
  [width / 2, depth / 2],
];
const envelope = extrude(plan, 4 * height).tag("envelope");
return intersect(slab, envelope);
