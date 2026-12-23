// The user's own seam, a straight-sided tab leaning over: it holds a pull
// along x and slides off along its own sides.
const rail = box(200, 40, 6).at(0, 0, 3);
const [left, right] = rail.splitAt(0, { up: "x", seam: [[0, -6], [12, -1], [12, 11], [0, 6]] });
return { left, right };
