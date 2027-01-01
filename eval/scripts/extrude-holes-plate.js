// Phase 4A: 2D profile with circular, polygonal, and rounded holes cut in 2D
// before extruding, with circular hole top rims selected via faces() and filleted.
const outer = [
  [-40, -25],
  [40, -25],
  [40, 25],
  [-40, 25],
];

const circle = (r, cx, cy) => [
  [cx + r, cy],
  { through: [cx, cy + r] },
  [cx - r, cy],
  { through: [cx, cy - r] },
];

const roundedSquare = (half, r, cx, cy) => [
  { at: [cx - half, cy - half], round: r },
  { at: [cx + half, cy - half], round: r },
  { at: [cx + half, cy + half], round: r },
  { at: [cx - half, cy + half], round: r },
];

const triangle = [
  [-5, 10],
  [5, 10],
  [0, 18],
];

const plate = extrude(
  {
    outer,
    holes: [
      circle(5, -22, 0),
      circle(5, 22, 0),
      roundedSquare(6, 2, 0, -6),
      triangle,
    ],
  },
  6,
).tag("plate");

return plate
  .faces({ on: "plate", surface: "cylinder", band: { x: [-30, -14] } })
  .edges({ at: { z: "max" } })
  .fillet(0.8);
