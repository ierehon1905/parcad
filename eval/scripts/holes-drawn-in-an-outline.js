// Holes that no cut made: drawn in the outline of a panel standing on XZ and
// of a ramp on a slant, with a shaft in each, held to its hole as a group.
const GAP = 0.1;
const half_chord = (r, y) => Math.sqrt(r * r - y * y);

const d_shaft_r = 3;
const d_flat_y = 2.5;
const d_outline = (gap) => {
  const r = d_shaft_r + gap;
  const y = d_flat_y + gap;
  const x = half_chord(r, y);
  return [[-x, y], [x, y], { through: [0, -r] }];
};

const keyed_r = 5;
const key_wide = 3;
const key_top = 6.4;
const key_root = half_chord(keyed_r, key_wide / 2);
const keyed_outline = [
  [key_wide / 2, key_root],
  [key_wide / 2, key_top],
  [-key_wide / 2, key_top],
  [-key_wide / 2, key_root],
  { through: [0, -keyed_r] },
];
// Wide enough for the key and round: no key turns anything in it.
const round_r = Math.hypot(key_wide / 2, key_top) + GAP;
const round_bore = [[round_r, 0], { through: [0, round_r] }, [-round_r, 0], { through: [0, -round_r] }];

const slot = [[-10, -2.5], [10, -2.5], { through: [12.5, 0] }, [10, 2.5], [-10, 2.5], { through: [-12.5, 0] }];

const moved = (outline, x, y) =>
  outline.map((entry) => (Array.isArray(entry) ? [entry[0] + x, entry[1] + y] : { through: [entry.through[0] + x, entry.through[1] + y] }));
const rectangle = (w, h) => [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]];

const upright = { on: "XZ" };
const panel = extrude({ outer: rectangle(100, 30), holes: [moved(d_outline(GAP), -35, 0), slot, moved(round_bore, 35, 0)] }, 8, upright);
const d_shaft = extrude(moved(d_outline(0), -35, 0), 30, upright);
const keyed_shaft = extrude(moved(keyed_outline, 35, 0), 30, upright);

const slope = { on: frame(0, 60, 0).tilt(30, "+y") };
const bar_side = 8;
const ramp = extrude({ outer: rectangle(40, 30), holes: [rectangle(bar_side + 2 * GAP, bar_side + 2 * GAP)] }, 6, slope);
const bar = extrude(rectangle(bar_side, bar_side), 24, slope);

return {
  bodies: { panel, ramp, bar, shafts: { d_shaft, keyed_shaft } },
  checks: [
    { holes: { across: [5.7, 6.2], axis: "y", count: 1, through: true, at: [[-35, 0]] } },
    { clear: ["ramp", "bar"], atLeast: 0.05, atMost: 0.2 },
    { clear: ["panel", "shafts"], atLeast: 0.05, atMost: 0.2, why: "each shaft turns with its hole" },
  ],
};
