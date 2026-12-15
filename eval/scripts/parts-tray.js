// A tray for screws and small parts with a screwed-down lid, made in four
// forms: the usual one, a wide one, one on sturdier screws, and one for
// outdoors with a cord in its lid.
const { width: WIDTH, screw: SCREW, seal: SEAL } = partParams(
  { width: 80, screw: "M2", seal: false },
  {
    variants: {
      usual: {},
      wide: { width: 110 },
      sturdy: { screw: "M3" },
      outdoor: { screw: "M2", seal: true },
    },
  },
);

const DEPTH = 50;
const HEIGHT = 24;
const WALL = 3;
const LID_T = 3.4;
const LID_GAP = 0.2;
// countersunk screws go down through the lid into the tray's end walls
const HEAD = SCREW === "M3" ? { d: 6.3, deep: 1.9, shank: 3.4 } : { d: 4.4, deep: 1.3, shank: 2.4 };
const SCREW_X = WIDTH / 2 - 8;
const screwAt = grid(2, 2, 2 * SCREW_X, DEPTH - 16);
// a cord in the lid's underside keeps rain out
const CORD = 1.6;
// two shallow dimples to lift the lid by
const GRIP_X = WIDTH / 4;

const lidZ = HEIGHT + LID_GAP + LID_T / 2;
const lidTop = lidZ + LID_T / 2;
let lid = box(WIDTH, DEPTH, LID_T).at(0, 0, lidZ).edges("|Z").fillet(5);
for (const [x, y] of screwAt) {
  lid = lid.cut(
    cylinder(HEAD.shank / 2, LID_T + 2).at(x, y, lidZ).tag("shanks"),
    cylinder(HEAD.d / 2, 2 * HEAD.deep).at(x, y, lidTop).tag("heads"),
  );
}
for (const x of [-GRIP_X, GRIP_X]) lid = lid.cut(cylinder(4, 1.2).at(x, 0, lidTop).tag("grips"));
if (SEAL) {
  const cord = box(WIDTH - 26, DEPTH - 26, 2 * CORD).cut(box(WIDTH - 30, DEPTH - 30, 2 * CORD + 2));
  lid = lid.cut(cord.at(0, 0, HEIGHT + LID_GAP).tag("cord"));
}
let tray = box(WIDTH, DEPTH, HEIGHT).at(0, 0, HEIGHT / 2).edges("|Z").fillet(5)
  .cut(box(WIDTH - 26, DEPTH - 26, HEIGHT).at(0, 0, HEIGHT / 2 + WALL).tag("well"));
for (const [x, y] of screwAt) tray = tray.cut(cylinder(HEAD.shank / 2 - 0.4, 24).at(x, y, HEIGHT).tag("pilots"));

return { tray: tray, lid: lid, checks: [{ wall: { min: 1 } }, { clear: ["lid", "tray"], atLeast: 0.15 }] };
