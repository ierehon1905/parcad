// An M2 clearance and an M3 self-tapping pilot are both 2.4, and so is a peg
// hole the script writes out itself. Each helper's number is followed to the
// cylinder it ends in, so the reply gives each hole its own name and leaves
// the peg's alone. The M4 screw's hole has the printer's 0.1 added by hand.
const screw = clearance("M2");
const pilot = holeDiameter("M3", "self-tap");
const hand = clearance("M4") + 0.1;
const PEG = 2.4;
return box(60, 20, 6).at(0, 0, 3).cut(
  cylinder(screw / 2, 8).at(-24, 0, 3),
  cylinder(pilot / 2, 8).at(-12, 0, 3),
  cylinder(pilot / 2, 8).at(0, 0, 3),
  cylinder(PEG / 2, 8).at(12, 0, 3),
  cylinder(hand / 2, 8).at(24, 0, 3),
);
