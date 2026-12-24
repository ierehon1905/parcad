// A 120 mm wide board cut along y: two dovetails, one to each half of the width.
const board = box(120, 300, 8).at(0, 0, 4);
const [near, far] = board.splitAt(-20, { up: "y", seam: "dovetail", gap: 0.15 });
return { near, far };
