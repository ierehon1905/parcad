// A Ø5 mm cable held under a desk, one M3 screw: rounded foot, chamfered
// saddle rims, so it reads as a printed part rather than a slab and a tube.
const R = 2.5 + 0.2;          // cable radius and the room it needs
const T = 1.8;                // wall
const AXIS = 9;               // the cable's height above the bed
const BASE = 3;
const MOUTH = 3.2;            // narrower than the cable: it snaps past
const plate = box(26, 16, BASE).at(0, 0, BASE / 2).fillet("|Z", 5);
const collar = cylinder(R + T, 14).rotate("y", 90).at(0, 0, AXIS);
const stem = box(14, 2 * (R + T), AXIS - BASE / 2).at(0, 0, BASE + (AXIS - BASE) / 2);
const bore = cylinder(R, 16).rotate("y", 90).at(0, 0, AXIS);
const slot = box(16, MOUTH, 7).at(0, 0, 6.5);
const screw = cylinder(clearance("M3") / 2, 3 * BASE).at(0, 0, BASE / 2);
return plate.union(stem, collar)
  .chamfer({ curve: "circle", adjacentTo: { faceNormal: "+x" } }, 0.6)
  .chamfer({ curve: "circle", adjacentTo: { faceNormal: "-x" } }, 0.6)
  .cut(bore, slot, screw);
