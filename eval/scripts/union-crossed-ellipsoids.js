// One flat ellipsoid and the same one turned a quarter about its own
// middle. They touch at the poles of both, where the line they cross on
// crosses itself; it came back one body 17% too heavy, with walls of 0 mm.
const ellipsoid = sphere(1).scale(11.47, 2.66, 0.83);
return union(ellipsoid, ellipsoid.rotate("z", 90));
