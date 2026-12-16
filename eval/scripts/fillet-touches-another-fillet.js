const plate = box(80, 60, 10).at(0, 0, 5);
const left = cylinder(9, 30).at(-13, 0, 20);
const right = cylinder(9, 30).at(13, 0, 20);
return union(plate, left, right).fillet(4, { dihedral: "concave" });
