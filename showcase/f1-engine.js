// The Rocketdyne F-1, first-stage engine of the Saturn V, as a display model at 1:25 (about 233 mm tall).
//
// SOURCES (US government work, made by Rocketdyne under NASA contract):
//  [ED]  R-3896-1, F-1 Rocket Engine Technical Manual, Engine Data, 31 Mar 1967 with changes to 1972
//        https://archive.org/details/r-3896-1-technical-manual-engine-data-f-1-rocket-engine-31-mar-1967
//        fig 2-22 engine envelope (dimensioned), fig 2-21 sheets 1-3 (two side elevations and the forward end),
//        fig 2-14 (side and end views), fig 2-21 interface table, para 1-14..1-16 (tubes), para 1-72 (heat exchanger)
//  [FM]  F-1 Engine Familiarization Training Manual, R-3896-1, figs 1-1..1-3, 1-6, 1-8, 1-12..1-14
//        https://archive.org/details/rocketdyne-f1-engine-familiarization-manual
//  [CH]  NASA chart "F-1 ENGINE", IND B1413D: the extension's stiffening bands, the chamber's bands
//        https://commons.wikimedia.org/wiki/File:F-1_rocket_engine.jpg
//
// Lengths below are engine inches. A "station" is the distance below the gimbal centre, as fig 2-22 gives it.
// X is toward the turbopump, Y toward the No. 1 (+) and No. 2 (-) sides, model Z = 0 at the nozzle exit.
//
// STATED in [ED]: gimbal to exit 215.50, to the extension joint 150.00, envelope 147 dia at exit and 125 at the joint,
//   throat area 961.4 sq in (35.0 dia), expansion 3:1 at about 30 below the throat, 10:1 chamber, 16:1 with extension,
//   178 primary tubes, 356 secondary below 3:1, turbopump inlets 50 off the axis and fuel inlets 25.87 either side,
//   gimbal actuator mounts at 35.36, 35.36, station 48.9, heat exchanger 58 long, 40 to 24 dia, turbopump 60 long.
// TRACED from fig 2-21 sheet 3 (5.45 px per inch): the bell's outline, the throat station, the exhaust manifold's
//   centre line and taper, the heat exchanger and bellows, the duct runs and valve places.
// MY OWN: every wall thickness, tube crown shape, band sizes and stations to the nearest inch, flange bolt counts,
//   the pump volutes' exact curves, valve bodies, gas generator and hypergol housings, small lines, all colours.

const INCH_AT_SCALE = 25.4 / 25;
const EXIT_STATION = 215.5;
const mm = (inches) => inches * INCH_AT_SCALE;
const zOf = (station) => mm(EXIT_STATION - station);
const at3 = (x, y, station) => [mm(x), mm(y), zOf(station)];

const PUMP_X = 50;
const FUEL_INLET_Y = 25.87;

const TUBE_STEEL = { color: "#b7b2a8", metalness: 1, roughness: 0.3 };
const BAND_STEEL = { color: "#8d8a84", metalness: 1, roughness: 0.36 };
const HOT_WALL = { color: "#3a302a", metalness: 0.8, roughness: 0.55 };
const EXTENSION_DARK = { color: "#57565a", metalness: 0.9, roughness: 0.4 };
const MANIFOLD_STEEL = { color: "#a29c91", metalness: 1, roughness: 0.34 };
const PUMP_ALLOY = { color: "#8f918c", metalness: 0.85, roughness: 0.46 };
const DUCT_BRIGHT = { color: "#d9d6cf", metalness: 1, roughness: 0.24 };
const PANEL_ALLOY = { color: "#aeada7", metalness: 0.85, roughness: 0.4 };
const BLACK = { color: "#17181b", metalness: 0.4, roughness: 0.38 };
const COPPER = { color: "#c07a45", metalness: 1, roughness: 0.3 };
const BOLT_STEEL = { color: "#e1e3e6", metalness: 1, roughness: 0.2 };

const radians = (deg) => (deg * Math.PI) / 180;
const mix = (from, to, share) => from + (to - from) * share;

// ---- the bell: outline of the tube crowns, [station, radius], traced from fig 2-21
const BELL = [
  [22, 23.0], [40, 22.8], [48, 20.6], [54, 19.3], [63, 21.6], [72, 25.6], [83, 30.9], [92, 35.6],
  [102, 39.8], [113, 44.8], [124, 49.6], [132, 52.5], [140, 55.0], [150, 57.6],
];
/** Monotone cubic through BELL, so bands and lines sit on the same curve as the tubes. */
function bellRadius(station) {
  const last = BELL.length - 1;
  const slope = (i) => {
    const before = i === 0 ? null : (BELL[i][1] - BELL[i - 1][1]) / (BELL[i][0] - BELL[i - 1][0]);
    const after = i === last ? null : (BELL[i + 1][1] - BELL[i][1]) / (BELL[i + 1][0] - BELL[i][0]);
    if (before === null) return after;
    if (after === null) return before;
    if (before * after <= 0) return 0;
    return (2 * before * after) / (before + after);
  };
  let i = 0;
  while (i < last - 1 && station > BELL[i + 1][0]) i += 1;
  const width = BELL[i + 1][0] - BELL[i][0];
  const t = (station - BELL[i][0]) / width;
  const t2 = t * t;
  const t3 = t2 * t;
  return (2 * t3 - 3 * t2 + 1) * BELL[i][1] + (t3 - 2 * t2 + t) * width * slope(i)
    + (-2 * t3 + 3 * t2) * BELL[i + 1][1] + (t3 - t2) * width * slope(i + 1);
}

// The bell's wall, which stands for the 178 cooling tubes and the 356 below them. Stations run down the engine.
const PRIMARY_TUBES = 178;
const THROAT_STATION = 54;
const SPLIT_STATION = 83;
const TUBE_END_STATION = 149;
const TUBE_FILL = 0.88;
const TUBE_BACK = 0.3;
const primaryStations = [THROAT_STATION, 63, 72, SPLIT_STATION];
const secondaryStations = [SPLIT_STATION + 0.2, 92, 102, 113, 124, 136, TUBE_END_STATION];
const tubeHalf = (station, count) => (Math.PI * mm(bellRadius(station)) * TUBE_FILL) / count;

// The hot wall, seen from below, and the smooth jacket above the throat.
const LINER_WALL = 1.0;
const wall = (stations, outerRadius, thickness) => {
  const outer = stations.map((s) => [outerRadius(s), zOf(s)]).reverse();
  const inner = outer.map(([r, z]) => [r - thickness, z]).reverse();
  return revolve([outer[0], { spline: outer.slice(1, -1) }, outer[outer.length - 1], inner[0], { spline: inner.slice(1, -1) }, inner[inner.length - 1]]);
};
const linerRadius = (s) => mm(bellRadius(s)) - TUBE_BACK * tubeHalf(s, s < SPLIT_STATION ? PRIMARY_TUBES : PRIMARY_TUBES * 2) - 0.12;
const liner = wall([...primaryStations, ...secondaryStations.slice(1, -1), 149.6], linerRadius, LINER_WALL).material(HOT_WALL);
const jacket = wall([29, 34, 40, 44, 48, 51, THROAT_STATION + 0.2], (s) => mm(bellRadius(s)), 2.4).material(TUBE_STEEL);

// ---- reinforcing bands round the chamber
function band(station, width, proud) {
  const top = station - width / 2;
  const bottom = station + width / 2;
  const inner = (s) => mm(bellRadius(s)) - 0.25;
  const outer = (s) => mm(bellRadius(s) + proud);
  return revolve([[inner(bottom), zOf(bottom)], [outer(bottom), zOf(bottom)], [outer(top), zOf(top)], [inner(top), zOf(top)]]);
}
const BAND_STATIONS = [45, 50.5, 58, 63.5, 69, 75, 81, 87.5, 94, 100.5, 107, 113.5, 120, 126.5, 133];
const FUEL_RETURN_STATION = 147.6;
const fuelReturn = torus(mm(bellRadius(FUEL_RETURN_STATION) + 0.6), mm(2.1)).at(0, 0, zOf(FUEL_RETURN_STATION));
const chamberBands = union(...BAND_STATIONS.map((s) => band(s, 1.25, 0.55)), band(SPLIT_STATION, 2.6, 0.9), fuelReturn).material(BAND_STEEL);

// ---- bolted flanges: the discs join their parts, the bolt heads are a body of their own
const BOLT_HEADS = [];
/** A flange disc on +Z, put where `place` says, with its ring of bolt heads standing on both faces. */
function flange(place, pipeRadius, { lip = 1.7, thick = 1.7, bolts = 14 } = {}) {
  const bolt = cylinder(mm(0.5), mm(thick + 1.3)).at(mm(pipeRadius + lip * 0.6), 0, 0);
  BOLT_HEADS.push(place(around(bolt, bolts)));
  return place(cylinder(mm(pipeRadius + lip), mm(thick)));
}
const alongX = (x, y, station) => (shape) => shape.rotate("y", 90).at(...at3(x, y, station));
const alongY = (x, y, station) => (shape) => shape.rotate("x", 90).at(...at3(x, y, station));
const upright = (x, y, station) => (shape) => shape.at(...at3(x, y, station));
/** A turned body standing on its own axis: [radius, station] from the bottom up. */
const turned = (points, x = 0, y = 0) => revolve(points.map((p) => (Array.isArray(p) ? [mm(p[0]), zOf(p[1])] : { spline: p.spline.map(([r, s]) => [mm(r), zOf(s)]) }))).at(mm(x), mm(y), 0);

// ---- injector, fuel inlet manifold, oxidizer dome, gimbal
const FUEL_MANIFOLD_STATION = 31;
const fuelManifold = torus(mm(24.5), mm(4.2)).at(0, 0, zOf(FUEL_MANIFOLD_STATION));
const injectorFlange = turned([[0, 30], [23.5, 30], [23.5, 25], [27, 25], [27, 21.5], [25, 21.5], [25, 17.5], [27, 17.5], [27, 15], [0, 15]]);
const domeShell = turned([[0, 15.4], [24.5, 15.4], { spline: [[23.6, 11], [20.5, 7], [15, 3.6]] }, [10.5, 2.4], [10.5, 0.4], [0, 0.4]]);
const domeBoltRing = (radius, station, count) => around(cylinder(mm(0.8), mm(2.4)).at(mm(radius), 0, zOf(station)), count);
const loxInlet = (side) => union(
  pipe([at3(0, side * 33, 8.5), at3(0, side * 12, 8.5)], mm(12)),
  flange(alongY(0, side * 29, 8.5), 6, { bolts: 16 }),
);
const dome = union(domeShell, injectorFlange, fuelManifold, loxInlet(1), loxInlet(-1)).material(PUMP_ALLOY);
const domeBolts = union(domeBoltRing(25.6, 17, 48), domeBoltRing(25.6, 22.5, 48), domeBoltRing(8.8, 0.2, 14)).material(BOLT_STEEL);

const gimbalSeat = turned([[0, 0.4], [7.6, 0.4], [7.6, -2], [5.6, -3], [5.6, -6.5], [7.8, -6.5], [7.8, -9], [0, -9]]);
const gimbalSlot = box(mm(6), mm(1.7), mm(4)).at(mm(4.6), 0, zOf(-8.6));
const gimbal = gimbalSeat.cut(around(gimbalSlot, 4).rotate("z", 45)).material(BLACK);

// ---- turbopump: LOX volute, fuel volute, turbine, on one axis beside the chamber
const inletNeck = turned([[0, 2], [11, 2], [11, -3], [9.5, -4], [9.5, -11], [13, -11], [13, -13.5], [0, -13.5]], PUMP_X);
const loxVolute = turned([[0, 18], [13, 18], [15, 14.5], { spline: [[19.5, 11], [20.5, 6], [18.5, 1.5]] }, [13, 0.5], [0, 0.5]], PUMP_X);
const pumpWaist = turned([[0, 22], [13, 22], [13, 17.5], [0, 17.5]], PUMP_X);
const fuelVolute = turned([[0, 41], [17, 41], [19.5, 38.5], { spline: [[23.2, 33], [22.8, 27], [19, 22.5]] }, [14, 21.5], [0, 21.5]], PUMP_X);
const turbineInlet = turned([[0, 51.5], [18, 51.5], { spline: [[20.3, 46], [18, 42]] }, [15, 40.5], [0, 40.5]], PUMP_X);
const turbine = turned([[0, 60.5], [20, 60.5], [20, 59], [22.3, 59], [22.3, 52.5], [20.5, 52.5], [20.5, 51], [0, 51]], PUMP_X);
const flangeRing = (radius, station, thick) => flange(upright(PUMP_X, 0, station), radius - 1.4, { lip: 1.4, thick, bolts: 30 });
const voluteRib = box(mm(3.2), mm(1.2), mm(9)).at(mm(PUMP_X + 19.4), 0, zOf(8));
const fuelRib = box(mm(3.2), mm(1.3), mm(12)).at(mm(PUMP_X + 21.4), 0, zOf(31));
const ribs = union(
  around(voluteRib.at(mm(-PUMP_X), 0, 0), 18).at(mm(PUMP_X), 0, 0),
  around(fuelRib.at(mm(-PUMP_X), 0, 0), 14).at(mm(PUMP_X), 0, 0),
);
const loxOutlet = (side) => union(
  pipe([at3(PUMP_X - 2, side * 8, 6), at3(PUMP_X - 2, side * 27, 6)], mm(11)),
  flange(alongY(PUMP_X - 2, side * 26, 6), 5.5, { bolts: 16 }),
);
const fuelOutlet = (side) => union(
  pipe([at3(PUMP_X + 8, side * 10, 29), at3(PUMP_X + 8, side * 29, 29)], mm(10)),
  flange(alongY(PUMP_X + 8, side * 28, 29), 5, { bolts: 14 }),
);
const fuelInlet = (side) => union(
  pipe([at3(PUMP_X, side * FUEL_INLET_Y, -11), at3(PUMP_X, side * FUEL_INLET_Y, 16), at3(PUMP_X, side * 17, 31)], mm(12.5), { bend: mm(10) }),
  flange(upright(PUMP_X, side * FUEL_INLET_Y, -10), 6.25, { bolts: 16 }),
  flange(upright(PUMP_X, side * FUEL_INLET_Y, 12), 6.25, { lip: 1.2, bolts: 12 }),
);
const turbopump = union(
  inletNeck, loxVolute, pumpWaist, fuelVolute, turbineInlet, turbine, ribs,
  flangeRing(21.5, 18.5, 1.6), flangeRing(19, 21, 1.6), flangeRing(23.6, 41, 2), flangeRing(23.6, 51.8, 2), flangeRing(23.8, 59.6, 2),
  flangeRing(16, -12.5, 2), flangeRing(14.5, 0.8, 1.6),
  loxOutlet(1), loxOutlet(-1), fuelOutlet(1), fuelOutlet(-1), fuelInlet(1), fuelInlet(-1),
).material(PUMP_ALLOY);

// ---- interface panel over the three inlets, fig 2-22 view B-B
const PANEL_HALF = 15.75;
const PANEL_STATION = -8;
const panelOutline = (half) => [
  [mm(PUMP_X - half), mm(-FUEL_INLET_Y)], { through: [mm(PUMP_X), mm(-FUEL_INLET_Y - half)] }, [mm(PUMP_X + half), mm(-FUEL_INLET_Y)],
  [mm(PUMP_X + half), mm(FUEL_INLET_Y)], { through: [mm(PUMP_X), mm(FUEL_INLET_Y + half)] }, [mm(PUMP_X - half), mm(FUEL_INLET_Y)],
];
const panelRim = extrude(panelOutline(PANEL_HALF), mm(5)).cut(extrude(panelOutline(PANEL_HALF - 2), mm(7)).at(0, 0, mm(-1)));
const panelWeb = extrude(panelOutline(PANEL_HALF - 1.5), mm(1.2))
  .cut(cylinder(mm(11), mm(8)).at(mm(PUMP_X), 0, 0))
  .cut(cylinder(mm(9), mm(8)).at(mm(PUMP_X), mm(FUEL_INLET_Y), 0))
  .cut(cylinder(mm(9), mm(8)).at(mm(PUMP_X), mm(-FUEL_INLET_Y), 0));
const panelBolt = (x, y) => cylinder(mm(0.6), mm(2.2)).at(mm(x), mm(y), mm(1.2));
const panelBolts = union(...[-1, 1].flatMap((side) => Array.from({ length: 9 }, (_, i) => panelBolt(PUMP_X + side * (PANEL_HALF - 1), -FUEL_INLET_Y + (i * FUEL_INLET_Y) / 4))));
const interfacePanel = union(panelRim, panelWeb, panelBolts).at(0, 0, zOf(PANEL_STATION + 2.5)).material(PANEL_ALLOY);

// ---- heat exchanger, bellows and exhaust duct, from the turbine down to the manifold
const HX_X = 51.5;
const exchanger = turned([
  [0, 90], [14.6, 90], [15, 88], [19.6, 80], [19.6, 64], [20.1, 64], [20.1, 60.2], [0, 60.2],
], HX_X);
const exchangerRings = [63, 71, 79].map((s) => torus(mm(19.6), mm(0.75)).at(mm(HX_X), 0, zOf(s)));
const BELLOWS_FOLDS = 6;
const BELLOWS_TOP = 89;
const BELLOWS_BOTTOM = 106;
const bellowsFlank = Array.from({ length: BELLOWS_FOLDS * 4 - 1 }, (_, i) => {
  const share = (i + 1) / (BELLOWS_FOLDS * 4);
  const swell = [13.2, 14.3, 15.4, 14.3][(i + 1) % 4];
  return [mm(swell), zOf(mix(BELLOWS_BOTTOM, BELLOWS_TOP, share))];
});
const BELLOWS_LEAN_DEG = -Math.atan((57.5 - HX_X) / (BELLOWS_BOTTOM - BELLOWS_TOP)) * (180 / Math.PI);
const bellowsLength = mm(Math.hypot(57.5 - HX_X, BELLOWS_BOTTOM - BELLOWS_TOP));
const bellowsShare = (z) => (z - zOf(BELLOWS_BOTTOM)) / (zOf(BELLOWS_TOP) - zOf(BELLOWS_BOTTOM));
const bellows = revolve([
  [0, 0], [mm(13.2), 0],
  { spline: bellowsFlank.map(([r, z]) => [r, bellowsShare(z) * bellowsLength]) },
  [mm(13.2), bellowsLength], [0, bellowsLength],
]).rotate("y", BELLOWS_LEAN_DEG).at(...at3(57.5, 0, BELLOWS_BOTTOM));
const exhaustElbow = pipe({ spline: [at3(57.3, 0, 105), at3(59.2, 0, 116), at3(59.7, 0, 128), at3(59.6, 0, 138)] }, mm(24));
const ductFlange = (radius, x, station) => flange(upright(x, 0, station), radius, { lip: 1.3, thick: 1.6, bolts: 26 });
// The duct lies against the bell, so it is trimmed to the bell's own outline.
const coreStations = [72, 83, 92, 102, 113, 124, 136, 149];
const coreOutline = coreStations.map((s) => [mm(bellRadius(s) + 0.6), zOf(s)]).reverse();
const bellCore = revolve([[0, coreOutline[0][1]], coreOutline[0], { spline: coreOutline.slice(1, -1) }, coreOutline[coreOutline.length - 1], [0, coreOutline[coreOutline.length - 1][1]]]);
const exhaustDuct = union(
  exchanger, ...exchangerRings, bellows, exhaustElbow,
  ductFlange(20.6, HX_X, 62), ductFlange(15, HX_X, 89), ductFlange(13.6, 57.5, 106.5), ductFlange(12, 59.4, 118),
).cut(bellCore).material(MANIFOLD_STEEL);

// ---- turbine exhaust manifold: two halves from the duct round to the far side, narrowing as they go
const MANIFOLD_BIG = 11.5;
const MANIFOLD_SMALL = 5.6;
const manifoldPoint = (deg) => {
  const share = Math.abs(deg) / 180;
  const radius = mix(59.6, 58.6, share);
  const station = 142 - 3.2 * Math.cos(radians(deg));
  return at3(radius * Math.cos(radians(deg)), radius * Math.sin(radians(deg)), station);
};
const manifoldTube = (deg) => mix(MANIFOLD_BIG, MANIFOLD_SMALL, Math.abs(deg) / 180);
const HALF_STEPS = 12;
const manifoldHalf = (side) => {
  const angles = Array.from({ length: HALF_STEPS + 1 }, (_, i) => side * (-4 + (i * 184) / HALF_STEPS));
  const start = manifoldTube(-4);
  return pipe({ spline: angles.map(manifoldPoint) }, mm(start * 2), { taper: MANIFOLD_SMALL / start });
};
const MANIFOLD_BANDS_DEG = [19, 43, 68, 77, 101, 128, 153, 172];
const manifoldBand = (deg) => {
  const tangentDeg = deg + 90;
  return torus(mm(manifoldTube(deg) + 0.25), mm(0.8)).rotate("y", 90).rotate("z", tangentDeg).at(...manifoldPoint(deg));
};
const exhaustManifold = union(manifoldHalf(1), manifoldHalf(-1)).material(MANIFOLD_STEEL);
const manifoldBands = union(...MANIFOLD_BANDS_DEG.flatMap((deg) => [manifoldBand(deg), manifoldBand(-deg)])).material(BAND_STEEL);

// ---- nozzle extension: smooth outside, 23 rows of shingles inside, hat bands
const EXTENSION = [[150, 57.9], [165, 62.2], [182, 66.4], [199, 69.4], [215.5, 71.6]];
function extensionRadius(station) {
  let i = 0;
  while (i < EXTENSION.length - 2 && station > EXTENSION[i + 1][0]) i += 1;
  const [s0, r0] = EXTENSION[i];
  const [s1, r1] = EXTENSION[i + 1];
  return mix(r0, r1, (station - s0) / (s1 - s0));
}
const SHINGLES = 23;
const SHINGLE_WALL = 1.1;
const SHINGLE_LAP = 0.55;
const shingleSteps = Array.from({ length: SHINGLES }, (_, i) => {
  const top = mix(150, 215.5, i / SHINGLES);
  const bottom = mix(150, 215.5, (i + 1) / SHINGLES);
  return [
    [mm(extensionRadius(top) - SHINGLE_WALL), zOf(top)],
    [mm(extensionRadius(bottom) - SHINGLE_WALL - SHINGLE_LAP), zOf(bottom)],
  ];
});
const extensionWall = revolve([
  [mm(EXTENSION[4][1]), zOf(215.5)],
  { spline: EXTENSION.slice(1, -1).reverse().map(([s, r]) => [mm(r), zOf(s)]) },
  [mm(EXTENSION[0][1]), zOf(150)],
  ...shingleSteps.flat(),
]);
function hatBand(station, width, height) {
  const top = station - width / 2;
  const bottom = station + width / 2;
  const crown = mm(extensionRadius(station) + height);
  const foot = (s, proud) => [mm(extensionRadius(s) + proud), zOf(s)];
  return revolve([
    foot(bottom + 0.9, -0.3), foot(bottom + 0.9, 0.3), { at: foot(bottom, 0.3), round: 0.25 },
    { at: [crown, zOf(bottom - 0.5)], round: 0.55 }, { at: [crown, zOf(top + 0.5)], round: 0.55 },
    { at: foot(top, 0.3), round: 0.25 }, foot(top - 0.9, 0.3), foot(top - 0.9, -0.3),
  ]);
}
const HAT_STATIONS = [162, 175.5, 188.5, 201];
const extensionJoint = revolve([[mm(56.9), zOf(152.2)], [mm(60.6), zOf(152.2)], [mm(60.2), zOf(150)], [mm(56.9), zOf(150)]]);
const aftBand = torus(mm(extensionRadius(213.6) + 0.05), mm(1.5)).at(0, 0, zOf(213.6));
const extension = union(extensionWall, extensionJoint, ...HAT_STATIONS.map((s) => hatBand(s, 3.4, 1.7)), aftBand).material(EXTENSION_DARK);
const boltAround = (radius, station, count, size = 0.7, tall = 1.8) => around(cylinder(mm(size), mm(tall)).at(mm(radius), 0, zOf(station)), count);
const extensionBolts = union(boltAround(59.7, 152.4, 90), ...HAT_STATIONS.map((s) => boltAround(extensionRadius(s - 2.3) + 0.35, s - 2.3, 72, 0.55, 0.9))).material(BOLT_STEEL);

// ---- high-pressure ducts, one pair each, with their valves beside the dome
const loxDuct = (side) => union(
  pipe([at3(PUMP_X - 2, side * 26, 6), at3(PUMP_X - 2, side * 41, 6), at3(0, side * 41, 8)], mm(8.4), { bend: mm(9) }),
  flange(alongX(34, side * 41, 6.6), 4.2),
  flange(alongX(13, side * 41, 7.5), 4.2),
);
const fuelDuct = (side) => union(
  pipe([
    at3(PUMP_X + 8, side * 28, 29), at3(PUMP_X + 13, side * 41.5, 29), at3(PUMP_X + 13, side * 41.5, 46),
    at3(3, side * 41.5, 49), at3(0, side * 41, 31),
  ], mm(7), { bend: mm(8.5) }),
  flange(alongX(45, side * 41.5, 46.4), 3.5, { bolts: 12 }),
  flange(alongX(20, side * 41.5, 47.9), 3.5, { bolts: 12 }),
);
const loxValve = (side) => union(
  alongX(0, side * 40.5, 8)(cylinder(mm(6.6), mm(11))),
  flange(alongX(6, side * 40.5, 8), 6, { bolts: 18 }),
  flange(alongX(-6, side * 40.5, 8), 6, { bolts: 18 }),
  flange(alongY(0, side * 33.5, 8.4), 6, { bolts: 18 }),
  upright(0, side * 41, 16)(cylinder(mm(3.6), mm(12))),
  flange(upright(0, side * 41, 19), 3.6, { lip: 1.2, thick: 1, bolts: 10 }),
);
const fuelValve = (side) => union(
  upright(0, side * 41, 30)(cylinder(mm(5.4), mm(9))),
  flange(upright(0, side * 41, 35), 5, { bolts: 14 }),
  flange(upright(0, side * 41, 25.4), 5, { bolts: 14 }),
  pipe([at3(0, side * 37, 30), at3(0, side * 26, 31)], mm(7)),
  alongX(-7, side * 41, 29.5)(cylinder(mm(3), mm(9))),
);
const propellantDucts = union(loxDuct(1), loxDuct(-1), fuelDuct(1), fuelDuct(-1)).material(DUCT_BRIGHT);
const valves = union(loxValve(1), loxValve(-1), fuelValve(1), fuelValve(-1)).material(PUMP_ALLOY);

// ---- outriggers: two arms for the gimbal actuators, struts that hold the turbopump
const strut = (from, to, dia) => union(
  pipe([at3(...from), at3(...to)], mm(dia)),
  pipe([at3(...from), at3(...from.map((v, i) => mix(v, to[i], 0.09)))], mm(dia * 1.6)),
  pipe([at3(...from.map((v, i) => mix(v, to[i], 0.91))), at3(...to)], mm(dia * 1.6)),
);
const ACTUATOR = { x: -35.36, y: 35.36, station: 48.9 };
const actuatorArm = (side) => {
  const tip = [ACTUATOR.x, side * ACTUATOR.y, ACTUATOR.station];
  const eye = alongY(...tip)(cylinder(mm(3.2), mm(4))).cut(alongY(...tip)(cylinder(mm(1.5), mm(6))));
  return union(
    strut([-18, side * 14, 25], [-34, side * 34, 48], 3.4),
    strut([-18, side * 13, 58], [-34, side * 34, 49.5], 3.4),
    strut([-4, side * 21, 40], [-33, side * 34.5, 48.5], 2.8),
    eye,
  );
};
const pumpSupports = (side) => union(
  strut([14, side * 17, 33], [38, side * 16, 19], 3),
  strut([14, side * 17, 59], [37, side * 16, 21], 2.6),
  strut([14, side * 17, 59], [39, side * 17, 46], 3),
  strut([13, side * 18, 33], [39, side * 17, 46], 2.2),
);
const outriggers = union(actuatorArm(1), actuatorArm(-1), pumpSupports(1), pumpSupports(-1)).material(BLACK);

// ---- gas generator, hypergol container, control valve
const gasGenerator = union(
  turned([[0, 58], { spline: [[6, 56.5], [8, 51], [6.5, 45.5]] }, [0, 44]], 27, 15),
  flange(upright(27, 15, 51), 6.6, { lip: 1.6, thick: 1.6, bolts: 16 }),
  pipe([at3(27, 15, 56), at3(36, 12, 57), at3(44, 8, 49)], mm(8), { bend: mm(5) }),
  alongY(27, 21, 48)(cylinder(mm(3.5), mm(9))),
);
const hypergol = union(
  alongY(-29, 4, 20)(cylinder(mm(3.2), mm(15))),
  flange(alongY(-29, 11, 20), 3.2, { lip: 1.2, thick: 1.2, bolts: 10 }),
  flange(alongY(-29, -3, 20), 3.2, { lip: 1.2, thick: 1.2, bolts: 10 }),
  pipe([at3(-29, 4, 20), at3(-22, 4, 22)], mm(3)),
);
const controlValve = box(mm(8), mm(6), mm(9)).at(...at3(12, 33, 27)).union(cylinder(mm(2.6), mm(6)).at(...at3(12, 33, 20)));
const accessories = union(gasGenerator, hypergol, controlValve).material(PUMP_ALLOY);

// ---- small lines: the bundle wrapped round the dome, and the drain lines down the bell
function wrapAround(radius, station, fromDeg, toDeg) {
  const steps = 8;
  return pipe({ spline: Array.from({ length: steps + 1 }, (_, i) => {
    const a = radians(mix(fromDeg, toDeg, i / steps));
    return at3(radius * Math.cos(a), radius * Math.sin(a), station);
  }) }, mm(1.5));
}
const bundle = [
  wrapAround(29.5, 12.5, 112, 248), wrapAround(31.5, 14.5, 108, 252), wrapAround(29.5, 19.5, 100, 260),
  wrapAround(31, 21.5, 104, 256), wrapAround(18, 1.5, 95, 265),
];
function drainLine(deg) {
  const a = radians(deg);
  const point = (radius, station) => at3(radius * Math.cos(a), radius * Math.sin(a), station);
  const onBell = [36, 48, 60, 72, 84, 96, 108, 120, 132].map((s) => point(bellRadius(s) + 2.2, s));
  const manifoldOuter = mix(59.6, 58.6, Math.abs(deg) / 180) + manifoldTube(deg);
  const overManifold = [136, 143, 150].map((s) => point(manifoldOuter + 2.6, s));
  const onExtension = [160, 170, 182, 196, 212].map((s) => point(extensionRadius(s) + 3.0, s));
  return pipe({ spline: [...onBell, ...overManifold, ...onExtension] }, mm(1.7));
}
const clip = (deg, station, radius) => sphere(mm(1.35)).at(...at3(radius * Math.cos(radians(deg)), radius * Math.sin(radians(deg)), station));
const DRAIN_DEG = [108, 118, -112];
const drainClips = DRAIN_DEG.flatMap((deg) => [60, 84, 108].map((s) => clip(deg, s, bellRadius(s) + 2.2)));
const smallLines = union(...bundle).material(COPPER);
const drainLines = union(...DRAIN_DEG.map(drainLine), ...drainClips).material(MANIFOLD_STEEL);

const flangeBolts = union(...BOLT_HEADS).material(BOLT_STEEL);

return {
  liner, jacket, chamberBands, extension, extensionBolts, exhaustManifold, manifoldBands, exhaustDuct, flangeBolts,
  dome, domeBolts, gimbal, turbopump, interfacePanel, propellantDucts, valves, outriggers, accessories, smallLines, drainLines,
};
