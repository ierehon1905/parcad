// A Pi 5 on four posts: the board's underside lands at z = 5, pegs through its holes.
const HX = 29;
const HY = 24.5;
const PLATE = 3;
const STAND = 5;
const PEG = 2.5;
const plate = box(97, 68, PLATE).at(0, 0, PLATE / 2).fillet("|Z", 6);
const post = (x, y) => cylinder(3.5, STAND - PLATE).at(x, y, (PLATE + STAND) / 2)
  .union(cylinder(PEG / 2, 3.4).at(x, y, STAND + 1.7));
return plate.union(post(HX, HY), post(-HX, HY), post(HX, -HY), post(-HX, -HY));
