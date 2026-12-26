// An armillary sphere: the sky as brass rings about the earth. The sky turns on its axis inside the meridian,
// and the stand carries the meridian in a groove and the horizon on two arms.
const TILT = 23.4; // degrees: the ecliptic to the equator, and the pole off the vertical
const skyInner = 77;
const skyOuter = 82;
const meridianInner = 88;
const meridianOuter = 96;
const meridianThick = 4.4;
const horizonInner = 97;
const horizonOuter = 112;
const axisRadius = 1;
const runningGap = 0.2;

const BRASS = { color: "#dba54a", metalness: 1, roughness: 0.18 };
const SILVER = { color: "#d5dae2", metalness: 1, roughness: 0.16 };
const WOOD = { color: "#5b3a22", roughness: 0.35 };

const flatRing = (inner, outer, thick) => revolve([
  { at: [inner, -thick / 2], round: 0.5 },
  { at: [outer, -thick / 2], round: 0.5 },
  { at: [outer, thick / 2], round: 0.5 },
  { at: [inner, thick / 2], round: 0.5 },
]);
const upright = (ring) => ring.rotate("x", 90);
const tilted = (shape) => shape.rotate("y", TILT);
const degreeMarks = (radius, thick) => around(box(4, 0.6, 1).at(radius - 2, 0, thick / 2), 36);

// The sky, drawn with its pole straight up: two hoops through the poles, the equator, and the ecliptic leaning across it.
const hoop = upright(flatRing(skyInner, skyOuter, 2.4));
const crossHoop = upright(flatRing(skyInner + 0.5, skyOuter - 0.5, 2.4)).rotate("z", 90); // a little narrower, so the two cross cleanly
const poleBoss = cylinder(4, 7).at(0, 0, (skyInner + skyOuter) / 2);
const equator = flatRing(skyInner - 1, skyOuter + 1, 6);
const ecliptic = flatRing(skyInner - 1, skyOuter + 1, 10).rotate("x", TILT);
const axisHole = cylinder(axisRadius + runningGap, 240);
const sky = union(hoop, crossHoop, poleBoss, poleBoss.mirror("z"), equator, ecliptic).cut(cylinder(axisRadius, 240));

const finial = sphere(3.2);
const axis = cylinder(axisRadius, 206).union(finial.at(0, 0, 103), finial.at(0, 0, -103));

const earth = sphere(17).cut(cylinder(axisRadius, 240));
const moonRing = upright(flatRing(32, 35, 4)).cut(cylinder(axisRadius, 240));
const moon = sphere(4.4).at(33.5, 0, 0).cut(moonRing);

const meridian = upright(flatRing(meridianInner, meridianOuter, meridianThick).cut(degreeMarks(meridianOuter - 1, meridianThick))).cut(tilted(axisHole));
const horizon = flatRing(horizonInner, horizonOuter, 3.4).cut(degreeMarks(horizonOuter - 1, 3.4));

const horizonUnderside = -1.7;
const foot = revolve([
  [0, -172],
  { at: [48, -172], round: 2 },
  [48, -168],
  [46, -166],
  { spline: [[33, -161], [13, -150]], start: [-1, 0.1], end: [0, 1] },
  [8, -136],
  { at: [12, -133], round: 1.5 },
  { at: [12, -129], round: 1.5 },
  [8, -127],
  [8, -92],
  [0, -92],
]);
const arms = upright(flatRing(horizonOuter - 5, horizonOuter + 2, 7))
  .rotate("z", 90)
  .cut(box(300, 300, 200).at(0, 0, 100 + horizonUnderside));
const meridianGroove = upright(flatRing(meridianInner - 10, meridianOuter, meridianThick));
const stand = foot.union(arms).cut(meridianGroove);

return {
  sky: tilted(sky).material(BRASS),
  axis: tilted(axis).material(SILVER),
  earth: tilted(earth).material({ color: "#2f63c9", metalness: 0.6, roughness: 0.22 }),
  moonRing: tilted(moonRing).material(SILVER),
  moon: tilted(moon).material({ color: "#f3efe4", roughness: 0.4 }),
  meridian: meridian.material(BRASS),
  horizon: horizon.material(BRASS),
  stand: stand.material(WOOD),
  checks: [
    { touching: ["horizon", "stand"] },
    { touching: ["meridian", "stand"] },
    { touching: ["axis", "sky"] },
    { touching: ["axis", "earth"] },
    { touching: ["axis", "moonRing"] },
    { touching: ["moon", "moonRing"] },
  ],
};
