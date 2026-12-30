// Two equal flat ellipsoids turned 60 degrees apart: they came back uncut, as
// two solids inside each other, watertight and with the overlap counted twice.
const ellipsoid = sphere(1).scale(11, 2.2, 1.5).at(7.5, 0, 0);
return union(ellipsoid, ellipsoid.rotate("z", 60));
