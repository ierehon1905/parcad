// A printed box for a 60 × 30 mm board, made three ways: the usual one, one
// with no lid, and one narrowed past the room its board needs. Every number a
// variant changes is a parameter; what depends on one is worked out from it.
const p = partParams(
  {
    width: 80,
    lid: true,
    // a wide lid is held by four screws, a narrow one by two
    screws: (q) => (q.width > 70 ? 4 : 2),
  },
  {
    variants: { usual: {}, open: { lid: false }, narrow: { width: 65 } },
    refuse: (q) => q.width < 64 && `the board is 60 wide and the walls 2 a side, so ${q.width} cannot hold it; make width 64 or more`,
  },
);
const WALL = 2;
const DEPTH = 40;
const HEIGHT = 20;
const LID_GAP = 0.2;
const BOARD_ROOM = 1; // free all round, for the board's own tolerance

const tray = box(p.width, DEPTH, HEIGHT).at(0, 0, HEIGHT / 2)
  .cut(box(p.width - 2 * WALL, DEPTH - 2 * WALL, HEIGHT).at(0, 0, HEIGHT / 2 + WALL));
const board = box(60, 30, 1.6).at(0, 0, 6).reference();
const stud = cylinder(3, 2).at(0, 0, WALL + 1);
const screwAt = p.screws === 4 ? grid(2, 2, p.width - 20, 24) : [[-p.width / 2 + 10, 0], [p.width / 2 - 10, 0]];
const lid = screwAt.reduce(
  (plate, [x, y]) => plate.cut(cylinder(1.7, 4).at(x, y, HEIGHT + LID_GAP + 1)),
  box(p.width, DEPTH, 2).at(0, 0, HEIGHT + LID_GAP + 1),
);

return {
  tray,
  stud,
  board,
  ...(p.lid && { lid }),
  checks: [
    { clear: ["board", "tray"], atLeast: BOARD_ROOM, why: "the board must drop in" },
    { sameInEvery: "stud", inPlace: true, why: "the board's hole is where it is" },
    ...(p.lid ? [{ clear: ["lid", "tray"], atLeast: 0.15 }, { holes: { diameter: 3.4, count: p.screws, through: true } }] : []),
  ],
};
