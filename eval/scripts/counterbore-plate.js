// A cover plate held by one M3 cap screw: 20 x 20 x 8, the screw's head sunk
// 3.5 mm into one face and its shank through to the other.
const plate = box(20, 20, 8).at(0, 0, 4).tag("plate");
const head = cylinder(3.25, 3.5).at(0, 0, 1.75).tag("head");
const shank = cylinder(1.7, 10).at(0, 0, 4).tag("shank");
return plate.cut(head, shank);
