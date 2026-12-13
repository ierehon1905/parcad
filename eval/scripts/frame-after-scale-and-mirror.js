// A face read through a scale and a mirror: a 20 × 10 × 4 block stretched to
// 40 long and mirrored, and a boss standing on the face that now points -x.
const plate = box(20, 10, 4).scale(2, 1, 1).at(30, 0, 2).mirror("x");
const boss = cylinder(1.5, 6).at(0, 0, 3).in(plate.face("-x"));
return plate.union(boss);
