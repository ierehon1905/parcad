// cut-with-a-redundant-tool on a body in two pieces: a small tool wholly
// inside the pocket another tool of the same cut makes. It leaves no face and
// its skin is 4 mm from the pocket's walls, but it lies inside the material,
// so it is not a miss. Closed form: 2·20·20·6 − 10·10·6 = 4200 mm³.
const left = box(20, 20, 6).at(-20, 0, 3);
const right = box(20, 20, 6).at(20, 0, 3);
const pocket = box(10, 10, 20).at(-20, 0, 3);
const inside = box(2, 2, 2).at(-20, 0, 3);
return union(left, right).cut(pocket, inside);
