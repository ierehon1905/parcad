// A brisé fan: pierced sticks and nothing else, stacked on one rivet, each covering the edge of the next.
const OPEN = 1; // 0 folded, 1 open
const sticks = 25;
const step = 7;            // degrees between neighbours, open
const thickness = 0.9;
const gap = 0.12;          // between neighbours in the stack
const reach = 190;         // rivet to tip
const shoulder = 158;      // where the leaf is widest
const rivet = 2.6;

const halfWidth = shoulder * Math.tan(((step / 2) * Math.PI) / 180) + 3; // overlaps its neighbour by 3 mm a side

// Half the stick, foot to tip: a waist above the rivet, then the leaf, then an ogee point.
const side = [[5.5, 0], [4.2, 14], [3.6, 34], [5.2, 62], [8.6, 100], [halfWidth - 0.8, 138], [halfWidth, shoulder], [halfWidth - 3.6, 174], [2.4, 184]];
const mirrored = side.map(([x, y]) => [-x, y]).reverse();
const outline = [
  [5.5, -4],
  { spline: side.slice(0, -1), start: [0, 1], end: [-0.55, 1] },
  side[side.length - 1],
  [0, reach],
  mirrored[0],
  { spline: mirrored.slice(1), start: [-0.9, -1], end: [0, -1] },
  [-5.5, -4],
  { through: [0, -9.5] },
];

// A petal between two points on the stick's axis: two arcs, `bulge` to each side.
const petal = (from, to, bulge, x = 0) => {
  const middle = (from + to) / 2;
  return extrude([[x, from], { through: [x + bulge, middle] }, [x, to], { through: [x - bulge, middle] }], 4);
};
const hole = (x, y, radius) => cylinder(radius, 4).at(x, y, 0);

const pierced = [
  petal(148, 172, 3.6),
  petal(112, 140, 2.2),
  petal(78, 104, 1.5),
  petal(50, 70, 1),
  ...[[6.6, 160], [6.3, 151], [5.6, 142], [4.9, 133], [4.4, 124.5], [3.9, 116.5]].flatMap(([x, y], i) => [hole(x, y, 1.25 - i * 0.09), hole(-x, y, 1.25 - i * 0.09)]),
  hole(0, 178, 1.3),
  hole(0, 144, 1.1),
  hole(0, 108, 0.9),
  hole(0, 74, 0.7),
];
const stick = extrude(outline, thickness).cut(...pierced, cylinder(rivet, 4));

// From ember to gold across the fan.
const EMBER = [122, 12, 28];
const FLAME = [232, 74, 34];
const GOLD = [246, 190, 88];
const between = (a, b, t) => a.map((v, i) => Math.round(v + (b[i] - v) * t));
const hex = (c) => "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
const colourAt = (t) => hex(t < 0.5 ? between(EMBER, FLAME, t * 2) : between(FLAME, GOLD, t * 2 - 1));

const pile = thickness + gap;
const parts = {};
for (let i = 0; i < sticks; i++) {
  const turn = OPEN * step * (i - (sticks - 1) / 2);
  parts["stick" + String(i).padStart(2, "0")] = stick.rotate("z", -turn).at(0, 0, i * pile).material({ color: colourAt(i / (sticks - 1)), roughness: 0.3 });
}
const stack = sticks * pile;
parts.rivet = cylinder(rivet - 0.1, stack + 2)
  .at(0, 0, stack / 2 - pile / 2)
  .union(sphere(5.2).cut(box(20, 20, 20).at(0, 0, -10)).at(0, 0, stack - pile / 2 + 0.2), sphere(5.2).cut(box(20, 20, 20).at(0, 0, 10)).at(0, 0, -pile / 2 - 0.2))
  .material({ color: "#e2b04a", metalness: 1, roughness: 0.2 });
return parts;
