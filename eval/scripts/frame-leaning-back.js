// A phone stand placed by frames: a back leaning 25° from upright, hinged on a
// line 20 mm in from the base's back edge, and a lip 1 mm in front of where an
// 11 mm phone lying on the back meets the base.
const base = box(80, 70, 6).at(0, 0, 3);
const hinge = base.face("+z").edge("+y").at(0, -20).tilt(25, "+y");
const back = box(80, 4, 100).at(0, 2, 50).in(hinge);
const phone = box(75, 11, 150).at(0, -5.5, 75).in(hinge);
const toe = phone.face("-y").edge("-y");
const lip = box(80, 4, 10).at(0, -2, 5).in(base.face("+z").at(0, toe.origin[1] - 1));
return union(base, back, lip);
