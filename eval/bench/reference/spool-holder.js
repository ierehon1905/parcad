// A 1 kg spool turns on a bar 120 mm up, between two rounded uprights on a
// rounded foot. The spine that braces them stays under the spool rim at z = 20.
const AXIS = 120;
const BAR_R = 20;
const ARM = 40;                 // half the gap the 68 mm spool turns in
const T = 10;
const foot = box(220, 150, 8).at(0, 0, 4).fillet("|Z", 25);
const upright = (y) => box(60, T, AXIS + BAR_R).at(0, y, (AXIS + BAR_R) / 2)
  .fillet("|Y", 20);
const bar = cylinder(BAR_R, 2 * ARM + 2 * T).rotate("x", 90).at(0, 0, AXIS);
const spine = box(26, 2 * ARM + 2 * T, 15).at(0, 0, 7.5).fillet("|Y", 6);
return foot.union(upright(ARM + T / 2), upright(-ARM - T / 2), spine, bar);
