// rounds-under-a-flared-cap with the flare 0.6 mm high: too short for 1 mm rounds.
const rectangle = (halfX, halfY) => [[-halfX, -halfY], [halfX, -halfY], [halfX, halfY], [-halfX, halfY]];
const post = box(14, 8, 14).at(0, 0, 7);
const cap = loft([
  { z: 14, outline: rectangle(7, 4) },
  { z: 14.6, outline: rectangle(7.6, 4.6) },
  { z: 19, outline: rectangle(7.6, 4.6) },
]);
return post.union(cap).rotate("z", 25).fillet(1, { dihedral: "convex" });
