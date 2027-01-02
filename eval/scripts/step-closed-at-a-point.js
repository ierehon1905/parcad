// Faces that close at a point: an arc turned about an axis its circle crosses,
// and ellipsoids and balls with holes beside the seam and across it. The seam
// of a turned or scaled ball is the meridian at +x.
const lens = revolve([[0, -20], { through: [9, 0] }, [0, 20]]);
const egg = sphere(10).scale(1.5, 1, 0.8);
const alongX = (radius) => cylinder(radius, 60).rotate("y", 90).at(30, 0, 0);
const alongY = (radius) => cylinder(radius, 60).rotate("x", 90).at(0, 30, 0);

return {
  bodies: {
    lens: lens.at(0, 0, 0),
    "lens, side hole": lens.cut(alongY(3)).at(40, 0, 0),
    "lens, seam hole": lens.cut(alongX(3)).at(80, 0, 0),
    "egg, side hole": egg.cut(alongY(2.5)).at(120, 0, 0),
    "egg, seam and side": egg.cut(alongX(2.5), alongY(2.5)).at(160, 0, 0),
    "ball, two on the seam": sphere(10).cut(alongX(1.5).at(0, 0, 4), alongX(1.5).at(0, 0, -4)).at(200, 0, 0),
  },
};
