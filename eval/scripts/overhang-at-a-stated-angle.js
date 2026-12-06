// The bracket of overhang-at-the-default-angle.js, keep the two drawn alike,
// with the brief stating that the user's printer prints down to 30° from the
// bed without support. Its 40° underside is steeper than that, so nothing
// here is overhang.
brief({ overhangFromBedDeg: 30 });
const slope = 40;
const reach = 30;
const rise = reach * Math.tan((slope * Math.PI) / 180);
const side = [[0, 0], [10, 0], [10, 10], [10 + reach, 10 + rise], [10 + reach, 40], [0, 40]];
return extrude(side, 20).rotate("x", 90).tag("bracket");
