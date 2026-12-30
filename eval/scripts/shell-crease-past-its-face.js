// The round's surface runs on past the end of its face, and its crease lies out
// there, not on the part.
const drum = cylinder(20, 50).tag("drum");
const tube = cylinder(6, 45).at(0, 0, 22.5).rotate("y", 50).at(0, 0, 1).tag("tube");
const joined = union(drum, tube);
const rounded = joined.edges({ between: ["drum", "tube"] }).fillet(1);
return rounded.shell(1, { open: rounded.faces({ facing: "-z", at: { z: "min" } }).expect({ count: 1 }) });
