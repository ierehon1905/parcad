// A lid on four screws, their holes chamfered. The back pair stands mirrored about
// x = 0; the front pair does not: the left one sits 16 mm further back and
// 2.2 mm nearer the middle, as a screw moved round something inside would.
// The two vents mirror.
const plate = extrude([
  { at: [-36, -60], round: 6 },
  { at: [36, -60], round: 6 },
  { at: [36, 40], round: 12 },
  { at: [-36, 40], round: 12 },
], 3);
const screws = [
  [-18, 30],
  [18, 30],
  [-28.8, 18],
  [31, 2],
];
const holes = screws.map(([x, y]) => cylinder(1.7, 8).at(x, y, 0));
const vents = [-12, 12].map((x) => cylinder(2.5, 8).at(x, -50, 0));
return plate.cut(...holes, ...vents).edges({ adjacentTo: { faceNormal: "+z" } }).chamfer(0.4);
