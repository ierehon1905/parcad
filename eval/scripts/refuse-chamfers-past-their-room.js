// The capped post of chamfers-beside-a-sharp-ledge at 1.08 mm: the two ends of the
// flare's slanted edge need 1.063 mm at most to stay apart.
const rectangle = (halfX, halfY) => [[-halfX, -halfY], [halfX, -halfY], [halfX, halfY], [-halfX, halfY]];
const capped = loft([
  { z: 0, outline: rectangle(7, 4) },
  { z: 14, outline: rectangle(7, 4) },
  { z: 15.5, outline: rectangle(8.75, 5) },
  { z: 20, outline: rectangle(8.75, 5) },
]);
return capped.chamfer(1.08, { dihedral: "convex" });
