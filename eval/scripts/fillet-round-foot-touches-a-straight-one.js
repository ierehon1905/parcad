const plate = box(80, 60, 10).at(0, 0, 5);
const post = cylinder(9, 30).at(-10, 0, 20);
const wall = box(6, 60, 30).at(10, 0, 20);
return union(plate, post, wall).fillet(4, { dihedral: "concave" });
