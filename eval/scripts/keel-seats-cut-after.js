// eval/scripts/keel-one-bore-teardrop.js with the seats cut after the
// teardrop: `on` names the bore, so the order of the cuts and the call
// changes nothing.
const keelWidth = 14;
const keel = box(keelWidth, 30, 20).at(0, 0, 10);
const axleHeight = 12;
const axle = holeFor("M4", keelWidth, { through: true }).rotate("y", 90).at(keelWidth / 2, 0, axleHeight).tag("axle_bore");
const seatRadius = 2.1;
const seatHeight = 4;
const seatOffset = 8;
const seat = (y) => cylinder(seatRadius, keelWidth + 2).rotate("y", 90).at(0, y, seatHeight).tag("seat");
return keel.cut(axle).teardropHoles({ on: "axle_bore" }).cut(seat(-seatOffset), seat(seatOffset));
