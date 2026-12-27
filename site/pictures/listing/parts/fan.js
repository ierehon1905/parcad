// Brisé folding fan: lace-pierced sticks on one rivet, one drive opens it all.
// Each stick carries a small peg that rides in an arc slot in the next stick,
// so pulling one guard draws every other stick after it and stops the fan open.
const N = 19;            // sticks, guards included
const STEP = 9;          // degrees between neighbours when open
const T = 1.0;           // stick thickness
const TG = 2.0;          // guard thickness
const GAP = 0.2;         // air between sticks
const HALF = 6.5;        // half width of the shaft
const FLARE = 5;         // blade half angle, degrees: neighbours overlap by 1 degree
const LACE = 3.8;        // lace half angle: stays clear of the neighbour's edge
const R = 160;           // shoulder of the scalloped tip
const WEB = 0.9;         // least material between piercings
// pegs sit close to the rivet, where the next stick's overlap hides them
const PEG_R = 0.8, SLOT_R = 1.2, PEG_AT = [17, 22];

const rad = (d) => (d * Math.PI) / 180;
const pol = (r, deg) => [-r * Math.sin(rad(deg)), r * Math.cos(rad(deg))];
const circle = (x, y, r) => [[x + r, y], { through: [x, y + r] }, [x - r, y], { through: [x, y - r] }];
// pointed petal from distance a to b out of (cx, cy), along direction d (degrees from +y)
const petal = (cx, cy, a, b, w, d) => {
  const at = (u, v) => [cx - u * Math.sin(rad(d)) + v * Math.cos(rad(d)), cy + u * Math.cos(rad(d)) + v * Math.sin(rad(d))];
  const m = (a + b) / 2;
  return [at(a, 0), { through: at(m, w / 2) }, at(b, 0), { through: at(m, -w / 2) }];
};

// ---- lace, shared by every stick
const lace = [petal(0, 0, 25.5, 40.5, 4.2, 0), petal(0, 0, 42, 57, 4.6, 0), petal(0, 0, 58.5, 75, 5.4, 0)];
const k = Math.tan(rad(LACE));
const petals = [8, 8, 10, 10, 12];
let c = 82.5;
petals.forEach((n, i) => {
  const rho = c * k;
  lace.push(circle(0, c, 0.34 * rho - WEB));
  const w = (2 * Math.PI * 0.67 * rho) / n - 1.15;
  for (let j = 0; j < n; j++) lace.push(petal(0, c, 0.34 * rho, rho, w, (360 * j) / n));
  if (i < petals.length - 1) {
    const next = (c * (1 + k) + 1.2) / (1 - k);
    const y = c + rho + 0.6;
    const x = 0.74 * rho;
    const dot = Math.min(Math.hypot(x, y - c) - rho, Math.hypot(x, next - y) - next * k) - WEB;
    lace.push(circle(x, y, dot), circle(-x, y, dot));
    c = next;
  }
});

// ---- one stick, pointing along +y, rivet at the origin
const knee = HALF / Math.tan(rad(FLARE));
const W = R * Math.tan(rad(FLARE));
const outer = [
  [HALF, 0], [HALF, knee], [W, R], { through: [W * 0.72, R + 4.6] },
  [W * 0.42, R + 2.5], { through: [0, R + 10] }, [-W * 0.42, R + 2.5],
  { through: [-W * 0.72, R + 4.6] }, [-W, R], [-HALF, knee], [-HALF, 0], { through: [0, -HALF] },
];
const slot = (r) => {
  // the peg stops with 0.2 mm to spare at each end
  const e = STEP / 2 - ((SLOT_R - PEG_R - 0.2) / r) * (180 / Math.PI);
  const m = SLOT_R;
  const cap = (s) => [pol(r, s * e)[0] - s * m * Math.cos(rad(e)), pol(r, e)[1] - m * Math.sin(rad(e))];
  return [pol(r + m, -e), { through: pol(r + m, 0) }, pol(r + m, e), { through: cap(1) },
    pol(r - m, e), { through: pol(r - m, 0) }, pol(r - m, -e), { through: cap(-1) }];
};
const stick = (i) => {
  const t = i === 0 || i === N - 1 ? TG : T;
  const holes = [circle(0, 0, 2.2), ...lace];
  if (i > 0) holes.push(slot(PEG_AT[(i + 1) % 2]));
  let s = extrude({ outer, holes }, t);
  if (i < N - 1) {
    const [x, y] = pol(PEG_AT[i % 2], STEP / 2);
    const up = GAP + 0.8;                      // stops short of the stick beyond
    s = s.union(cylinder(PEG_R, up + 0.5).at(x, y, t / 2 + up - (up + 0.5) / 2));
  }
  return s;
};

// ---- deep red to gold
const stops = [[0x7a, 0x08, 0x1c], [0xcc, 0x46, 0x20], [0xe8, 0xb6, 0x3a]];
const fade = (u) => {
  const s = Math.min(1, Math.floor(u * 2));
  const f = u * 2 - s;
  return "#" + stops[s].map((a, j) => Math.round(a + (stops[s + 1][j] - a) * f).toString(16).padStart(2, "0")).join("");
};

const bodies = {};
const opening = {};
let z = 0;
for (let i = 0; i < N; i++) {
  const t = i === 0 || i === N - 1 ? TG : T;
  const open = (i - (N - 1) / 2) * STEP;
  const name = "stick" + String(i + 1).padStart(2, "0");
  bodies[name] = stick(i).rotate("z", open).at(0, 0, z + t / 2)
    .material({ color: fade(i / (N - 1)), roughness: 0.35, metalness: 0.35, clearcoat: 0.4 });
  // drawn open; the drive runs from closed (0) to open (1)
  if (open !== 0) opening[name] = { turns: { about: "z", at: [0, 0, 0], degrees: (u) => -open * (1 - u) } };
  z += t + GAP;
}
const H = z - GAP;
const g = GAP;
bodies.rivet = revolve([
  [0, -g - 2.5], { through: [3, -g - 1.96] }, [5.5, -g - 0.5], [5.5, -g], [2, -g],
  [2, H + g], [5.5, H + g], [5.5, H + g + 0.5], { through: [3, H + g + 1.96] }, [0, H + g + 2.5],
]).material({ color: "#e3b64a", metalness: 1, roughness: 0.25 }).bought("brass rivet, 4 mm shank");

return {
  bodies,
  mechanism: { "open fan": opening },
  // every neighbouring pair repeats one of these four; each is swept through its whole 9 degree swing
  checks: [{ bodies: N + 1 }, ...[[1, 2], [2, 3], [3, 4], [18, 19]].map(([a, b]) => {
    const id = (n) => "stick" + String(n).padStart(2, "0");
    return { turns: { body: id(b), about: "z", at: [0, 0, 0], degrees: [0, -STEP] }, clearOf: [id(a)], atLeast: 0.1 };
  })],
};