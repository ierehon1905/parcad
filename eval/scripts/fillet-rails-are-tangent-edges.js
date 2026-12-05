// A slab over a squircle plan: straight sides joined by quintic corners whose
// first three poles lie on each side, so the wall keeps its curvature across
// every join and is one smooth surface in eight pieces.
// fillet(1.5) around the top is a strip of constant radius: it meets the top
// and the wall tangent with a step in curvature, so each of its sixteen rails
// is an edge, and none of the eight joins between its pieces is.
const halfWidth = 30;
const halfDepth = 20;
const corner = 12;
const near = 0.35 * corner;
const far = 0.7 * corner;
// The corner at (cx, cy), from the end of one straight side to the start of the next.
function round(cx, cy, alongXFirst) {
  const sx = Math.sign(cx);
  const sy = Math.sign(cy);
  const poles = [
    [cx - sx * far, cy],
    [cx - sx * near, cy],
    [cx, cy - sy * near],
    [cx, cy - sy * far],
  ];
  return { bezier: alongXFirst ? poles : poles.reverse() };
}
const plan = [
  [-(halfWidth - corner), -halfDepth],
  [halfWidth - corner, -halfDepth],
  round(halfWidth, -halfDepth, true),
  [halfWidth, -(halfDepth - corner)],
  [halfWidth, halfDepth - corner],
  round(halfWidth, halfDepth, false),
  [halfWidth - corner, halfDepth],
  [-(halfWidth - corner), halfDepth],
  round(-halfWidth, halfDepth, true),
  [-halfWidth, halfDepth - corner],
  [-halfWidth, -(halfDepth - corner)],
  round(-halfWidth, -halfDepth, false),
];
return extrude(plan, 8)
  .edges({ at: { z: "max" } })
  .fillet(1.5);
