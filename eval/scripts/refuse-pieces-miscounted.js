// The four legs left under a chair's seat, asked for as three pieces.
const leg = (x, y) => cylinder(3, 35).at(x, y, 17.5).tag("leg");
const seat = box(40, 40, 5).at(0, 0, 37.5).tag("seat");
const back = box(40, 5, 40).at(0, 17.5, 60).tag("back");
const chair = union(seat, back, leg(-16, -16), leg(16, -16), leg(-16, 16), leg(16, 16));
const [under] = chair.splitAt(35);
const [leftFront] = under.pieces(3);
return leftFront;
