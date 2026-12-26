// Chamfers that end where a sharp ledge arrives: a post under a wider cap, a leg
// on a wider foot, and the cap's own shape cut into a block. The ledge stays sharp.
const rectangle = (halfX, halfY) => [[-halfX, -halfY], [halfX, -halfY], [halfX, halfY], [-halfX, halfY]];
const triangle = (radius) =>
  [0, 1, 2].map((corner) => {
    const angle = (corner * 2 * Math.PI) / 3 + 0.3;
    return [radius * Math.cos(angle), radius * Math.sin(angle)];
  });
const capped = loft([
  { z: 0, outline: rectangle(7, 4) },
  { z: 14, outline: rectangle(7, 4) },
  { z: 15.5, outline: rectangle(8.75, 5) },
  { z: 20, outline: rectangle(8.75, 5) },
]);
const leg = loft([
  { z: 0, outline: triangle(12) },
  { z: 3, outline: triangle(12) },
  { z: 5, outline: triangle(9) },
  { z: 20, outline: triangle(9) },
]);
const pocket = box(26, 20, 24).at(0, 0, 8).cut(capped);
const outside = (shape, size) => shape.chamfer(size, { dihedral: "convex" });

return {
  bodies: {
    cappedSmall: outside(capped, 0.4),
    cappedNearItsRoom: outside(capped, 1.05).at(26, 0, 0),
    legSmall: outside(leg, 0.5).at(0, 30, 0),
    legWide: outside(leg, 0.9).at(28, 30, 0),
    pocketFloorAndWalls: pocket.chamfer(0.7, { dihedral: "concave" }).at(60, 0, 0),
  },
};
