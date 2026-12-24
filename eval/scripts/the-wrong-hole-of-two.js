// What hides a hole of the wrong shape from a measure of the gap round a body.

// A clevis with one lug bored for the pin and one bored 1.5 mm wider all round.
const PIN_R = 2.5;
const lug = (boreR, thick, z) => box(20, 20, thick).cut(cylinder(boreR, 40)).at(0, 0, z);
const web = box(4, 20, 20).at(-11, 0, 6);
const clevis = union(lug(PIN_R + 0.1, 8, 0), lug(PIN_R + 1.5, 6, 13), web);
const pin = cylinder(PIN_R, 30).at(0, 0, 6);

// A bushing fills the hub's bore, and the shaft is 1 mm from the hub all the same.
const SHAFT_R = 5;
const hub = cylinder(12, 12).cut(cylinder(SHAFT_R + 1, 20));
const bush = cylinder(SHAFT_R + 1, 12).cut(cylinder(SHAFT_R + 0.1, 20));
const shaft = cylinder(SHAFT_R, 30);

// A lid fits by its lip, 0.2 mm off the walls, and its four posts reach further down.
const base = box(60, 40, 30).cut(box(56, 36, 28).at(0, 0, 2));
const lip = box(55.6, 35.6, 3).cut(box(52, 32, 10)).at(0, 0, 13.5);
const posts = repeat(cylinder(3, 20).at(0, 0, 5), grid(2, 2, 40, 20));
const lid = union(box(60, 40, 2).at(0, 0, 16), lip, posts);

// A tube in a groove round a boss: the block is both in its bore, 1 mm off, and round it.
const TUBE_R = 6.5;
const groove = cylinder(TUBE_R + 0.2, 12).cut(cylinder(TUBE_R - 2.5, 12)).at(0, 0, 4);
const block = box(80, 40, 20).cut(groove);
const tube = cylinder(TUBE_R, 30).cut(cylinder(TUBE_R - 1.5, 40)).at(0, 0, 14);

const beside = (shape) => shape.at(40, 0, 0);
const behind = (shape) => shape.at(0, 60, 0);
const before = (shape) => shape.at(0, -60, 0);
return {
  clevis,
  pin,
  hub: beside(hub),
  bush: beside(bush),
  shaft: beside(shaft),
  base: behind(base),
  lid: behind(lid),
  block: before(block),
  tube: before(tube),
  checks: [
    { clear: ["clevis", "pin"], atLeast: 0.05, atMost: 0.2 },
    { clear: ["hub", "shaft"], atLeast: 0.05, atMost: 0.2 },
    { touching: ["base", "lid"], atMost: 0.2 },
    { clear: ["tube", "block"], atLeast: 0.1, atMost: 0.2 },
  ],
};
