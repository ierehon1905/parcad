// Wall plate for a sensor board: a pocket for the board, a slot for its
// cable, and two screws into the wall.
const PLATE_LENGTH = 80;
const PLATE_WIDTH = 40;
const PLATE_THICKNESS = 8;

const POCKET_LENGTH = 52.4;
const POCKET_WIDTH = 26.4;
const POCKET_DEPTH = 4;

const CABLE_WIDTH = 7;
const CABLE_DEPTH = 5;

const SCREW_HOLE = 3.4;
const SCREW_FROM_END = 7;

const plate = box(PLATE_LENGTH, PLATE_WIDTH, PLATE_THICKNESS);

const pocket = box(POCKET_LENGTH, POCKET_WIDTH, POCKET_DEPTH)
  .at(0, 0, PLATE_THICKNESS / 2 - POCKET_DEPTH / 2);

const cableSlot = box(CABLE_WIDTH, PLATE_WIDTH, CABLE_DEPTH)
  .at(0, PLATE_WIDTH / 2, PLATE_THICKNESS / 2 - CABLE_DEPTH / 2);

const screwX = PLATE_LENGTH / 2 - SCREW_FROM_END;
const screw = cylinder(SCREW_HOLE / 2, PLATE_THICKNESS + 2);

return plate
  .cut(pocket)
  .cut(cableSlot)
  .cut(screw.at(screwX, 0, 0))
  .cut(screw.at(-screwX, 0, 0));
