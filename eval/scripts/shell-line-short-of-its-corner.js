// Two inner walls meet at 0.15 degrees in a corner, so the line where they cross
// came out 0.0013 mm short of it and the cavity did not close.
const block = box(40, 50, 50).tag("block");
const tube = cylinder(6, 45).at(0, 0, 22.5).rotate("y", 50).at(0, 0, 6).tag("tube");
const joined = union(block, tube);
const rounded = joined.edges({ between: ["block", "tube"] }).fillet(2);
return rounded.shell(1, { open: rounded.faces({ facing: "-z", at: { z: "min" } }).expect({ count: 1 }) });
