// One edge of a short wedge, smoothed up to ends that lean 22 degrees along it. The
// walls touch the blend to one side of the edge, so the blend meets the leaning ends
// past the edge's own length: further the larger the radius, however short the edge.
const length = 60;
const half = (30 * Math.PI) / 180;
const halfBase = length * Math.sin(half);
const height = length * Math.cos(half);
const leaningSlab = box(400, 400, 10).rotate("x", 22);
return extrude([[-halfBase, 0], [halfBase, 0], [0, height]], 400)
  .intersect(leaningSlab)
  .edges({ parallel: "z", at: { y: "max" } })
  .expect({ count: 1 })
  .smooth(4);
