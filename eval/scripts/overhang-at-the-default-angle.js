// A shelf bracket whose arm is carried on a sloped underside, 40° from the
// bed: between Bambu Studio's default threshold (30°) and the 45° the print
// check measures at when the brief states none. Measured here at the
// default, where that underside is overhang. overhang-at-a-stated-angle.js
// is the same bracket with brief({ overhangFromBedDeg: 30 }); keep the two
// drawn alike.
const slope = 40;
const reach = 30;
const rise = reach * Math.tan((slope * Math.PI) / 180);
const side = [[0, 0], [10, 0], [10, 10], [10 + reach, 10 + rise], [10 + reach, 40], [0, 40]];
return extrude(side, 20).rotate("x", 90).tag("bracket");
