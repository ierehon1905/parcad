// Twisted-slat pendant shade for an E27 lampholder. z = 0 is the open bottom rim.
const D = 220;          // widest diameter
const H = 200;          // height
const SLATS = 40;
const THICK = 2.4;      // slat thickness, across the slat
const TWIST = 80;       // degrees each slat travels, top to bottom
const LAG = 9;          // degrees the inner edge trails the outer: hides the bulb
const BORE = 41;        // passes an E27 threaded sleeve (about 39.5-40)
const COLLAR = 3;       // thickness the shade ring clamps
const WAIST = 120;      // widest point, measured down from the top

const rad = Math.PI / 180;
const R = D / 2;
const outerR = (t) => t <= WAIST
  ? 40 + (R - 40) * Math.sin((Math.PI / 2) * t / WAIST)
  : R - 32 * (1 - Math.cos((Math.PI / 2) * (t - WAIST) / (H - WAIST)));
const depth = (t) => 9 + 13 * Math.sin(Math.PI * t / H);
const polarPt = (r, a) => [r * Math.cos(a * rad), r * Math.sin(a * rad)];

// One horizontal slice of a slat: two flat sides, two round edges
const slice = (t) => {
  const h = THICK / 2;
  const a = TWIST * (t - WAIST) / H;
  const [ox, oy] = polarPt(outerR(t) - h, a);
  const [ix, iy] = polarPt(outerR(t) - depth(t) + h, a - LAG * Math.sin(Math.PI * t / H));
  const L = Math.hypot(ox - ix, oy - iy);
  const ux = (ox - ix) / L, uy = (oy - iy) / L;
  const nx = -uy * h, ny = ux * h;
  return { z: H - t, outline: [
    [ix - nx, iy - ny], [ox - nx, oy - ny],
    { through: [ox + ux * h, oy + uy * h] },
    [ox + nx, oy + ny], [ix + nx, iy + ny],
    { through: [ix - ux * h, iy - uy * h] },
  ] };
};
const slat = loft([198.8, 180, 160, 140, 120, 100, 80, 60, 40, 20, 1.7].map(slice), { smooth: true });

const collar = revolve([
  { at: [BORE / 2, H - COLLAR], round: 0.6 }, { at: [44, H - COLLAR], round: 0.6 },
  { at: [44, H], round: 0.6 }, { at: [BORE / 2, H], round: 0.6 },
]).tag("collar");
// Roof-shaped inside the slats: printed upside down it grows from a ridge, not a flat ceiling
const rim = revolve([
  { at: [67, 0], round: 0.8 }, { at: [82.5, 0], round: 0.8 }, [82.5, 2],
  [75.25, 10], [74.25, 10], [67, 2],
]).tag("rim");
const slats = Array.from({ length: SLATS }, (_, i) => slat.rotate("z", i * 360 / SLATS));
const shade = union(collar, ...slats, rim)
  .material({ color: "#f5822a", roughness: 0.55, emissive: "#5a2000" })
  .printedUp("-z");

// Bought parts, drawn to show the fit
const bulb = revolve([[0, 90], { through: [30 * Math.SQRT1_2, 120 - 30 * Math.SQRT1_2] }, [30, 120],
  { spline: [[25, 141], [16.5, 158]], start: [0, 1], end: [0, 1] }, [14, 172], [0, 172]])
  .material({ color: "#fff0c8", roughness: 0.3, emissive: "#ffc860" }).bought("E27 A60 LED bulb");
const holder = union(
  cylinder(19.75, 30).at(0, 0, 187),
  cone(24, 19, 34).at(0, 0, H + 17),
  cylinder(3, 60).at(0, 0, H + 60),
).material({ color: "#26262a", roughness: 0.5 }).bought("E27 pendant lampholder with threaded sleeve, on a cord");
const clampRing = cylinder(27.5, 6).cut(cylinder(19.75, 8)).at(0, 0, H - COLLAR - 3)
  .material({ color: "#26262a", roughness: 0.5 }).bought("E27 shade ring");

return {
  bodies: { shade, bulb, holder, clampRing },
  checks: [
    { feature: { tag: "collar", center: [0, 0, H - COLLAR / 2] } },
    { holes: { diameter: BORE, count: 1, through: true, at: [[0, 0]] } },
    { clear: ["shade", "bulb"], atLeast: 25 },
    { touching: ["shade", "holder"], contactAtLeast: 300, why: "the holder's shoulder rests on the collar" },
    { touching: ["shade", "clampRing"], contactAtLeast: 500 },
    { wall: { min: 1.2 }, ignore: ["edge", "feather"] },
  ],
};