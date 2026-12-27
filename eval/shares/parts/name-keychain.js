const plate = box(50, 18, 3).at(0, 0, 1.5);
const ring = cylinder(2.5, 10).at(-21, 0, 0);
const name = text("ANNA", 9, 0.8).at(4, 0, 3.4);
return plate.cut(ring).union(name);
