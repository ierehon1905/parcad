const plate = box(60, 60, 10).at(0, 0, 5);
const post = cylinder(9, 30).at(-17, 0, 20);
return union(plate, post).chamfer(4, { dihedral: "concave" });
