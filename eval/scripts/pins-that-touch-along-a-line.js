// Two pins side by side whose walls touch along a line, each ending a little
// past the other, so the line is inside both walls. They are two solids.
const tall = cylinder(0.5, 7).at(6, -5, 7);
const short = cylinder(0.5, 3).at(6, -6, 4);
return tall.union(short);
