// The sharp edge of a wedge, 20 degrees inside, smoothed. The blend starts 26 mm
// down each wall and turns through 160 degrees in the last few of them.
const length = 60;
const half = (10 * Math.PI) / 180;
const halfBase = length * Math.sin(half);
const height = length * Math.cos(half);
return extrude([[-halfBase, 0], [halfBase, 0], [0, height]], 10)
  .edges({ parallel: "z", at: { y: "max" } })
  .expect({ count: 1 })
  .smooth(3);
