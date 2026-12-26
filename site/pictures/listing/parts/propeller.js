// Five-blade ship propeller, 200 mm diameter, right-handed.
// Shaft on Z: +Z is aft (cap), -Z is forward (shaft side).
const D = 200, BLADES = 5;
const PITCH = 200;              // P/D = 1.0
const HUB_FWD = 19, HUB_AFT = 17.5, HUB_Z0 = -22, HUB_Z1 = 22, CAP = 25;
const BORE = 12, BORE_TOP = 18;
const X0 = 11;                  // blade starts buried inside the hub
const ROOT_T = 7.5, TIP_T = 1.8; // blade thickness, root to tip
const SKEW = 36;                // tip swept back, mm

// One blade section in the plane x = const: points [tangential, axial].
const section = (s, x1, n = 48) => {
  const x = X0 + (x1 - X0) * s;
  const chord = (34 + 56 * s) * Math.sqrt(1 - s ** 3);
  const thick = ROOT_T + (TIP_T - ROOT_T) * s;
  const camber = 0.03 * chord;
  const mid = -22 * s * (1 - s) + SKEW * s ** 2.2;
  const lead = PITCH / (2 * Math.PI), xp = (x ** 4 + 15 ** 4) ** 0.25; // eases the twist inside the hub
  const phi = Math.atan(lead / xp);
  const helix = (t) => lead * Math.atan(t / xp);
  const rake = 0.5 * helix(mid);
  return { x, pts: Array.from({ length: n }, (_, i) => {
    const q = (2 * Math.PI * i) / n, e = Math.cos(q);
    const h = (thick / 2) * Math.sin(q) * (1 - 0.2 * e) - camber * (1 - e * e);
    const t = mid + (chord / 2) * e * Math.cos(phi);
    return [t - h * Math.sin(phi), helix(t) - rake + h * Math.cos(phi)];
  }) };
};

const S_END = 0.9985, N = 22;
const stations = (n) => Array.from({ length: n }, (_, i) => Math.sin((i / (n - 1)) * Math.asin(S_END)));

// Blade length that puts the outermost point on D/2 (less the spline's 0.02 mm swell).
const reach = (x1) => {
  let best = { r: 0, a: 0 };
  for (const s of stations(80)) {
    const { x, pts } = section(s, x1);
    for (const [t] of pts) if (Math.hypot(x, t) > best.r) best = { r: Math.hypot(x, t), a: Math.atan2(t, x) };
  }
  return best;
};
let lo = 60, hi = 100;
for (let i = 0; i < 30; i++) { const m = (lo + hi) / 2; if (reach(m).r > D / 2 - 0.02) hi = m; else lo = m; }
const X1 = lo, tipAngle = (reach(X1).a * 180) / Math.PI;

const blade = loft(stations(N).map((s) => {
  const { x, pts } = section(s, X1);
  return { z: x, outline: [{ fit: pts.map(([t, a]) => [-a, t]), tolerance: 0.01 }] };
}), { smooth: true }).rotate("y", 90).rotate("z", -tipAngle).tag("blade");

const k = 0.5523;
const hub = revolve([
  [0, HUB_Z0], { at: [HUB_FWD, HUB_Z0], round: 1.5 }, [HUB_AFT, HUB_Z1],
  { bezier: [[HUB_AFT, HUB_Z1 + k * CAP], [k * HUB_AFT, HUB_Z1 + CAP]] },
  [0, HUB_Z1 + CAP],
]).tag("hub");

const bore = cylinder(BORE / 2, BORE_TOP - HUB_Z0 + 5).at(0, 0, (BORE_TOP + HUB_Z0 - 5) / 2).tag("bore");
const keyway = box(4, 7.8, BORE_TOP - HUB_Z0 + 5).at(0, 3.9, (BORE_TOP + HUB_Z0 - 5) / 2).tag("keyway");
const capLine = torus(HUB_AFT + 0.2, 0.7).at(0, 0, HUB_Z1).tag("cap_line");

const blades = Array.from({ length: BLADES }, (_, i) => blade.rotate("z", (360 / BLADES) * i));
const propeller = hub.union(...blades, { blend: 2 })
  .cut(bore, keyway, capLine)
  .material({ color: "#e0a04a", metalness: 1, roughness: 0.18, clearcoat: 0.3 });

return {
  bodies: { propeller },
  checks: [
    { size: { max: [D, D, 75] } },
    { bodies: 1 },
    { watertight: true },
    // Bore plus keyway: the keyway reaches 7.8 mm from the axis on one side.
    { feature: { tag: "bore", size: [BORE, 13.8, BORE_TOP - HUB_Z0], center: [0, 0.9, (BORE_TOP + HUB_Z0) / 2] } },
  ],
};