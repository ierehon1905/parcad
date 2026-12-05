// An M3 cap screw from below, printed as drawn: the head's Ø6.5 pocket is
// 3.5 mm deep in the face on the bed, and its roof has the Ø3.4 hole in it.
const plate = box(20, 20, 8).at(0, 0, 4).tag("plate");
const head = cylinder(3.25, 3.5).at(0, 0, 1.75).tag("head");
const shank = cylinder(1.7, 10).at(0, 0, 4).tag("shank");
return plate.cut(head, shank).bridgeHoles();
