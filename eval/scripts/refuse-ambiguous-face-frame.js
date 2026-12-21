// Two equal-height towers share the outermost +z plane: .face("+z") must refuse
// and direct the caller to shape.faces({ ... }).expect({ count: 1 }).frame().
const towers = union(
  box(30, 10, 4).in(frame(), "bottom"),
  box(8, 8, 10).at(-10, 0, 9),
  box(8, 8, 10).at(10, 0, 9),
);
return box(4, 4, 4).in(towers.face("+z"), "bottom");
