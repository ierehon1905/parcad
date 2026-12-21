// A Ø20 tube whose Ø18 bore is set 1 mm off its axis, so the two circles touch
// at [10, 0]: the wall runs out to nothing along the line x = 10, y = 0. The
// solid meets itself there, four faces at one edge, and has nothing to print.
const tube = cylinder(10, 30).tag("tube");
const bore = cylinder(9, 40).at(1, 0, 0).tag("bore");
return tube.cut(bore);
