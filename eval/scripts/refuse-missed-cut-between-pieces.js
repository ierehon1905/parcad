// A cutter in the gap between the two pieces of a body: inside the body's
// bounding box, 3 mm from either piece, touching neither. Still a miss, and
// the refusal says how far apart, because the two extents it prints overlap.
const left = box(10, 10, 3).at(-10, 0, 1.5);
const right = box(10, 10, 3).at(10, 0, 1.5);
const stray = box(4, 4, 2).at(0, 0, 1.5).intersect(box(4, 8, 2).at(0, 0, 1.5));
return union(left, right).cut(stray);
