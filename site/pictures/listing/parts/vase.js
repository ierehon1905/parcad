// Twisted vase: six deep lobes swirling from foot to lip.
const H = 190;        // height, mm
const LOBES = 6;
const DEPTH = 0.17;   // lobe swing as a fraction of the local radius (each way)
const TWIST = 150;    // degrees, foot to lip
const WALL = 2.4;
const LEVELS = 15;

// Mean radius up the vase: [height fraction, radius]
const profile = [[0, 31], [0.33, 45], [0.76, 27], [1, 39]];

// Smooth curve through the profile (monotone between its points, no overshoot)
const radiusAt = (t) => {
  const n = profile.length;
  const slope = (i) => (profile[i + 1][1] - profile[i][1]) / (profile[i + 1][0] - profile[i][0]);
  const m = profile.map((_, i) => {
    if (i === 0) return 1.4 * slope(0);
    if (i === n - 1) return 1.4 * slope(n - 2);
    return slope(i - 1) * slope(i) <= 0 ? 0 : (slope(i - 1) + slope(i)) / 2;
  });
  let i = 0;
  while (i < n - 2 && t > profile[i + 1][0]) i++;
  const h = profile[i + 1][0] - profile[i][0];
  const u = (t - profile[i][0]) / h;
  return (2 * u ** 3 - 3 * u ** 2 + 1) * profile[i][1] + (u ** 3 - 2 * u ** 2 + u) * h * m[i]
    + (3 * u ** 2 - 2 * u ** 3) * profile[i + 1][1] + (u ** 3 - u ** 2) * h * m[i + 1];
};

const ring = (t) => {
  const R = radiusAt(t);
  const turn = (TWIST * t * Math.PI) / 180;
  return Array.from({ length: 180 }, (_, k) => {
    const a = (k / 180) * 2 * Math.PI;
    const r = R * (1 + DEPTH * Math.cos(LOBES * a));
    return [r * Math.cos(a + turn), r * Math.sin(a + turn)];
  });
};

const sections = Array.from({ length: LEVELS }, (_, i) => {
  const t = i / (LEVELS - 1);
  return { z: H * t, outline: [{ fit: ring(t), tolerance: 0.02 }] };
});

const vase = loft(sections, { smooth: true, wall: { thickness: WALL, bottom: "closed" } })
  .fillet(0.8, ">Z")
  .material({ color: "#ff3b6b", roughness: 0.08, clearcoat: 1 });

return {
  bodies: { vase },
  brief: { envelope: [120, 120, 190] },
  checks: [
    { size: { is: [104.292, 102.258, 190] } },
    { wall: { min: 1.5 } }, // the wall is 2.4; only the rounded lip narrows, to 1.6
    { bodies: 1 },
    { watertight: true },
  ],
};
