// Refusal: two holes overlap each other.
const outer = [[-30, -20], [30, -20], [30, 20], [-30, 20]];
const circle = (r, cx, cy) => [
  [cx + r, cy],
  { through: [cx, cy + r] },
  [cx - r, cy],
  { through: [cx, cy - r] },
];
return extrude({ outer, holes: [circle(6, -4, 0), circle(6, 4, 0)] }, 4);
