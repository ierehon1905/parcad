// A rail in three, each seam numbered under both of its sides; the hole under the first one keeps the number off it.
const rail = box(360, 40, 8).at(0, 0, 4).cut(cylinder(8, 20).at(-85, 0, 0));
const [a, rest] = rail.splitAt(-60, { up: "x", seam: "puzzle", mark: true });
const [b, c] = rest.splitAt(60, { up: "x", seam: "dovetail", mark: true });
return { a, b, c };
