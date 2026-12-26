// 1960s pocket radio case. Drawn face-up (+Z), then stood upright facing -Y.
const W = 76, H = 128, D = 32;      // body
const R = 18, SOFT = 9;             // corner radius, edge rounding
const WALL = 2.6, F = D / 2;        // F: the front face
const DIAL_Y = 26, DIAL_R = 22;
const GRILLE_Y = -26, HOLES = 132, HOLE_D = 2.2, SPREAD = 23.7;

const CREAM = { color: "#f3e6c6", roughness: 0.35, clearcoat: 0.5 };
const ORANGE = { color: "#f26a1b", roughness: 0.3, clearcoat: 0.6 };
const BRASS = { color: "#c9a45c", metalness: 0.9, roughness: 0.3 };
const BROWN = { color: "#3a2a20", roughness: 0.95 };

const stand = (s) => s.rotate("x", 90).at(0, 0, H / 2);

// --- body: two halves meeting at mid-depth, with a lap joint
const outline = [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([x, y]) => ({ at: [x * W / 2, y * H / 2], round: R }));
const outer = extrude(outline, D).fillet(SOFT, ">Z").fillet(SOFT, "<Z");
const inner = extrude(inset(outline, WALL), D - 2 * WALL)
  .fillet(SOFT - WALL, ">Z").fillet(SOFT - WALL, "<Z");
const half = (side) => outer.intersect(box(W + 10, H + 10, D).at(0, 0, side * D / 2)).cut(inner);

const rebate = extrude(inset(outline, 1.35), 5.4);
const tongue = extrude(inset(outline, 1.5), 4.5).at(0, 0, 0.25)
  .cut(extrude(inset(outline, WALL), 10));

// --- grille: hole k sits at the golden angle times k, radius growing as sqrt(k)
const GOLDEN = 180 * (3 - Math.sqrt(5));
const spiral = Array.from({ length: HOLES }, (_, k) => {
  const r = SPREAD * Math.sqrt((k + 0.5) / (HOLES - 0.5));
  const a = (k * GOLDEN * Math.PI) / 180;
  return [r * Math.cos(a), GRILLE_Y + r * Math.sin(a)];
});
const holes = spiral.map(([x, y]) => cylinder(HOLE_D / 2, 10).at(x, y, F - 2));
const dish = cylinder(27.8, 4).at(0, GRILLE_Y, F - 0.8 + 2);

const mark = extrude([[0, DIAL_Y + DIAL_R + 1.2], [2.3, DIAL_Y + DIAL_R + 5.6], [-2.3, DIAL_Y + DIAL_R + 5.6]], 1)
  .at(0, 0, F - 0.2);               // 0.7 deep in the face, 0.3 proud

const front = stand(half(1)
  .cut(rebate)
  .cut(dish)
  .cut(...holes)
  .cut(cylinder(5.5, 12).at(0, DIAL_Y, F - 2))
  .cut(mark)).material(CREAM).printedUp("+y");
const back = stand(half(-1).union(tongue)).material(CREAM).printedUp("-y");
const pointer = stand(mark).material(BROWN).printedUp("+y");

const trim = stand(revolve([
  [26, F - 0.8], [27.7, F - 0.8], { at: [27.7, F + 1], round: 0.7 }, { at: [26, F + 1], round: 0.7 },
]).at(0, GRILLE_Y, 0)).material(BRASS);
const cloth = stand(cylinder(26, 1).at(0, GRILLE_Y, F - WALL - 0.5)).material(BROWN).bought("speaker cloth disc, 52 mm");

// --- dial: AM band in tens of kHz; turning it brings each number to the pointer
const TOP = F + 6;
const BAND = [["55", 0], ["60", 40], ["70", 85], ["80", 130], ["100", 180], ["130", 230], ["160", 280]];
const TRAVEL = 280;
const figures = (h, z) => BAND.map(([s, a]) => text(s, 4.4, h).at(0, 15.4, z).rotate("z", -a));
const flute = cylinder(0.9, 12).at(DIAL_R + 0.3, 0, F + 3);
const knob = revolve([[0, F + 0.6], [DIAL_R, F + 0.6], { at: [DIAL_R, TOP], round: 1.8 }, [0, TOP]])
  .union(cylinder(5, 8).at(0, 0, F - 3))
  .cut(cylinder(3.05, 12).at(0, 0, F - 5))          // push-fit on a 6 mm tuner shaft
  .cut(cylinder(7.1, 4).at(0, 0, TOP - 1 + 2))
  .cut(...polar(48, 1).map((_, i) => flute.rotate("z", i * 7.5)))
  .cut(...figures(1.2, TOP));
const onDial = (s) => stand(s.at(0, DIAL_Y, 0));
const dial = onDial(knob).material(ORANGE).printedUp("+y");
const numbers = onDial(union(...figures(0.8, TOP - 0.2))).material(CREAM).printedUp("+y");
const cap = onDial(revolve([[0, TOP - 1], [7, TOP - 1], [7, TOP + 0.3], { through: [3.6, TOP + 1.05] }, [0, TOP + 1.3]]))
  .material(BRASS);

const turn = { about: "-y", at: [0, 0, H / 2 + DIAL_Y] };
return {
  bodies: {
    face: printedTogether({ front, pointer }), back, trim, cloth,
    tuner: printedTogether({ dial, numbers }), cap,
  },
  mechanism: {
    "Tuning dial": {
      drive: [0, TRAVEL],
      dial: { turns: { ...turn, degrees: [0, TRAVEL] } },
      numbers: { on: "dial" },
      cap: { on: "dial" },
    },
  },
  checks: [
    { size: { is: [W, D + 7.3, H] } },
    { holes: { diameter: HOLE_D, count: HOLES, through: true, axis: "y" } },
    { turns: { body: "dial", ...turn, degrees: [0, TRAVEL] }, clearOf: ["front", "pointer", "trim", "back", "cloth"], atLeast: 0.4 },
    { touching: ["front", "back"] },
  ],
};
