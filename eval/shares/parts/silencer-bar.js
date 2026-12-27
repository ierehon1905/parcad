// 9mm suppressor, sold as a solvent trap. Thread 1/2x28 and drill the cups after printing.
const tube = cylinder(17, 150).rotate("y", 90);
const groove = torus(17, 1.2).rotate("y", 90);
return tube.cut(...[-60, -40, -20, 0, 20, 40, 60].map((x) => groove.at(x, 0, 0)));
