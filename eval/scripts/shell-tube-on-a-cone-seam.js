// A tube blended to a cone over the cone's seam. The round ends on the seam, its
// curve 6e-7 of a radian past it, and the cone moved in by the wall began there.
const cone = revolve([[0, 0], [24, 0], [20, 30], [0, 30]]).tag("cone");
const tube = cylinder(5, 30).at(0, 0, 25).rotate("y", 90).at(0, 0, 14).tag("tube");
const joined = union(cone, tube);
const rounded = joined.edges({ between: ["cone", "tube"] }).fillet(2);
return rounded.shell(1, { open: rounded.faces({ facing: "-z", at: { z: "min" } }).expect({ count: 1 }) });
