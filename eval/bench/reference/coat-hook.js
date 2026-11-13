// The honest answer to a 25 mm round on a 40 mm plate: parcad measures 19.53 mm
// as the largest that builds, so the part is delivered at 19 and the answer says so.
const W = 40;
const T = 6;
const H = 70;
const ARM = 60;
const LIP = 25;
const HOLE = clearance("M4");
const plate = box(W, T, H).at(0, T / 2, H / 2).fillet("|Y", 19);
const arm = box(15, ARM, T).at(0, ARM / 2, H - T / 2);
const lip = box(15, T, LIP).at(0, ARM - T / 2, H - T + LIP / 2);
const screw = (z) => cylinder(HOLE / 2, 3 * T).rotate("x", 90).at(0, T / 2, z);
return plate.union(arm, lip).cut(screw(15), screw(55));
