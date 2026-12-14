// A keel printed glue face down, as drawn: an M4 axle bore along x through
// it, and beside it two round seats a T-bar runs in. All three holes lie on
// their side, and each roof faces down 45° each side of its top.
const keelWidth = 14;
const keel = box(keelWidth, 30, 20).at(0, 0, 10);
const axleHeight = 12;
const axle = holeFor("M4", keelWidth, { through: true }).rotate("y", 90).at(keelWidth / 2, 0, axleHeight).tag("axle_bore");
const seatRadius = 2.1;
const seatHeight = 4;
const seatOffset = 8;
const seat = (y) => cylinder(seatRadius, keelWidth + 2).rotate("y", 90).at(0, y, seatHeight).tag("seat");
return keel.cut(axle, seat(-seatOffset), seat(seatOffset));
