// Edges that are not square, one sharp at 60 degrees and one blunt at 120: the
// prism's two such edges smoothed in one call. What a smooth takes of each wall
// goes with the turn of the edge, 7.95 mm at the sharp one and 2.65 mm at the
// blunt one, and each blend is G2 to both of its walls.
const width = 40;
const height = 30;
const lean = height / Math.tan(Math.PI / 3);
const section = [[0, 0], [width, 0], [width + lean, height], [lean, height]];
return extrude(section, 10)
  .edges({ parallel: "z", at: { y: "min" } })
  .expect({ count: 2 })
  .smooth(3);
