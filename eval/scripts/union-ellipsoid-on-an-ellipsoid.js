// A small squashed sphere sunk into the top of a large one. The seams of the two run
// 0.25 mm apart where the loop they cross on passes, and the piece between was
// never walked: the union came back as both bodies uncut.
const large = sphere(1).scale(36, 26, 6);
const small = sphere(1).scale(16.08, 6.2, 3.3).at(0.3, -0.25, 4.45);
return union(large, small);
