const plate = box(80, 60, 10).at(0, 0, 5);
const post = cylinder(9, 30).at(-10, 0, 20);
const pocket = box(10, 20, 30).at(8, 0, 5);
return union(plate, post).cut(pocket).fillet(4, { dihedral: "concave" });
