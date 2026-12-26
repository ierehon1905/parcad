// Posts under a wider, flared cap, every convex edge rounded. The ledge where the
// cap starts is concave, stays sharp, and runs into the post's rounded corners.
const rectangle = (halfX, halfY) => [[-halfX, -halfY], [halfX, -halfY], [halfX, halfY], [-halfX, halfY]];

const capped = (halfX, halfY, flare) => {
  const post = box(2 * halfX, 2 * halfY, 14).at(0, 0, 7);
  const cap = loft([
    { z: 14, outline: rectangle(halfX, halfY) },
    { z: 14 + flare, outline: rectangle(halfX + flare, halfY + flare) },
    { z: 19, outline: rectangle(halfX + flare, halfY + flare) },
  ]);
  return post.union(cap);
};
const bored = capped(5, 5, 1.5).cut(cylinder(3, 8).at(0, 0, 16));
const turned = capped(7, 4, 1.2).rotate("z", 25);
const rounded = (shape, radius) => shape.fillet(radius, { dihedral: "convex" });

return {
  bodies: {
    boredOne: rounded(bored, 1),
    boredWide: rounded(bored, 1.4).at(20, 0, 0),
    turnedSmall: rounded(turned, 0.6).at(0, 25, 0),
    turnedWide: rounded(turned, 1.4).at(25, 25, 0),
  },
};
