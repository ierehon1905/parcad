// The doll's chair split where print_check offers: the seat and its back over
// the plane at 35, and under it the four legs one at a time, in order along x
// and then y.
const leg = (x, y) => cylinder(3, 35).at(x, y, 17.5).tag("leg");
const seat = box(40, 40, 5).at(0, 0, 37.5).tag("seat");
const back = box(40, 5, 40).at(0, 17.5, 60).tag("back");
const chair = union(seat, back, leg(-16, -16), leg(16, -16), leg(-16, 16), leg(16, 16));
const [under, over] = chair.splitAt(35);
const [leftFront, leftRear, rightFront, rightRear] = under.pieces(4);
return { seat: over, leftFront, leftRear, rightFront, rightRear };
