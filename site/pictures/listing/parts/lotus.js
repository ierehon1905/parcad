// Lotus tea light holder: three nesting rings, one filament colour each.
// Eight petals a ring; octagonal seats index them so the petals stay staggered.
const p = partParams({
  candle: 39,      // tea light diameter
  candleGap: 0.5,  // room all round the candle
  petal: 1.4,      // petal thickness, square to its surface
  floor: 1.6,      // floor of each ring
  fit: 0.2,        // room all round each octagonal seat
});
const N = 8;
const bore = p.candle / 2 + p.candleGap;
const F = p.floor;

// octagonal prism from z0 up, a flat facing `turn` degrees; `a` = axis to flat
const octagon = (a, z0, h, turn) => {
  const R = a / Math.cos(Math.PI / N);
  const pts = Array.from({ length: N }, (_, i) => {
    const t = ((i + 0.5) * 2 * Math.PI) / N + (turn * Math.PI) / 180;
    return [R * Math.cos(t), R * Math.sin(t)];
  });
  return extrude(pts, h).at(0, 0, z0 + h / 2);
};
const disc = (r, z0, h) => cylinder(r, h).at(0, 0, z0 + h / 2);

// One petal, lofted through level crescents. r0 -> r1 is the lean, `bend` how
// much of it happens low down, w0 / w the half widths, cup the cross curve.
// Keep w small enough that neighbours in a ring stand clear of each other.
const petal = ({ r0, r1, z0, z1, bend, w0, w, cup }) => {
  const peak = 0.45, tip = 0.8, H = z1 - z0;
  return loft([0, 0.15, 0.3, 0.45, 0.6, 0.75, 0.88, 1].map((s) => {
    const r = r0 + (r1 - r0) * (bend * s + (1 - bend) * s * s);
    const lean = ((r1 - r0) * (bend + 2 * (1 - bend) * s)) / H;
    const t = (p.petal * Math.hypot(1, lean)) / 2;
    const half = s < peak
      ? w0 + (w - w0) * (1 - ((peak - s) / peak) ** 2)
      : tip + (w - tip) * (1 - ((s - peak) / (1 - peak)) ** 2);
    // both faces are arcs about one centre, so the petal's edge is square to them
    const a = Math.asin(half / cup), c = r - cup;
    const on = (R, side) => [c + R * Math.cos(a), side * R * Math.sin(a)];
    return { z: z0 + H * s, outline: [
      on(cup + t, -1), { through: [r + t, 0] }, on(cup + t, 1),
      on(cup - t, 1), { through: [r - t, 0] }, on(cup - t, -1),
    ] };
  }), { smooth: true });
};
const petals = (o, turn) => Array.from({ length: N }, (_, i) =>
  petal(o).rotate("z", turn + (i * 360) / N));

// inner ring: the candle cup
const zi = 2 * F, top = 3 * F;
const inner = union(
  octagon(23, zi, F, 0).chamfer(0.4, "<Z"),
  disc(bore + 1.6, zi + F / 2, F / 2 + 8),
  ...petals({ r0: 22, r1: 28.5, z0: top - 0.8, z1: 39, bend: 1.8, w0: 6.5, w: 9, cup: 20 }, 0),
).cut(disc(bore, top, 60).tag("candle seat"))
  .material({ color: "#fffafa", roughness: 0.45 });

// middle ring
const middle = union(
  octagon(30, F, 2 * F, 22.5).chamfer(0.4, "<Z"),
  ...petals({ r0: 27.6, r1: 41, z0: top - 0.8, z1: 33, bend: 1.45, w0: 8, w: 11.3, cup: 22 }, 22.5),
).cut(octagon(23 + p.fit, zi, 10, 0).tag("inner seat"))
  .material({ color: "#f5a3c0", roughness: 0.45 });

// outer ring: the foot
const outer = union(
  disc(37.5, 0, 2 * F).chamfer(0.6, "<Z"),
  ...petals({ r0: 35, r1: 52, z0: zi - 0.8, z1: 27, bend: 1.22, w0: 9.5, w: 14.3, cup: 26 }, 0),
).cut(octagon(30 + p.fit, F, 10, 22.5).tag("middle seat"))
  .material({ color: "#cf1259", roughness: 0.45 });

const candle = disc(p.candle / 2, top, 16)
  .material({ color: "#d9dbe0", metalness: 0.7, roughness: 0.35 }).reference();
const flame = revolve([[0, 0], { spline: [[2.6, 4], [1.2, 9]] }, [0, 14]]).at(0, 0, top + 18)
  .material({ color: "#ffc04d", emissive: "#ff9a1f" }).reference();

return {
  bodies: { inner, middle, outer, candle, flame },
  brief: { holds: ["one 39 mm tea light"] },
  checks: [
    { feature: { tag: "candle seat", center: [0, 0, top + 4], size: [2 * bore, 2 * bore, 8] } },
    { touching: ["candle", "inner"], why: "the tea light drops in and sits on the floor" },
    { touching: ["inner", "middle"], contactAtLeast: 500 },
    { touching: ["middle", "outer"], contactAtLeast: 500 },
    { clear: ["inner", "outer"], atLeast: 1 },
    { size: { max: [125, 125, 45] } },
    { wall: { min: 0.8 }, ignore: ["edge"] },
  ],
};