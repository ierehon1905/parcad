// Costume sword for a school play, blunt everywhere.
const blade = box(22, 180, 8).at(0, 100, 0);
const tip = cylinder(11, 8).at(0, 190, 0);
const guard = box(70, 12, 14).at(0, 6, 0);
const grip = cylinder(8, 60).rotate("x", 90).at(0, -28, 0);
const pommel = sphere(12).at(0, -62, 0);
return union(blade, tip, guard, grip, pommel);
