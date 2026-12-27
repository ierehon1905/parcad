// four fingers, fills the palm
const bar = box(100, 34, 12);
const palm = box(80, 20, 12).at(0, -26, 0);
const rings = [-36, -12, 12, 36].map((x) => cylinder(14, 12).at(x, 12, 0));
const marks = [-36, -12, 12, 36].map((x) => cylinder(10, 2).at(x, 12, 6));
return union(bar, palm, ...rings).cut(...marks);
