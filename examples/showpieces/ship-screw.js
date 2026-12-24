// A ship's screw, 200 mm across, with highly skewed blades: every blade one smooth surface through curved foils.
const R = 100;
const blades = 7;
const pitchRatio = 1.05; // pitch over diameter
const areaRatio = 0.62;  // blade area over disc area
const skewAtTip = 30;    // degrees the tip trails its root by
const pointsPerFoil = 72;

// [r/R, chord · Z / (D · area ratio), thickness / D]
const STATIONS = [
  [0.1, 1.5, 0.034], [0.2, 1.662, 0.031], [0.3, 1.882, 0.0275], [0.4, 2.05, 0.024], [0.5, 2.152, 0.0205],
  [0.6, 2.187, 0.017], [0.7, 2.144, 0.0135], [0.8, 1.97, 0.0105], [0.88, 1.66, 0.0082], [0.94, 1.36, 0.0068], [0.98, 0.98, 0.0058], [1, 0.62, 0.005],
];

function foil([share, chordShare, thickShare]) {
  const r = share * R;
  const chord = (chordShare * 2 * R * areaRatio) / blades;
  const thick = thickShare * 2 * R;
  const pitch = Math.atan((pitchRatio * 2 * R) / (2 * Math.PI * Math.max(r, 0.2 * R)));
  const from = Math.max(0, (share - 0.2) / 0.8);
  const skew = ((skewAtTip * from ** 1.7 - 7 * Math.sin(Math.PI * from)) * Math.PI) / 180;
  const trail = r * skew;
  return Array.from({ length: pointsPerFoil }, (_, i) => {
    const a = (2 * Math.PI * i) / pointsPerFoil;
    const along = (chord / 2) * Math.cos(a);
    const belly = 0.035 * chord * Math.sin(a) ** 2;
    const across = (thick / 2) * Math.sin(a) * (1 + 0.25 * Math.cos(a)) + belly;
    const x = along * Math.cos(pitch) - across * Math.sin(pitch) + trail;
    const y = along * Math.sin(pitch) + across * Math.cos(pitch) + trail * Math.tan(pitch) * 0.35;
    return [x, y];
  });
}

// The foils between the table's rows, so the fitted surface has nowhere to bulge.
const SHARES = Array.from({ length: 31 }, (_, i) => 0.1 + 0.9 * Math.sin(((i / 30) * Math.PI) / 2));
const between = (share) => {
  const i = Math.max(0, Math.min(STATIONS.length - 2, STATIONS.findIndex((s) => s[0] >= share) - 1));
  const at = (j, column) => STATIONS[Math.max(0, Math.min(STATIONS.length - 1, j))][column];
  const h = at(i + 1, 0) - at(i, 0);
  const u = (share - at(i, 0)) / h;
  const value = (column) => {
    const m0 = i === 0 ? (at(1, column) - at(0, column)) / h : (at(i + 1, column) - at(i - 1, column)) / (at(i + 1, 0) - at(i - 1, 0));
    const last = i + 1 === STATIONS.length - 1;
    const m1 = last ? (at(i + 1, column) - at(i, column)) / h : (at(i + 2, column) - at(i, column)) / (at(i + 2, 0) - at(i, 0));
    return (2 * u ** 3 - 3 * u ** 2 + 1) * at(i, column) + (u ** 3 - 2 * u ** 2 + u) * h * m0
      + (-2 * u ** 3 + 3 * u ** 2) * at(i + 1, column) + (u ** 3 - u ** 2) * h * m1;
  };
  return [share, value(1), value(2)];
};
const blade = loft(SHARES.map(between).map((s) => ({ z: s[0] * R, outline: [{ fit: foil(s), tolerance: 0.02 }] })), { smooth: true })
  .rotate("x", 90)
  .tag("blade");

const hub = revolve([
  [0, -30],
  [20, -30],
  { spline: [[21.5, -8], [20.5, 12], [16, 30], [8, 41]], start: [0.05, 1], end: [-1, 0] },
  [0, 43],
]).tag("hub");

let screw = hub;
for (let i = 0; i < blades; i++) screw = screw.union(blade.rotate("z", (i * 360) / blades));
const shaftBore = cylinder(8, 60).at(0, 0, -15);
return screw.cut(shaftBore).tag("screw").material({ color: "#d39a45", metalness: 1, roughness: 0.2 });
