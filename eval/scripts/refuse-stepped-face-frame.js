// A stepped union has two +z faces at different heights: faces({ facing: "+z" }).frame()
// without narrowing must refuse and name shape.faces(...).frame().
const stepped = union(
  box(30, 20, 6).in(frame(), "bottom"),
  box(10, 10, 6).at(0, 0, 9),
);
return box(4, 4, 4).in(stepped.faces({ facing: "+z" }).frame(), "bottom");
