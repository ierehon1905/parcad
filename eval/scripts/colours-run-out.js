// Three ways a colour runs out to nothing against the one printed beside it, on one 40 x 40 x 3 plate, every colour 1.2 mm high.
const plate = box(40, 40, 3).at(0, 0, 1.5);
// A 30 x 4 field cut corner to corner: two triangles of 60 mm², each with a point of atan(4 / 30) = 7.59° at both ends of the cut.
const rising = extrude([[-15, 2], [15, 2], [-15, 6]], 1.2).at(0, 0, 3.6);
const falling = extrude([[15, 2], [15, 6], [-15, 6]], 1.2).at(0, 0, 3.6);
// What both lie on one side of, so the points have a colour on either hand.
const below = box(34, 6, 1.2).at(0, -1, 3.6);
// A field drawn on as a stripe 8 mm long and 0.1 mm wide, its other side in the open.
const field = box(20, 6, 1.2).at(-4, -11, 3.6).union(box(8, 0.1, 1.2).at(10, -8.05, 3.6));
const over = box(34, 4, 1.2).at(0, -6, 3.6);
return { art: printedTogether({ plate, rising, falling, below, field, over }) };
