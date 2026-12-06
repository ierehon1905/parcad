// A boss standing on the bed, its bed rim chamfered 1 mm at 45°: the bevel
// drawn so a round foot prints without support, and one cone. Its triangles
// are chords of that cone and lean 44.3° and 45.7° by turns, which the print
// check used to read as half the cone overhanging.
const boss = cylinder(15, 6).at(0, 0, 3).tag("boss");
return boss.edges("<Z").expect({ count: 1 }).chamfer(1);
