// A barrel, widest in its middle, goes into no pocket straight.
const barrel = union(cone(5, 8, 3).at(0, 0, 5.5), cone(8, 5, 3).at(0, 0, 8.5));
return dropIn({ base: box(40, 40, 10).at(0, 0, 5), barrel });
