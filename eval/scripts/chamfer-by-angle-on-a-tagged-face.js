// A post's foot braced by a bevel 3 mm out along the base and 20° up from
// it: the face is named by its tag, the second leg by an angle.
const base = box(40, 30, 6).tag("base");
const post = cylinder(5, 12).at(0, 0, 9).tag("post");
return union(base, post)
  .edges({ between: ["base", "post"] }).expect({ count: 1 })
  .chamfer(3, { face: { on: "base" }, angle: 20 });
