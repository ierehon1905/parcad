// A cable, three wires and a display on one base: the wires are a group, and the display's housing is a group inside a group.
const base = box(60, 40, 3).at(0, 0, 1.5);
const cable = box(4, 30, 4).at(-20, 0, 5);
const blue = box(1, 30, 2).at(-16, 0, 4);
const red = box(2, 30, 2).at(-14, 0, 4);
const black = box(2, 30, 2).at(-10, 0, 4);
const ring = box(20, 20, 3).at(15, 0, 4.5);
const clip = box(2, 4, 3).at(27, 0, 4.5);
const glass = box(18, 18, 1).at(15, 0, 6.5);
return {
  base,
  cable,
  wires: { blue, red, black },
  display: { glass, housing: { ring, clip } },
  checks: [
    { clear: ["cable", "wires"], atLeast: 2 },
    { clear: ["wires", "display"], atLeast: 10 },
    { touching: ["ring", "glass"] },
  ],
};
