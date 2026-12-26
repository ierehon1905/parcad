// Two shutters slide toward each other over one opening, the left carrying its
// knob. Each is a movement of its own, checked with the other where it is
// drawn: 8 mm of travel leaves 2 mm of the 10 mm between them, where both
// moved at once would overlap by 6.
const TRAVEL = 8;
const GAP = 10;
const WIDTH = 30;
const OVER_BASE = 4;
const base = box(110, 40, 4).at(0, 0, 2);
const shutter = (side) => box(WIDTH, 30, 4).at((side * (GAP + WIDTH)) / 2, 0, 4 + OVER_BASE + 2);
const knob = cylinder(5, 8).at(-30, 0, 4 + OVER_BASE + 4 + 4);
return {
  base,
  left: shutter(-1),
  knob,
  right: shutter(1),
  mechanism: {
    "left shutter": {
      drive: [0, TRAVEL],
      left: { slides: { along: "x", mm: [0, TRAVEL] } },
      knob: { on: "left" },
    },
    "right shutter": { right: { slides: { along: "-x", mm: [0, TRAVEL] } } },
  },
  checks: [
    { moves: "all", atLeast: 1.9 },
    { moves: ["right"], atLeast: 2.5 },
  ],
};
