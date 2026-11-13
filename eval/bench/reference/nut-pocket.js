// A captive M4 nut: it slides in from the front flats-first, a bolt reaches it
// from below, and the pocket's flats stop it turning.
const FIT = 0.2;
const ACROSS = 7.0;
const THICK = 3.2;
const MID = 5.6;                   // the nut's mid-thickness: underside at 4 mm
const FLATS_TO_THE_SIDE = 30;      // so the slot it slides through is 7 mm, not 8.1
const hex = (across, t) => ngon(6, across, t, { across: "flats" })
  .rotate("z", FLATS_TO_THE_SIDE).at(0, 0, MID);
const block = box(50, 30, 10).at(0, 0, 5);
const mouth = box(ACROSS + 2 * FIT, 24, THICK + 2 * FIT).at(0, 12, MID);
const bolt = cylinder(clearance("M4") / 2, 24).at(0, 0, 5);
const bracket = block.cut(hex(ACROSS + 2 * FIT, THICK + 2 * FIT), mouth, bolt);
const nut = hex(ACROSS, THICK).reference();
return { bracket, nut };
