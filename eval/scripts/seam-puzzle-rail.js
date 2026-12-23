// A 300 mm rail in two halves for a 256 mm bed. The seam is a jigsaw piece's
// edge, one curve from side to side, and the halves lock with no glue.
const rail = box(300, 40, 6).at(0, 0, 3);
const [left, right] = rail.splitAt(0, { up: "x", seam: "puzzle" });
return { left, right };
