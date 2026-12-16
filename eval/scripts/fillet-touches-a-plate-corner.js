const toCorner = 30;
const footRadius = 13;
const postAt = toCorner - footRadius / Math.SQRT2;
const plate = box(60, 60, 10).at(0, 0, 5);
const post = cylinder(9, 30).at(postAt, postAt, 20);
return union(plate, post).fillet(4, { dihedral: "concave" });
