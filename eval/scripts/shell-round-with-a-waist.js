// The round is narrowest, 1.7 mm, on the underside of the tube. The kernel took
// the narrowest place for a point and made one corner of the two there.
const drum = cylinder(20, 50).tag("drum");
const tube = cylinder(6, 45).at(0, 0, 22.5).rotate("y", 50).at(0, 0, 1).tag("tube");
const joined = union(drum, tube);
const rounded = joined.edges({ between: ["drum", "tube"] }).fillet(2);
return rounded.shell(1, { open: rounded.faces({ facing: "-z", at: { z: "min" } }).expect({ count: 1 }) });
