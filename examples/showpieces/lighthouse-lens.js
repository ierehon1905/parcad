// The first-order Fresnel lens of Block Island Southeast Light, 1874, as a model at 1:10.
// Every prism is traced from the measured drawing HAER RI-27, sheet 8 of 12 (Mabel A. Baiges, 1988; public domain), in mm of the real lens:
// [distance from the axis, height over the focal plane]. The rings and feet under it follow the station's drawing 3101 of 1928.
// The ribs, the lamp and the ring heights are not dimensioned on either sheet and are drawn to fit.
const SCALE = 0.1;
const FOCAL_LENGTH = 920;
const PANELS = 8;

const UPPER_PRISMS = [
  [[591.7, 1316.5], [504.0, 1258.0], [569.9, 1253.1]],
  [[534.5, 1195.1], [607.7, 1191.6], [632.4, 1252.6]],
  [[578.0, 1134.9], [646.3, 1128.1], [675.6, 1188.5]],
  [[613.2, 1081.5], [680.7, 1070.1], [714.3, 1134.3]],
  [[709.3, 1009.6], [747.0, 1073.3], [643.1, 1021.7]],
  [[779.8, 1016.0], [674.6, 967.1], [741.1, 953.6]],
  [[701.0, 916.5], [769.5, 902.5], [802.2, 959.4]],
  [[728.6, 866.1], [793.9, 849.3], [833.9, 907.5]],
  [[752.7, 812.8], [817.5, 795.0], [860.5, 853.3]],
  [[777.5, 765.8], [838.9, 748.4], [887.4, 803.2]],
  [[859.9, 701.2], [909.4, 756.9], [800.7, 720.5]],
  [[874.5, 654.0], [926.4, 708.6], [814.5, 674.0]],
  [[833.4, 630.0], [892.8, 608.5], [945.9, 662.1]],
  [[844.9, 586.7], [903.5, 563.2], [956.4, 616.9]],
  [[860.5, 540.1], [924.6, 516.0], [966.3, 565.1]],
];

const LOWER_PRISMS = [
  [[872.6, -538.4], [976.1, -573.9], [927.5, -516.6]],
  [[975.7, -631.6], [923.6, -575.8], [872.2, -594.6]],
  [[873.8, -653.8], [982.1, -693.5], [926.5, -635.4]],
  [[871.4, -714.9], [980.3, -755.3], [926.3, -694.8]],
  [[928.5, -764.3], [870.3, -784.6], [972.9, -825.2]],
  [[974.3, -891.9], [935.9, -830.6], [866.2, -851.5]],
  [[977.2, -981.8], [935.6, -912.2], [869.6, -928.1]],
  [[934.2, -993.1], [863.1, -1008.5], [985.1, -1071.5]],
];

// The drum is the same above and below the focal plane; each height is the mean of the two halves as drawn.
const DRUM_OUTER = 953.3;
const DRUM_STEP = 932.4;
const DRUM_TOP = 480;
const DRUM_STEPS = [134.5, 199, 257.5, 302.5, 345, 378.5, 415.5, 448.5];
const CENTRE_LENS_OUTER = 945.9;

const GLASS = { color: "#dff3ec", roughness: 0.02, metalness: 0, opacity: 0.16, clearcoat: 1 };
const BRASS = { color: "#d6a34a", roughness: 0.24, metalness: 1 };
const IRON = { color: "#1d2a2c", roughness: 0.42, metalness: 0.4 };
const FLAME = { color: "#ffd9a0", roughness: 0.5, emissive: "#ffb45a" };

const scaled = (points) => points.map(([r, z]) => [r * SCALE, z * SCALE]);
const ringOf = (points) => revolve(scaled(points));
const band = (inner, outer, bottom, top) => ringOf([[inner, bottom], [outer, bottom], [outer, top], [inner, top]]);

// Glass.
function drumPrism(i, side) {
  const near = DRUM_STEPS[i];
  const far = DRUM_STEPS[i + 1] ?? DRUM_TOP;
  const tipAtFar = i + 1 < DRUM_STEPS.length ? DRUM_STEP : 924;
  const outline = [[FOCAL_LENGTH, near], [DRUM_OUTER, near], [tipAtFar, far], [FOCAL_LENGTH, far]];
  return ringOf(side > 0 ? outline : outline.map(([r, z]) => [r, -z]).reverse());
}
const first = DRUM_STEPS[0] * SCALE;
const centreLens = revolve([
  [FOCAL_LENGTH * SCALE, -first], [DRUM_STEP * SCALE, -first], { through: [CENTRE_LENS_OUTER * SCALE, 0] }, [DRUM_STEP * SCALE, first], [FOCAL_LENGTH * SCALE, first],
]);
const drumPrisms = DRUM_STEPS.flatMap((_, i) => [drumPrism(i, 1), drumPrism(i, -1)]);

// Brass: a rib between panels, shaped to the prisms it carries, and a ring where two tiers meet.
const RIB_THICK = 14;
const upright = (outline) => extrude(outline, RIB_THICK * SCALE).at(0, 0, (-RIB_THICK * SCALE) / 2).rotate("x", 90);
const upperRib = upright([
  ...scaled([[848, 505], [972, 505]]),
  { spline: scaled([[974, 575], [950, 680], [896, 815], [812, 972], [724, 1147], [636, 1280]]) },
  ...scaled([[600, 1330], [486, 1330], [486, 1262]]),
  { spline: scaled([[565, 1132], [664, 960], [741, 806], [788, 715], [822, 622]]) },
]);
const drumRib = upright(scaled([[906, -495], [962, -495], [962, 495], [906, 495]]));
const lowerRib = upright(scaled([[856, -1090], [992, -1090], [984, -900], [982, -500], [862, -500]]));
const ribs = around(union(upperRib, drumRib, lowerRib), PANELS).rotate("z", 180 / PANELS);
const rings = [
  band(478, 612, 1326, 1350),
  band(842, 978, 487, 512),
  band(858, 986, -512, -487),
  band(846, 1000, -1112, -1084),
];
const frame = ribs.union(...rings);

const glassUpper = union(...UPPER_PRISMS.map(ringOf)).cut(frame);
const glassDrum = centreLens.union(...drumPrisms).cut(frame);
const glassLower = union(...LOWER_PRISMS.map(ringOf)).cut(frame);

// Under it: the cast ring (6 ft 9 in over, 5 ft 11 in inside), eight S-shaped feet 12 3/4 in high, and the float cover.
const RING_OUTER = 1029;
const RING_INNER = 902;
const RING_TOP = -1112;
const RING_BOTTOM = RING_TOP - 35;
const FEET_BOTTOM = RING_BOTTOM - 324;
const castRing = band(RING_INNER - 30, RING_OUTER, RING_BOTTOM, RING_TOP);
const FOOT_THICK = 46;
const FOOT_WIDTH = 78;
const footCentre = (share) => 850 - 235 * share * share * (3 - 2 * share);
const footSide = (offset) => [0, 0.25, 0.5, 0.75, 1].map((share) => [footCentre(share) + offset, RING_BOTTOM + 4 - 332 * share]);
const footInner = scaled(footSide(-FOOT_WIDTH / 2));
const footOuter = scaled(footSide(FOOT_WIDTH / 2).reverse());
const sideCurve = (points, along) => [points[0], { spline: points.slice(1, -1), start: along, end: along }, points.at(-1)];
const foot = extrude([...sideCurve(footInner, [0, -1]), ...sideCurve(footOuter, [0, 1])], FOOT_THICK * SCALE)
  .at(0, 0, (-FOOT_THICK * SCALE) / 2).rotate("x", 90);
const floatCover = revolve([
  ...scaled([[0, FEET_BOTTOM - 360], [470, FEET_BOTTOM - 360]]),
  { at: [470 * SCALE, (FEET_BOTTOM - 330) * SCALE], round: 0.7 }, { at: [452 * SCALE, (FEET_BOTTOM - 330) * SCALE], round: 0.7 },
  ...scaled([[452, FEET_BOTTOM - 60]]), { at: [500 * SCALE, (FEET_BOTTOM - 26) * SCALE], round: 2 },
  ...scaled([[736, FEET_BOTTOM - 26], [736, FEET_BOTTOM], [0, FEET_BOTTOM]]),
]);

// The lamp at the focal point: a first-order burner has four round wicks.
const burner = revolve(scaled([[0, FEET_BOTTOM], [120, FEET_BOTTOM], [120, FEET_BOTTOM + 40], [46, FEET_BOTTOM + 110], [46, -330], [150, -290], [150, -130], [62, -80], [62, -50], [0, -50]]));
const flame = revolve([[0, -5], [4.6, -4.4], { spline: [[5.4, 1], [2.4, 8]], start: [0.2, 1] }, [0, 13]]);

return {
  glassUpper: glassUpper.material(GLASS),
  glassDrum: glassDrum.material(GLASS),
  glassLower: glassLower.material(GLASS),
  frame: frame.material(BRASS),
  base: castRing.union(around(foot, PANELS), floatCover).material(IRON),
  lamp: burner.material(BRASS),
  flame: flame.material(FLAME),
};
