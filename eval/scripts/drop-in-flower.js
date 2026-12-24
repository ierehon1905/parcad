// A round tile with a rounded ring and a flower let into it: one piece with a hole, one with a curved outline.
const petal = (turn) => cylinder(6, 3).at(9 * Math.cos(turn), 9 * Math.sin(turn), 6.5);
const petals = [0, 1, 2, 3, 4].map((i) => petal((i * 2 * Math.PI) / 5));
const flower = union(cylinder(8, 3).at(0, 0, 6.5), ...petals);
const ring = cylinder(26, 3).cut(cylinder(21, 5)).at(0, 0, 6.5).fillet(0.8, ">Z");
return dropIn({ tile: cylinder(32, 8).at(0, 0, 4), ring, flower });
