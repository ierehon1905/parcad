// Six equal flat ellipsoids turned about one point, 30 degrees
// apart. Every two mirror each other, so their surfaces are tangent at two
// points and the line they cross on crosses itself there.
const reach = 7.5;
const ellipsoid = sphere(1).scale(11, 2.2, 1.5).at(reach, 0, 0);
const turns = [15, 45, 75, 105, 135, 165];
return union(...turns.map((degrees) => ellipsoid.rotate("z", degrees)));
