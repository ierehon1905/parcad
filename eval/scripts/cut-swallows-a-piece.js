// A body in two pieces, and a tool that holds the left one whole. The cut
// leaves no seam and no face of the tool, and the tool's skin is 3.5 mm from
// the piece inside it, which read as a miss once the tool was an intersection:
// a compound, that the kernel's distance does not look inside.
// Closed form: the right piece alone, 10·10·3 = 300 mm³.
const left = box(10, 10, 3).at(-10, 0, 1.5);
const right = box(10, 10, 3).at(10, 0, 1.5);
const swallow = box(40, 40, 10).at(-20, 0, 1.5).intersect(box(40, 80, 10).at(-20, 0, 1.5));
return union(left, right).cut(swallow);
