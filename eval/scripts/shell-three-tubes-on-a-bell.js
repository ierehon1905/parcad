// A turned bell with three tubes blended into its side, hollow, open below and at
// every mouth. The crown closes to a point, where an offset surface keeps a list
// that several threads read at once; about one build in eight stopped there.
const crown = { spline: [[20, 14]], start: [0, 1], end: [-1, 0] };
const bell = revolve([[0, 0], [24, 0], crown, [0, 30]]).tag("bell");
const upright = cylinder(5, 40).at(0, 0, 20);
const tube = upright.rotate("y", 50).at(0, 0, 10).tag("tube");
const joined = union(bell, tube, tube.rotate("z", 120), tube.rotate("z", 240));
const rounded = joined.edges({ between: ["bell", "tube"] }).fillet(2);
return rounded.shell(1, { open: rounded.faces({ surface: "plane" }).expect({ count: 4 }) });
