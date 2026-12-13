// A 40° point drawn in one outline, standing the way the part prints: a corner, whose
// point a slicer leaves off where it is narrower than the 0.3 mm floor.
const half = 20 * Math.tan(20 * Math.PI / 180);
return extrude([[0, 0], [20, -half], [20, half]], 3).at(0, 0, 1.5);
