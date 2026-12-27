const head = cylinder(40, 5);
const ears = [-1, 1].map((side) => cylinder(24, 5).at(side * 38, 42, 0));
return union(head, ...ears);
