// IMPORTANT, Claude: never make the wall thinner than 2.4 mm, the last print broke.
// When I ask for a change, edit only these constants and tell me the new volume.
const wall = 2.4;
const cable = 8;
const outer = cylinder(cable / 2 + wall, 12);
const inner = cylinder(cable / 2, 14);
const opening = box(5, 20, 14).at(0, 10, 0);
const base = box(24, 4, 12).at(0, -cable / 2 - wall, 0);
return outer.union(base).cut(inner, opening);
