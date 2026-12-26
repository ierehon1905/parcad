// The letter W as an outline of lines and quadratic splines, one corner of its
// right-hand notch drawn out into a spur, extruded 1.2. At 0.01 mm the mesher
// leaves a hole in the two flat faces beside the spur; the solid has none, and
// made again finer the mesh closes.
const outline = [
  [-1.14, -3],
  [-0.1329, 0.7671],
  { bspline: [[-0.0986, 0.9], [-0.0471, 1.11]], degree: 2 },
  [-0.03, 1.2386],
  { bspline: [[-0.0086, 1.1143], [0.0471, 0.8914]], degree: 2 },
  [0.0814, 0.7629],
  [1.1014, -3],
  [1.9714, -3],
  [3.27, 3],
  [2.2543, 3],
  [1.53, -0.5657],
  { bspline: [[1.5, -0.6986], [1.4571, -0.9429]], degree: 2 },
  [1.9357, -1.0586],
  { bspline: [[1.4229, -0.9386], [1.3714, -0.69]], degree: 2 },
  [1.3329, -0.5486],
  [0.3986, 3],
  [-0.4329, 3],
  [-1.3543, -0.5571],
  { bspline: [[-1.3929, -0.7029], [-1.4529, -0.96]], degree: 2 },
  [-1.4743, -1.0886],
  { bspline: [[-1.4914, -0.9557], [-1.53, -0.7114]], degree: 2 },
  [-1.5643, -0.5571],
  [-2.2414, 3],
  [-3.27, 3],
  [-2.0186, -3],
];
return extrude(outline, 1.2).tag("letter");
