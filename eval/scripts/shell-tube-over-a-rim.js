// A tube leaves a drum so near the rim that the 3 mm round rolls over the edge:
// where the drum's side has run out the ball rests on the rim itself, and its
// round meets the top at a crease. Moved in by the wall, the round's underside
// and the top, no neighbours before, cross each other.
const drum = cylinder(20, 50).tag("drum");
const tube = cylinder(6, 45).at(0, 0, 22.5).rotate("y", 50).at(0, 0, -3).tag("tube");
const joined = union(drum, tube);
const rounded = joined.edges({ between: ["drum", "tube"] }).fillet(3);
return rounded.shell(1, { open: rounded.faces({ facing: "-z", at: { z: "min" } }).expect({ count: 1 }) });
