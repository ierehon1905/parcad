// Op::Place on post-cut pocket floor (faces().frame()), stepped-union cardinal
// .face("+z"), post-boolean .edge("-y"), and post-fillet BoxSides alignment.
const base = union(
  box(40, 30, 6).in(frame(), "bottom"),
  box(16, 30, 4).at(-12, 0, 8),
).cut(box(18, 20, 4).at(6, 0, 5).tag("pocket"));

const floor = base.faces({ on: "pocket", facing: "+z" }).expect({ count: 1 }).frame();
const boss = cylinder(3, 5).in(floor, "bottom").tag("boss");

// Stepped union has three +z faces (z = 3, 6, 10); .face("+z") selects the outermost (z = 10).
const topStep = base.face("+z");
const clip = box(8, 10, 4)
  .edges({ parallel: "z" })
  .fillet(1)
  .in(topStep.edge("-y"), "bottom front")
  .tag("clip");

return base.union(boss, clip);
