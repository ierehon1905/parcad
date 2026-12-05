// Every outside edge of a block, with the distance on the underside: the
// four bed edges have that face, the four uprights and the top four do not.
return box(40, 30, 10).edges({ dihedral: "convex" }).chamfer(1.2, { face: "-z", other: 0.4 });
