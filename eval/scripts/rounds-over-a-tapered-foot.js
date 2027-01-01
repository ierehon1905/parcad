// A triangular leg on a wider foot that tapers into it, every convex edge rounded.
// The concave edge where the taper meets the leg stays sharp.
const triangle = (radius) =>
  [0, 1, 2].map((corner) => {
    const angle = (corner * 2 * Math.PI) / 3 + 0.3;
    return [radius * Math.cos(angle), radius * Math.sin(angle)];
  });
const leg = loft([
  { z: 0, outline: triangle(12) },
  { z: 3, outline: triangle(12) },
  { z: 5, outline: triangle(9) },
  { z: 20, outline: triangle(9) },
]);
const rounded = (radius) => leg.fillet(radius, { dihedral: "convex" });

return {
  bodies: {
    small: rounded(0.4),
    one: rounded(1).at(26, 0, 0),
    wide: rounded(1.3).at(0, 26, 0),
    widest: rounded(1.5).at(26, 26, 0),
  },
};
