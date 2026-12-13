// An M5 clearance hole square to a wall leaning 15° back, 25 mm up its front
// face from the base: the middle of a 50 mm wall's front face.
const base = box(60, 40, 5).at(0, 0, 2.5);
const wall = box(60, 5, 50).at(0, 2.5, 25).in(base.face("+z").edge("+y").at(0, -8).tilt(15, "+y"));
return base.union(wall).cut(cylinder(clearance("M5") / 2, 20).in(wall.face("-y")));
