// The keel with only its axle bore pointed: the tag on the bore's cutter is
// what `on` names, so the seats a T-bar runs in stay round wherever they are
// cut. eval/scripts/keel-seats-cut-after.js is the same part with the seats
// cut after the call, and builds the same solid.
const keelWidth = 14;
const keel = box(keelWidth, 30, 20).at(0, 0, 10);
const axleHeight = 12;
const axle = holeFor("M4", keelWidth, { through: true }).rotate("y", 90).at(keelWidth / 2, 0, axleHeight).tag("axle_bore");
const seatRadius = 2.1;
const seatHeight = 4;
const seatOffset = 8;
const seat = (y) => cylinder(seatRadius, keelWidth + 2).rotate("y", 90).at(0, y, seatHeight).tag("seat");
return keel.cut(axle, seat(-seatOffset), seat(seatOffset)).teardropHoles({ on: "axle_bore" });
