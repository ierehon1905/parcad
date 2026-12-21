// Walls too thin to print that stand near another colour and are not carried by it, eight of them, each on a plate of its own.
const plateAt = (x, y) => box(24, 14, 3).at(x, y, 1.5);
const at = (shape, x, y) => shape.at(x, y, 0);

// A 0.1 mm fin standing on its plate: the plate is under it, and air is on both its sides.
const fin = at(box(20, 0.1, 10).at(0, 0, 8), 0, 0);

// Two lips of 0.15 mm back to back: together 0.3 mm, and neither has room for a line.
const lipA = at(box(20, 4, 4).at(0, 2, 5).union(box(20, 0.15, 10).at(0, 0.075, 8)), 30, 0);
const lipB = at(box(20, 4, 4).at(0, -2, 5).union(box(20, 0.15, 10).at(0, -0.075, 8)), 30, 0);

// A 0.1 mm fin 0.1 mm off a thick wall: a gap is between the two.
const wall = at(box(20, 4, 10).at(0, -2.1, 8), 60, 0);
const finOff = at(box(20, 0.1, 10).at(0, 0.05, 8).union(box(20, 4, 2).at(0, 2.1, 4)), 60, 0);

// A 0.1 mm fin 10 mm high whose neighbour is 2 mm high: carried at its foot, bare above.
const low = at(box(20, 4, 2).at(0, -2, 4), 90, 0);
const finOver = at(box(20, 0.1, 10).at(0, 0.05, 8).union(box(20, 4, 2).at(0, 2.1, 4)), 90, 0);

// A colour 0.15 mm thick all over on a solid block: the block is whole, and this colour would not be printed at all.
const block = at(box(20, 8, 10).at(0, 0, 8), 120, 0);
const skin = at(box(20, 0.15, 10).at(0, 4.075, 8), 120, 0);

const plate = plateAt(0, 0);
const plates = { plate, plateLips: plateAt(30, 0), plateGap: plateAt(60, 0), plateLow: plateAt(90, 0), plateSkin: plateAt(120, 0) };

// A 0.1 mm bridge between two blocks of one colour, with another colour at the end of it.
const blobs = box(8, 8, 3).at(140, 0, 1.5).union(box(8, 8, 3).at(156, 0, 1.5), box(8, 0.1, 3).at(148, 0, 1.5));
const other = box(8, 4, 3).at(140, 6, 1.5);

// A 0.1 mm web across a hole in its plate.
const holed = box(20, 20, 3).cut(cylinder(8, 10)).at(176, 0, 1.5);
const web = cylinder(8, 0.1).union(cylinder(8, 3).cut(cylinder(6, 10))).at(176, 0, 1.5);

// A cup with walls of 0.1 mm round a core that fills it, printed apart: two objects, and the cup is one of them.
const cup = box(20, 20, 10).cut(box(19.8, 19.8, 10).at(0, 0, 1)).at(202, 0, 5);
const core = box(19.8, 19.8, 8).at(202, 0, 5);

return {
  art: printedTogether({ ...plates, fin, lipA, lipB, wall, finOff, low, finOver, block, skin, blobs, other, holed, web }),
  cup,
  core,
};
