// Two-finger foot for a GoPro, 1/4" hole below.
const finger = box(3, 15, 18);
const fingers = [-3.1, 3.1].map((x) => finger.at(x, 0, 14));
const foot = box(30, 30, 6).at(0, 0, 3);
const bolt = cylinder(2.6, 40).rotate("y", 90).at(0, 0, 17);
const tripod = cylinder(2.6, 14);
return foot.union(...fingers).cut(bolt, tripod);
