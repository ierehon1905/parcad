// A twisted vase cut by ten square bars standing on their corners, each meeting the next along a line.
const height = 190;
const twist = 150; // degrees, foot to lip
const lobes = 7;
const wall = 2;
const levels = 45;
const pointsPerRing = 168;

const SILHOUETTE = [[0, 30], [0.12, 36], [0.38, 54], [0.62, 45], [0.82, 27], [0.9, 28.5], [0.97, 33], [1, 33.4]]; // [share of the height, radius]; upright at the lip, so the wall ends square

// Catmull-Rom through the silhouette, so the profile has no corner anywhere.
function radiusAt(t) {
  let i = 0;
  while (i < SILHOUETTE.length - 2 && t > SILHOUETTE[i + 1][0]) i++;
  const slope = (j) => {
    const before = SILHOUETTE[Math.max(0, j - 1)];
    const after = SILHOUETTE[Math.min(SILHOUETTE.length - 1, j + 1)];
    return (after[1] - before[1]) / (after[0] - before[0]);
  };
  const [t0, r0] = SILHOUETTE[i];
  const [t1, r1] = SILHOUETTE[i + 1];
  const h = t1 - t0;
  const u = (t - t0) / h;
  return (2 * u ** 3 - 3 * u ** 2 + 1) * r0 + (u ** 3 - 2 * u ** 2 + u) * h * slope(i)
    + (-2 * u ** 3 + 3 * u ** 2) * r1 + (u ** 3 - u ** 2) * h * slope(i + 1);
}

function ring(t) {
  const depth = 0.1 * Math.sin(Math.PI * (0.12 + 0.76 * t)); // the lobes fade towards the foot and the lip
  const turn = (twist * t * Math.PI) / 180;
  return Array.from({ length: pointsPerRing }, (_, i) => {
    const a = (2 * Math.PI * i) / pointsPerRing;
    const r = radiusAt(t) * (1 + depth * Math.cos(lobes * a));
    return [r * Math.cos(a + turn), r * Math.sin(a + turn)];
  });
}

const sections = Array.from({ length: levels }, (_, k) => {
  const t = k / (levels - 1);
  return { z: t * height, outline: [{ fit: ring(t), tolerance: 0.05 }] };
});
const vase = loft(sections, { smooth: true, wall: { thickness: wall, bottom: "closed" } }).tag("vase");

// Each cut ends on the corner line the next one starts on.
let part = vase;
for (let i = 0; i < 10; i++) part = part.cut(box(6, 200, 6).rotate("y", 45).at(0, 0, 30 + i * 6 * Math.SQRT2));
return part;
