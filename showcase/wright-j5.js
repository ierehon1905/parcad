// Wright J-5 "Whirlwind", the nine-cylinder radial of Lindbergh's "Spirit of St. Louis" (1927), 200 mm across (1:5.7).
//
// SOURCES (all public domain)
//  [S] V. W. Pagé, "Modern Aviation Engines" (1929), Fig. 83 longitudinal section, Fig. 332 front with cover off, Fig. 82 front.
//      https://archive.org/details/in.ernet.dli.2015.476187
//  [C] NACA Report 332, Schey and Biermann (1930), Fig. 1 cylinder cross-section, Fig. 2 cylinder from four sides.
//      https://ntrs.nasa.gov/citations/19930091402
//  [W] NACA Report 313, Weick (1929), Fig. 10, barrel and fin circles of two neighbouring cylinders with an inch scale.
//      https://ntrs.nasa.gov/citations/19930091383
//  [M] Smithsonian photographs of a surviving J-5, NASM A19290017000 (CC0), front, rear and both sides, on Wikimedia Commons:
//      "Wright Whirlwind R-790-A (J-5) Radial 9 Engine - DPLA", pages 1 to 6. Magnetos crosswise on the nose: enginehistory.org, WrightJ-5.pdf.
// STATED: 9 cylinders, bore 4.5 in, stroke 5.5 in, barrel wall 5/64 in [C]; overall diameter 45 in (published specification).
// SCALE: 45 in = 200 mm. Everything below is written in inches of the real engine and scaled once at the end.
// TRACED: [C] Fig. 1 at 167 px per inch of bore: barrel fin pitch 0.315 and tip radius 2.91, head fin radii and pitch,
//   hold-down flange, skirt. [S] Fig. 83 at 58.7 px per inch: axis to cylinder seat 8.18, dome apex 17.0, plug height 16.3,
//   piston crown at dead centre 15.25, wrist pin 13.25 (so master rod 10.5), crankcase and induction profile.
//   [C] Fig. 2: rocker boxes 8.7 x 2.5, splayed 40 degrees, centres 4.1 either side and 20 from the crank axis.
// CHECKS: crank throw read off Fig. 83 = 2.86 in against 2.75 stated (4 %); barrel outside diameter on [W]'s scale
//   = 4.7 in against 4.5 + 2 x 5/64 = 4.66.
// FROM [M]: intake pipes from the drum over to a flange that faces aft, bare exhaust ports, magnetos and their shelf, leather straps,
//   the round cover on the rear case, the lettering on the rocker covers, the colours of the cases and the covers.
// MY OWN: link-pin circle 2.4 (read roughly off Fig. 83), equal 40 degree pin spacing and equal link rods, counterweight outline,
//   pushrod foot radius, widths of the rear case and the carburettor, propeller hub, bolt counts, bright heads (black on [M]).
//   No propeller, cam ring, gears, bearings or valve springs. Bodies that only rest on one another are held 0.012 in apart.
// CRANK_DEGREES turns the crank; rods and pistons follow (strokes 5.50 to 5.53 in, link rods 8.1 in).
// OPEN_FRONT takes off the nose and the front half of barrels, heads and crankcase.

const CRANK_DEGREES = 0;
const OPEN_FRONT = false;

const IN = 200 / 45;
const CYLINDERS = 9;
const STEP = 360 / CYLINDERS;

const BORE = 4.5;
const STROKE = 5.5;
const THROW = STROKE / 2;
const BARREL_OUTER = 2.34;
const MASTER_LENGTH = 10.5;
const LINK_CIRCLE = 2.4;
const LINK_LENGTH = MASTER_LENGTH - LINK_CIRCLE;

const SEAT = 8.18;
const CLEAR = 0.012; // parts that rest on each other are held this far apart
const BARREL_TOP = 13.7;
const PIN_RADIUS = 1.21;

const BLACK = { color: "#353a42", roughness: 0.3, metalness: 0.85 };
const ENAMEL = { color: "#4a515b", roughness: 0.2, metalness: 0.95 };
const HEAD_ALLOY = { color: "#b4b8be", roughness: 0.4, metalness: 1 };
const CASE_ALLOY = { color: "#9fb0bd", roughness: 0.3, metalness: 1 };
const LEATHER = { color: "#9a5a35", roughness: 0.55, metalness: 0.1 };
const STEEL = { color: "#d3d6da", roughness: 0.17, metalness: 1 };
const ROD_STEEL = { color: "#e6e2da", roughness: 0.46, metalness: 0.75 };
const DARK_STEEL = { color: "#8f959d", roughness: 0.25, metalness: 1 };
const BRONZE = { color: "#c58a48", roughness: 0.26, metalness: 1 };
const COPPER = { color: "#b9683f", roughness: 0.3, metalness: 1 };
const EXHAUST = { color: "#8a5a40", roughness: 0.4, metalness: 0.9 };
const CERAMIC = { color: "#ece8dd", roughness: 0.18, metalness: 0 };
const PISTON_ALLOY = { color: "#c9c7c0", roughness: 0.38, metalness: 1 };

const RAD = Math.PI / 180;
const turned = (shape, degrees) => (degrees ? shape.rotate("y", degrees) : shape);
const disc = (r, z0, z1) => cylinder(r, z1 - z0).at(0, 0, (z0 + z1) / 2);
// A round bar between two points.
function bar(from, to, radius) {
  const d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
  const length = Math.hypot(...d);
  let shape = cylinder(radius, length);
  const tilt = Math.acos(d[2] / length) / RAD;
  if (tilt > 1e-6) shape = shape.rotate("y", tilt).rotate("z", Math.atan2(d[1], d[0]) / RAD);
  return shape.at((from[0] + to[0]) / 2, (from[1] + to[1]) / 2, (from[2] + to[2]) / 2);
}
// A revolved profile [r, along] whose axis is the engine's shaft (+Y is aft).
const onShaft = (profile) => revolve(profile).rotate("x", -90);
const alongY = (radius, y0, y1) => cylinder(radius, y1 - y0).rotate("x", -90).at(0, (y0 + y1) / 2, 0);
// An outline drawn as [x, z] seen from the front, between two stations along the shaft.
const plate = (outline, y0, y1) => extrude(outline, y1 - y0).rotate("x", 90).at(0, (y0 + y1) / 2, 0);
const hexagon = (r) => [0, 60, 120, 180, 240, 300].map((a) => [r * Math.cos(a * RAD), r * Math.sin(a * RAD)]);
const nut = (r, h) => extrude(hexagon(r), h).union(cylinder(r * 0.45, h * 0.7).at(0, 0, h * 0.75));
// Nuts facing along the shaft, on a circle round it. `face` is -1 for the front.
function boltRing(count, radius, y, size, face, start) {
  const head = nut(size, size * 0.9).rotate("x", face < 0 ? 90 : -90);
  return union(...Array.from({ length: count }, (_, i) => {
    const a = (start + (360 / count) * i) * RAD;
    return head.at(radius * Math.sin(a), y, radius * Math.cos(a));
  }));
}

// ---- One cylinder, standing on +Z; x across, y along the shaft (front is -y). ----

// Fins: [height, tip radius, root thickness, tip thickness, droop].
function finned(inner, root, bottom, top, fins) {
  const profile = [[inner, bottom], [root, bottom]];
  for (const [z, tip, thick, edge, droop] of fins) {
    profile.push([root, z - thick / 2], [tip - edge / 2, z - droop - edge / 2], { through: [tip, z - droop] }, [tip - edge / 2, z - droop + edge / 2], [root, z + thick / 2]);
  }
  profile.push([root, top], [inner, top]);
  return revolve(profile);
}

const FIN_PITCH = 0.315;
const BARREL_FINS = Array.from({ length: 13 }, (_, i) => {
  const z = 9.55 + FIN_PITCH * i;
  const tip = 2.86 + 0.09 * Math.min(1, i / 6);
  return [z, tip, 0.11, 0.045, 0.045];
});

function buildBarrel() {
  const body = finned(BORE / 2, BARREL_OUTER, 6.95, BARREL_TOP, BARREL_FINS);
  const flange = revolve([[2.3, SEAT], [2.76, SEAT], [2.76, SEAT + 0.34], { through: [2.58, SEAT + 0.44] }, [2.42, SEAT + 0.62], [2.3, SEAT + 0.62]]);
  const stud = nut(0.19, 0.2);
  const studs = [22.5, 67.5, 112.5, 157.5, 202.5, 247.5, 292.5, 337.5].map((a) => stud.at(2.55 * Math.cos(a * RAD), 2.55 * Math.sin(a * RAD), SEAT + 0.43));
  return union(body, flange, ...studs);
}

const NECK_ANGLE = 40;
const NECK_FOOT = [1.2, 16.45];
const NECK_LENGTH = 3.6;
const BOX_LIFT = 0.9;
const neckAt = (s) => [NECK_FOOT[0] + s * Math.sin(NECK_ANGLE * RAD), NECK_FOOT[1] + s * Math.cos(NECK_ANGLE * RAD)];
const BOX_CENTRE = neckAt(NECK_LENGTH + BOX_LIFT + 0.012);
const BOX_Y = -2.15;
const PLUG_HEIGHT = 16.3;
// The inlet port faces straight aft ([C] Fig. 2 rear view, [S] Fig. 83); the exhaust port faces sideways.
const INTAKE_PORT = { x: -2.75, y: 2.62, z: 17.6 };
const EXHAUST_FACE = [3.9, 0, 16.9];
const INTAKE_PIPE_Y = 5.27;

const stadium = (w, l) => [[-w, -l], { through: [0, -l - w] }, [w, -l], [w, l], { through: [0, l + w] }, [-w, l]];
// The rocker box in its own frame: length along y, lid up.
function boxShape() {
  const lid = extrude(stadium(1.25, 3.1), 1.8).edges(">Z").fillet(0.62);
  const seam = extrude(stadium(1.34, 3.1), 0.14).at(0, 0, 0.02);
  return { lid, seam };
}
const inBox = (shape, side) => shape.rotate("y", side * NECK_ANGLE).at(side * BOX_CENTRE[0], BOX_Y, BOX_CENTRE[1]);
const PUSH_Y = -5.35;
// Where a pushrod meets the underside of its box.
const pushTop = (side) => [side * neckAt(NECK_LENGTH)[0], PUSH_Y, neckAt(NECK_LENGTH)[1]];
const pushFoot = (side) => [side * 1.0, PUSH_Y, 7.0];

function buildRocker(side) {
  const { lid, seam } = boxShape();
  const screw = nut(0.42, 0.26).at(0, 0, 0.98);
  const clip = box(1.5, 0.22, 0.12).at(0, 0, 0.98);
  const lettering = text("WRIGHT", 0.62, 0.16, { letterSpacing: 0.1, minStroke: 0.02 }).rotate("z", side * 90).at(0, 1.55, 0.93);
  const cover = union(lid, screw.at(0, -0.1 - 3.0, 0), screw.at(0, 0.1 + 3.0, 0), clip, lettering);
  return { box: inBox(cover, side), seam: inBox(seam.cut(extrude(stadium(1.262, 3.1), 0.3)), side) };
}

function buildHead() {
  const core = revolve([
    [BARREL_OUTER + 0.012, 13.73], [2.72, 13.73], [2.72, 16.2], { through: [2.15, 17.15] }, [0, 17.6],
    [0, 17.0], { through: [1.55, 16.55] }, [2.25, 15.4], [BARREL_OUTER + 0.012, 15.0],
  ]);
  const rings = [
    [13.95, 2.98, 0.24, 0.18], [14.42, 3.42, 0.16, 0.06], [14.84, 3.5, 0.16, 0.06], [15.26, 3.57, 0.16, 0.06],
    [15.68, 3.63, 0.16, 0.06], [16.1, 3.7, 0.16, 0.06], [16.52, 3.76, 0.16, 0.06], [16.94, 3.62, 0.15, 0.06], [17.36, 3.05, 0.14, 0.06],
  ].map(([z, tip, thick, edge]) => {
    const root = z > 16.8 ? 1.9 : 2.6;
    return revolve([[root, z - thick / 2], [tip - edge / 2, z - edge / 2], { through: [tip, z] }, [tip - edge / 2, z + edge / 2], [root, z + thick / 2]]);
  });
  // The small plates on the crown between the two valves.
  const crown = [17.8, 18.22].map((z, i) => extrude([[-1.25, -2.2 + i * 0.3], { through: [0, -2.55 + i * 0.3] }, [1.25, -2.2 + i * 0.3], [1.25, 2.2 - i * 0.3], { through: [0, 2.55 - i * 0.3] }, [-1.25, 2.2 - i * 0.3]], 0.13).at(0, 0, z));
  const spine = box(0.7, 3.2, 1.3).at(0, 0, 17.75);
  const necks = [-1, 1].map((side) => {
    const foot = [side * NECK_FOOT[0], 0, NECK_FOOT[1]];
    const end = [side * neckAt(NECK_LENGTH)[0], 0, neckAt(NECK_LENGTH)[1]];
    const fins = [1.5, 1.92, 2.34, 2.76].map((s) => disc(1.62 - 0.05 * s, -0.065, 0.065).rotate("y", side * NECK_ANGLE).at(side * neckAt(s)[0], 0, neckAt(s)[1]));
    return union(bar(foot, end, 1.08), ...fins);
  });
  const bosses = [alongY(0.76, -4.02, -1.7), alongY(0.76, 1.7, 4.02)].map((b) => b.at(0, 0, PLUG_HEIGHT + 0.02));
  const inlet = alongY(1.15, 0, INTAKE_PORT.y).at(INTAKE_PORT.x, 0, INTAKE_PORT.z);
  const outlet = bar([1.8, 0, EXHAUST_FACE[2]], EXHAUST_FACE, 1.15);
  const cavity = revolve([[0, 13.0], [BARREL_OUTER + 0.012, 13.0], [BARREL_OUTER + 0.012, 15.0], [2.25, 15.4], { through: [1.55, 16.55] }, [0, 17.0]]);
  const stack = union(core, ...rings);
  const exhaustPort = bar([2.9, 0, EXHAUST_FACE[2]], [4.2, 0, EXHAUST_FACE[2]], 0.86);
  return union(stack, ...crown, spine, ...necks, ...bosses, inlet, outlet).cut(cavity, exhaustPort);
}

function buildPushrod(side) {
  const foot = pushFoot(side);
  const top = pushTop(side);
  const along = (t) => foot.map((v, i) => v + (top[i] - v) * t);
  return union(
    bar(along(0.052), along(0.974), 0.36),
    bar(along(0.052), along(0.19), 0.55),
    bar(along(0.19), along(0.215), 0.68),
    bar(along(0.86), along(0.974), 0.52),
    bar(along(0.835), along(0.86), 0.66),
  );
}

function buildPlug(face) {
  const profile = [[0, 4.032], [0.55, 4.032], [0.55, 4.09], [0.34, 4.09], [0.34, 4.12], [0, 4.12]];
  const metal = union(revolve(profile), extrude(hexagon(0.56), 0.34).at(0, 0, 4.15));
  const porcelain = revolve([[0, 4.33], [0.34, 4.33], { spline: [[0.3, 4.6], [0.19, 4.95]] }, [0.17, 5.0], [0, 5.0]]);
  const terminal = union(disc(0.11, 5.012, 5.2), sphere(0.15).at(0, 0, 5.2));
  const place = (shape) => shape.rotate("x", -90 * face).at(0, 0, PLUG_HEIGHT);
  return { metal: place(metal), porcelain: place(porcelain), terminal: place(terminal) };
}

// Up from the drum, over to the port, then a square elbow into its flange.
function buildIntake() {
  const { x, y, z } = INTAKE_PORT;
  const rise = pipe([[0, INTAKE_PIPE_Y, 8.95], [0, INTAKE_PIPE_Y, 12.3], [x * 0.62, INTAKE_PIPE_Y, 12.3 + (z - 12.3) * 0.62]], 1.7, { bend: 3 });
  const elbow = pipe([[x * 0.6, INTAKE_PIPE_Y, 12.3 + (z - 12.3) * 0.6], [x, INTAKE_PIPE_Y, z], [x, y + 0.1, z]], 1.7, { bend: 1.35 });
  const gland = union(disc(1.12, 8.95, 9.4), disc(0.98, 9.4, 9.7)).at(0, INTAKE_PIPE_Y, 0);
  const flange = alongY(1.5, y + CLEAR, y + 0.34).at(x, 0, z);
  const bolts = [30, 150, 270].map((a) => nut(0.24, 0.2).rotate("x", -90).at(x + 1.2 * Math.cos(a * RAD), y + 0.33, z + 1.2 * Math.sin(a * RAD)));
  return union(rise, elbow, gland, flange, ...bolts);
}

// The bare port: a two-stud flange on the side of the head.
function buildExhaust() {
  const flange = plate([[-1.6, 0], { through: [-1.5, -0.4] }, [-1.1, -0.55], { through: [0, -1.18] }, [1.1, -0.55], { through: [1.5, -0.4] }, [1.6, 0], { through: [1.5, 0.4] }, [1.1, 0.55], { through: [0, 1.18] }, [-1.1, 0.55], { through: [-1.5, 0.4] }], 0, 0.32)
    .rotate("z", 90).at(EXHAUST_FACE[0] + 0.332, 0, EXHAUST_FACE[2]);
  const stud = nut(0.2, 0.2).rotate("y", 90);
  const studs = [-1.2, 1.2].map((y) => stud.at(4.34, y, EXHAUST_FACE[2]));
  return union(flange, ...studs).cut(bar([3, 0, EXHAUST_FACE[2]], [5, 0, EXHAUST_FACE[2]], 0.86));
}

function buildLead() {
  return pipe({ spline: [[1.55, -4.2, 8.86], [1.45, -4.55, 11.0], [0.95, -4.9, 13.4], [0.25, -5.35, 15.3], [0, -5.3, 16.2], [0, -5.12, 16.3]] }, 0.26);
}

// ---- Crank and rods, placed for the angle. ----

const phi = CRANK_DEGREES * RAD;
const crankpin = [THROW * Math.sin(phi), THROW * Math.cos(phi)];
const masterPin = crankpin[1] + Math.sqrt(MASTER_LENGTH ** 2 - crankpin[0] ** 2);
const masterTilt = Math.atan2(-crankpin[0], masterPin - crankpin[1]) / RAD;

// Where the link pin and the wrist pin of cylinder i are.
function joint(i) {
  if (i === 0) return { big: crankpin, wrist: [0, masterPin] };
  const a = (STEP * i + masterTilt) * RAD;
  const big = [crankpin[0] + LINK_CIRCLE * Math.sin(a), crankpin[1] + LINK_CIRCLE * Math.cos(a)];
  const u = [Math.sin(STEP * i * RAD), Math.cos(STEP * i * RAD)];
  const along = u[0] * big[0] + u[1] * big[1];
  const s = along + Math.sqrt(LINK_LENGTH ** 2 - (big[0] ** 2 + big[1] ** 2) + along ** 2);
  return { big, wrist: [s * u[0], s * u[1]] };
}

function rodBlade(from, to, low, high, thick) {
  const blade = plate([[-low, from], [low, from], [high, to], [-high, to]], -thick / 2, thick / 2);
  const groove = plate([[-low * 0.52, from + 0.5], [low * 0.52, from + 0.5], { through: [high * 0.5 + 0.02, to - 0.45] }, [0, to - 0.2], { through: [-high * 0.5 - 0.02, to - 0.45] }], thick / 2 - 0.2, thick);
  return blade.cut(groove, groove.mirror("y"));
}

function masterRod() {
  const boss = alongY(1.62, -1.12, 1.12);
  const flange = alongY(3.02, 0.55, 0.95).cut(...[1, 2, 3, 4, 5, 6, 7, 8].map((i) => alongY(0.34, 0, 2).at(1.93 * Math.sin((STEP * i + 20) * RAD), 0, 1.93 * Math.cos((STEP * i + 20) * RAD))));
  const eye = alongY(0.82, -0.5, 0.5).at(0, 0, MASTER_LENGTH);
  const holes = [1, 2, 3, 4, 5, 6, 7, 8].map((i) => alongY(0.43, -2, 2).at(LINK_CIRCLE * Math.sin(STEP * i * RAD), 0, LINK_CIRCLE * Math.cos(STEP * i * RAD)));
  return union(boss, flange, flange.mirror("y"), rodBlade(1.4, MASTER_LENGTH - 0.5, 0.72, 0.5, 0.86), eye)
    .cut(alongY(PIN_RADIUS, -2, 2), alongY(0.55, -2, 2).at(0, 0, MASTER_LENGTH), ...holes);
}

function linkRod() {
  return union(alongY(0.69, -0.45, 0.45), alongY(0.78, -0.45, 0.45).at(0, 0, LINK_LENGTH), rodBlade(0.55, LINK_LENGTH - 0.6, 0.4, 0.34, 0.66))
    .cut(alongY(0.43, -2, 2), alongY(0.55, -2, 2).at(0, 0, LINK_LENGTH));
}

const linkPinShape = union(alongY(0.42, -1.12, 1.12), ...[-1, 1].map((face) => nut(0.34, 0.12).rotate("x", -90 * face).at(0, face * 1.09, 0)));

function pistonShape() {
  const skin = revolve([
    [1.93, -1.35], [2.235, -1.35], [2.235, -0.75], [2.12, -0.75], [2.12, -0.63], [2.235, -0.63],
    [2.235, 0.98], [2.1, 0.98], [2.1, 1.08], [2.235, 1.08], [2.235, 1.26], [2.1, 1.26], [2.1, 1.36], [2.235, 1.36],
    [2.235, 1.54], [2.1, 1.54], [2.1, 1.64], [2.235, 1.64], [2.235, 1.86], { through: [1.3, 1.98] }, [0, 2.02], [0, 1.6], [1.93, 1.45],
  ]);
  const bosses = [-1, 1].map((side) => alongY(0.82, 0.55, 2.0).at(0, side < 0 ? -2.55 : 0, 0));
  return union(skin, ...bosses).cut(alongY(0.55, -3, 3));
}

const wristPin = alongY(0.54, -2.1, 2.1).cut(alongY(0.3, -3, 3));

function crankshaft() {
  const web = [
    [-1.45, THROW], { through: [0, THROW + 1.5] }, [1.45, THROW], { spline: [[1.15, 1.2], [1.6, -0.3], [3.2, -1.7]] },
    [4.75, -3.45], { through: [0, -5.88] }, [-4.75, -3.45], [-3.2, -1.7], { spline: [[-1.6, -0.3], [-1.15, 1.2]] },
  ];
  const cheek = plate(web, 1.28, 2.45);
  const throwPin = alongY(1.2, -1.3, 1.3).at(0, 0, THROW);
  const front = onShaft([[0, -14.6], [0.82, -14.6], [0.95, -14.35], [0.95, -13.6], [1.18, -13.5], [1.19, -10.9], [1.25, -10.7], [1.25, -1.9], [0, -1.9]]);
  const rear = alongY(1.15, 1.9, 7.85);
  const bolts = [-1, 1].map((face) => boltRing(2, 2.3, 2.5 * face, 0.36, face, 90).at(0, 0, -2.4));
  const shaft = union(cheek, cheek.mirror("y"), throwPin, front, rear, ...bolts)
    .cut(alongY(0.6, -2.6, 2.6).at(0, 0, THROW), cylinder(0.001 + 0.45, 3).rotate("x", -90).at(0, -14.6, 0));
  return turned(shaft, CRANK_DEGREES);
}

// ---- Crankcase and what hangs on it. ----

const CAVITY = 6.92;
const PADS = Array.from({ length: CYLINDERS }, (_, i) => turned(disc(2.82, 7.0, SEAT - CLEAR), STEP * i));
const BORES = Array.from({ length: CYLINDERS }, (_, i) => turned(disc(BARREL_OUTER + 0.02, 5.5, 10), STEP * i));

function mainCase() {
  const ring = onShaft([[CAVITY, -3.05], [8.0, -3.05], [8.0, 3.05], [CAVITY, 3.05]]);
  const lips = [-1, 1].map((face) => onShaft([[CAVITY, -0.19], [8.38, -0.19], { through: [8.46, 0] }, [8.38, 0.19], [CAVITY, 0.19]]).at(0, 3.22 * face, 0));
  return union(ring, ...lips, ...PADS).cut(...BORES);
}


// [M] a cone below, a level shelf above it for the two magnetos, and the drive housing between them.
const SHELF_Z = 1.5;
const SHELF_BACK = -5.95;
function noseCase() {
  const cone = onShaft([
    [0, -9.6], [3.7, -9.6], [3.7, -9.15], [3.5, -9.05],
    { spline: [[4.7, -8.2], [6.0, -6.7], [7.3, -5.3], [7.9, -4.25]] }, [8.0, -3.75], [8.38, -3.75], [8.38, -3.44], [0, -3.44],
  ]).cut(box(30, 10, 20).at(0, SHELF_BACK - 5, SHELF_Z + 10));
  const tip = onShaft([[0, -10.7], [1.85, -10.7], [1.95, -10.25], [2.2, -10.15], [2.25, -9.75], [3.7, -9.6], [3.7, -9.15], [0, -9.15]]);
  const shelf = box(19.4, 4.2, 0.42).edges("|Z").fillet(0.5).at(0, -8.05, SHELF_Z - 0.21);
  const web = plate([[-9.2, 0], [9.2, 0], [4.2, -3.3], [-4.2, -3.3]], -0.2, 0.2).at(0, 0, SHELF_Z - 0.3);
  const housing = box(6.6, 3.8, 6).edges("|Y").fillet(0.9).edges("<Y").fillet(0.3).at(0, -7.4, SHELF_Z + 1.5);
  const drives = [-1, 1].map((side) => bar([side * 3.2, -8.1, 3.75], [side * 4.68, -8.1, 3.75], 0.82));
  const guides = Array.from({ length: CYLINDERS }, (_, i) => turned(union(...[-1, 1].map((side) => {
    const foot = pushFoot(side);
    const top = pushTop(side);
    const at = (z) => foot.map((v, j) => v + (top[j] - v) * ((z - foot[2]) / (top[2] - foot[2])));
    return union(bar(at(5.3), at(7.25), 0.62), bar(at(7.25), at(7.62), 0.72));
  })), STEP * i));
  const sump = union(box(2.1, 2.0, 2.2).edges("|Z").fillet(0.5).at(0, -6.5, -6.5), box(1.9, 1.9, 0.35).edges("|Z").fillet(0.5).at(0, -6.5, -7.75));
  return union(cone, tip, shelf, web.at(0, -6.5, 0), web.at(0, -9.4, 0), housing, ...drives, ...guides, sump).cut(alongY(1.28, -12, 0));
}

// [M] The two magnetos lie crosswise. `side` is which way the outer end points.
const MAGNETO_Y = -8.1;
const arch = (half, top) => [[-half, 0], [half, 0], [half, top - half], { through: [0, top] }, [-half, top - half]];
const acrossX = (outline, x0, x1) => extrude(outline, x1 - x0).rotate("x", 90).rotate("z", 90).at((x0 + x1) / 2, 0, 0);
function magnetoParts(side) {
  const foot = SHELF_Z + CLEAR;
  const body = union(
    acrossX(arch(2.0, 2.75), 5.0, 12.0),
    acrossX(arch(1.75, 4.9), 7.0, 11.6),
    acrossX(arch(2.2, 7.0), 4.7, 7.0).edges("|Y").fillet(0.2),
    bar([11.9, 0, 2.3], [12.35, 0, 2.3], 1.0),
    bar([12.3, 0, 2.3], [12.6, 0, 2.3], 0.6),
  );
  const strap = acrossX(arch(2.27, 7.07), 5.45, 6.25).cut(acrossX(arch(2.2 + 0.004, 7.004), 5, 7), box(4, 6, 6).at(6, 0, 0));
  const put = (shape) => (side > 0 ? shape : shape.mirror("x")).at(0, MAGNETO_Y, foot);
  const leads = [5.0, 5.35, 6.35, 6.7].map((x) => pipe({ spline: [[x, -8.2, 8.3], [x + 0.1, -7.6, 9.35], [x + 0.35, -6.3, 9.6], [x + 0.6, -4.9, 8.6], [x + 0.6, -4.25, 7.0]] }, 0.26));
  const leadSet = union(...leads);
  return { body: put(body), strap: put(strap), leads: side > 0 ? leadSet : leadSet.mirror("x") };
}

// The mixture drum: a boss for each intake pipe, a bolted rim, a ribbed rear wall.
function induction() {
  const drum = onShaft([
    [1.3, 3.44], [8.38, 3.44], [8.38, 3.75], [7.85, 3.8], [7.85, 4.1], { through: [8.32, 4.35] }, [8.5, 4.9],
    [8.5, 6.2], [9.15, 6.25], [9.15, 6.8], [8.75, 6.8], [8.5, 6.45], [5.8, 7.0], [5.6, 7.9], [1.3, 7.9],
  ]);
  const bosses = Array.from({ length: CYLINDERS }, (_, i) => turned(disc(1.16, 7.6, 8.93).at(0, INTAKE_PIPE_Y, 0), STEP * i));
  const ribs = Array.from({ length: CYLINDERS }, (_, i) => turned(box(0.42, 0.9, 2.9).at(0, 6.85, 7.05), STEP * i + STEP / 2));
  return union(drum, ...bosses, ...ribs, boltRing(18, 8.95, 6.8, 0.17, 1, 10));
}

// [S] in outline, [M] for its round cover: the case hangs below the shaft.
function accessoryCase() {
  const adapter = onShaft([[0, 7.925], [5.3, 7.925], [5.2, 8.5], [0, 8.5]]);
  const body = box(8.6, 4.8, 9.8).edges("|Y").fillet(1.3).edges(">Y").fillet(0.35).at(0, 10.6, -2.3);
  const shoulder = box(6.2, 2.4, 2.6).edges("|Y").fillet(1.0).at(0, 9.2, 2.6);
  const cover = union(alongY(3.1, 12.9, 13.4), alongY(2.1, 13.3, 13.6), boltRing(6, 2.62, 13.4, 0.22, 1, 30)).at(0, 0, -2.2);
  const pump = union(alongY(0.95, 12.9, 13.35).at(2.9, 0, -5.9), box(2.2, 2.6, 3.4).edges("|X").fillet(0.5).at(-4.8, 10.4, -3.4));
  const drain = disc(0.5, -7.9, -7.0).at(0, 10.6, 0);
  return union(adapter, body, shoulder, cover, pump, drain);
}

// Mixture pipe and triple-outlet carburettor, from Fig. 83: body 4.9 to 12.2 aft of the cylinders, 16.7 to 21.7 below the axis.
function carburettor() {
  // The jacketed mixture pipe in the plane of Fig. 83, as [aft, up].
  const jacket = [
    [3.15, -8.6], [6.35, -8.6], [6.35, -9.9], { through: [6.62, -10.72] }, [7.4, -11.05],
    { spline: [[8.5, -11.25], [9.6, -11.65]] }, [10.4, -12.3], [10.4, -13.6], { through: [10.2, -14.1] }, [9.7, -14.3],
    [4.2, -14.3], [4.2, -12.8], { spline: [[3.65, -11.9], [3.3, -10.8]] }, [3.15, -9.6],
  ];
  const mixturePipe = extrude(jacket, 7.4).rotate("x", 90).rotate("z", 90);
  const flange = box(8.2, 4.6, 0.32).edges("|Z").fillet(0.7).at(0, 8.3, -14.47);
  const throttles = box(7.4, 3.7, 1.7).edges("|Z").fillet(0.9).at(0, 8.3, -15.4);
  const lid = box(7.6, 7.0, 0.3).edges("|Z").fillet(1.0).at(0, 8.65, -16.35);
  const bowl = box(7.0, 6.4, 5.0).edges("|Z").fillet(1.0).edges("<Z").fillet(0.4).at(0, 8.65, -18.95);
  const plugs = [-2.3, 0, 2.3].map((x) => alongY(0.62, 10.0, 10.5).at(x, 0, -15.4));
  const drain = nut(0.95, 0.5).rotate("x", -90).at(0, 11.85, -20.2);
  const spindle = [-1, 1].map((side) => union(
    alongY(0.4, 5.8, 12.4).at(side * 3.62, 0, -19.2),
    ...[6.8, 10.8].map((y) => box(0.9, 1.0, 1.7).at(side * 3.55, y, -19.3)),
  ));
  return union(mixturePipe, flange, throttles, lid, bowl, ...plugs, drain, ...spindle).cut(induction());
}

// [S] Fig. 83: down from the nose, back under the engine to the oil jacket.
function oilPipe() {
  const tube = pipe([[0, -6.5, -7.94], [0, -6.5, -10.0], [0, 2.6, -13.55], [0, 4.18, -13.55]], 0.95, { bend: 1.1 });
  return union(tube, disc(0.75, -8.4, -7.94).at(0, -6.5, 0), alongY(0.72, 3.7, 4.18).at(0, 0, -13.55));
}

function hub() {
  const flange = onShaft([[1.21, -12.45], [3.55, -12.45], { through: [3.68, -12.25] }, [3.55, -12.05], [2.2, -11.95], [1.95, -11.5], [1.85, -11.0], [1.21, -11.0]]);
  const collar = onShaft([[1.21, -13.45], [2.0, -13.45], [2.55, -13.2], [2.55, -12.95], [1.21, -12.95]]);
  const lock = extrude(hexagon(1.55), 0.5).cut(cylinder(1.21, 2)).rotate("x", 90).at(0, -13.72, 0);
  return { flange: union(flange, collar), lock, bolts: boltRing(8, 2.95, -12.465, 0.3, -1, 22.5) };
}

// ---- Assembly. ----

const front = box(60, 30, 60).at(0, -15, 0);
const cut = (shape) => (OPEN_FRONT ? shape.cut(front) : shape);

const barrel = cut(buildBarrel());
const head = cut(buildHead());
const rockerA = buildRocker(-1);
const rockerB = buildRocker(1);
const intake = buildIntake();
const exhaust = cut(buildExhaust());
const lead = buildLead();
const plugs = { f: buildPlug(-1), r: buildPlug(1) };
const pushA = buildPushrod(-1);
const pushB = buildPushrod(1);
const link = linkRod();
const piston = pistonShape();

const parts = {};
const add = (name, shape, look) => (parts[name] = shape.scale(IN).material(look));

const terminals = OPEN_FRONT ? [plugs.r] : [plugs.f, plugs.r];
const cylinderParts = [
  ["barrel", barrel, BLACK],
  ["head", head, HEAD_ALLOY],
  ["rockers", union(rockerA.box, rockerB.box), ENAMEL],
  ["bright", union(rockerA.seam, rockerB.seam, ...terminals.map((plug) => plug.terminal)), STEEL],
  ["intake", intake, ENAMEL],
  ["exhaust", exhaust, EXHAUST],
  ["plugs", union(...terminals.map((plug) => plug.metal)), BRONZE],
  ["porcelain", union(...terminals.map((plug) => plug.porcelain)), CERAMIC],
  ...(OPEN_FRONT ? [] : [["pushrods", union(pushA, pushB), DARK_STEEL], ["lead", lead, COPPER]]),
];
for (const [name, shape, look] of cylinderParts) {
  for (let i = 0; i < CYLINDERS; i++) add(`${name}${i + 1}`, turned(shape, STEP * i), look);
}

for (let i = 0; i < CYLINDERS; i++) {
  const n = i + 1;
  const { big, wrist } = joint(i);
  const lean = Math.atan2(wrist[0] - big[0], wrist[1] - big[1]) / RAD;
  if (i > 0) {
    add(`rod${n}`, turned(link, lean).at(big[0], 0, big[1]), ROD_STEEL);
    add(`linkpin${n}`, linkPinShape.at(big[0], 0, big[1]), BRONZE);
  }
  add(`piston${n}`, turned(piston, STEP * i).at(wrist[0], 0, wrist[1]), PISTON_ALLOY);
  add(`wristpin${n}`, wristPin.at(wrist[0], 0, wrist[1]), DARK_STEEL);
}

add("rod1", turned(masterRod(), masterTilt).at(crankpin[0], 0, crankpin[1]), ROD_STEEL);
add("crankshaft", crankshaft(), DARK_STEEL);
add("crankcase", cut(mainCase()), CASE_ALLOY);
add("rearSeamBolts", boltRing(36, 8.1, 3.765, 0.19, 1, 5), DARK_STEEL);
add("induction", induction(), CASE_ALLOY);
add("accessoryCase", accessoryCase(), CASE_ALLOY);
add("carburettor", carburettor(), CASE_ALLOY);

if (!OPEN_FRONT) {
  add("noseCase", noseCase(), CASE_ALLOY);
  for (const side of [-1, 1]) {
    const hand = side > 0 ? "Right" : "Left";
    const { body, strap, leads } = magnetoParts(side);
    add(`magneto${hand}`, body, ENAMEL);
    add(`magnetoStrap${hand}`, strap, LEATHER);
    add(`magnetoLeads${hand}`, leads, COPPER);
  }
  add("oilPipe", oilPipe(), DARK_STEEL);
  add("noseSeamBolts", boltRing(36, 8.12, -3.765, 0.19, -1, 5), DARK_STEEL);
  add("noseRingBolts", boltRing(12, 3.2, -9.615, 0.2, -1, 0), DARK_STEEL);
  add("noseTipBolts", boltRing(6, 1.55, -10.715, 0.17, -1, 30), DARK_STEEL);
  add("ignitionRing", torus(9.0, 0.3).rotate("x", 90).at(0, -4.2, 0), COPPER);
  const { flange, lock, bolts } = hub();
  add("hub", flange, STEEL);
  add("hubNut", lock, BRONZE);
  add("hubBolts", bolts, DARK_STEEL);
}

return parts;
