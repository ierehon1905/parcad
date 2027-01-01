// Twisted planter and its drip saucer, printed as two parts.
//
// The planter is one smooth surface lofted through 25 six-lobed sections, each
// wider and turned further than the last, with an even 2 mm wall and a floor.
// The saucer is a dish of domed bumps in rings of 1, 6, 12 and 18, each eased
// into the floor with a curvature-continuous blend, which the planter stands on.

const lobes = 6;
const height = 80;
const twist = 54; // degrees, base to rim
const wall = 2; // square to the surface; the floor is as thick
const levels = 25;
const pointsPerRing = 144;

// At height z: the mean radius, flaring fastest near the base, and the turn in radians.
const radiusAt = (z) => 30.5 + 14 * Math.sin((z / height) * (Math.PI / 2));
const turnAt = (z) => ((z / height) * twist * Math.PI) / 180;
const lobeDepth = 0.1; // share of the radius a lobe rises above it, and a valley falls below

function ring(z) {
  return Array.from({ length: pointsPerRing }, (_, i) => {
    const angle = (2 * Math.PI * i) / pointsPerRing;
    const r = radiusAt(z) * (1 + lobeDepth * Math.cos(lobes * angle));
    return [r * Math.cos(angle + turnAt(z)), r * Math.sin(angle + turnAt(z))];
  });
}

const sections = Array.from({ length: levels }, (_, level) => {
  const z = (level * height) / (levels - 1);
  return { z, outline: [{ fit: ring(z), tolerance: 0.02 }] };
});
const pot = loft(sections, { smooth: true, wall: { thickness: wall, bottom: "closed" } });

const drain = cylinder(2.5, 4 * wall);

const drainSpots = polar(6, 14, { straddle: true }); // between the saucer's first ring of bumps
const planter = pot.cut(...drainSpots.map(([x, y]) => drain.at(x, y))).tag("planter");

// Wide enough that the 33.6 mm base sits inside with room for runoff.
const saucerRadius = 42;
const saucerFloor = 2;
const bumpHeight = 2.4;
const ringSpacing = 11;
const ringCount = 3;

// Each bump is a dome: the cap of a sphere whose centre is at the saucer's
// underside, so it stays inside the floor. Its crease with the floor is eased
// afterwards with smooth(), a blend with no jump in curvature at either end.
const domeRadius = saucerFloor + bumpHeight;
const easeRadius = 2; // the blend's foot lands 5.0 mm from the bump's axis

function bump() {
  const foot = Math.sqrt(domeRadius ** 2 - saucerFloor ** 2); // where the sphere crosses the floor
  const shoulder = domeRadius / Math.SQRT2;
  return revolve([
    [0, 0],
    [foot, 0],
    [foot, saucerFloor],
    { through: [shoulder, shoulder] },
    [0, saucerFloor + bumpHeight],
  ]);
}

const dish = revolve([
  [0, 0],
  { at: [saucerRadius + 2, 0], round: 3 },
  [saucerRadius + 2, 11],
  { through: [saucerRadius + 1, 12] },
  [saucerRadius, 11],
  { at: [saucerRadius, saucerFloor], round: 2 },
  [0, saucerFloor],
]);

// One bump in the middle, then rings of 6, 12, 18: each ring's circumference grows
// by 2π·spacing, so six more keeps every bump the same distance from its neighbours.
// Even rings sit half a step round from the odd ones.
const one = bump();
const bumps = [one];
for (let ring = 1; ring <= ringCount; ring++) {
  const count = 6 * ring;
  const start = ring % 2 === 0 ? 180 / count : 0;
  for (const [x, y] of polar(count, ring * ringSpacing, { start })) bumps.push(one.at(x, y));
}

// Every bump's root is the saucer's only sharp concave circle; the dish's own
// corners are rounds, which read as smooth.
const saucer = dish
  .union(...bumps)
  .edges({ dihedral: "concave", curve: "circle" })
  .expect({ count: 1 + 6 * ((ringCount * (ringCount + 1)) / 2) })
  .smooth(easeRadius);

return {
  bodies: {
    planter: planter.at(0, 0, saucerFloor + bumpHeight),
    saucer,
  },
  checks: [{ touching: ["planter", "saucer"], why: "the pot stands on the saucer's bumps" }],
};
