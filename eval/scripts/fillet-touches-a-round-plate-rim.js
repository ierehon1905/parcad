const plate = cylinder(30, 10).at(0, 0, 5);
const post = cylinder(9, 30).at(17, 0, 20);
return union(plate, post).fillet(4, { dihedral: "concave" });
