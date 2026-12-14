// An enclosure for the 60 mm dev board in templates/dev-board: a rounded tray
// with the board on four standoffs and its USB-C port cut where the board
// names its mouth, and a lid whose lip drops into a rebate round the rim. The
// standoffs and the port stand on frames the board names and the lid on one
// both halves name, so a longer board or a moved socket takes them along.
const BOARD_UNDERSIDE_Z = 6;
const board = importPart("templates/dev-board", { length: 60 }).rotate("z", 90).at(0, 0, BOARD_UNDERSIDE_Z);

const LENGTH = 74;
const WIDTH = 34;
const HEIGHT = 16;
const WALL = 2;
const CORNER = 5;
const EDGE_ROUND = 1;
const REBATE_WIDTH = 1; // the lid's lip drops into a step 1 mm into the wall...
const REBATE_DEPTH = 2; // ...and 2 mm down from the rim
const LID_THICKNESS = 2;
const LIP_CLEARANCE = 0.2;
const STANDOFF_RADIUS = 2.5;
const PILOT_RADIUS = 0.8; // M2 self-tapping
const PORT_WIDTH = 11; // a USB-C plug's overmould, with room
const PORT_HEIGHT = 6.5;
const PORT_ROUND = 2;

/** A box standing on `seat` with its upright corners rounded `r`. */
const rounded = (x, y, z, r, seat = frame()) => box(x, y, z).in(seat, "bottom").edges("|Z").fillet(r);

const shellOutside = rounded(LENGTH, WIDTH, HEIGHT, CORNER).edges("<Z").fillet(EDGE_ROUND);
const cavity = rounded(LENGTH - 2 * WALL, WIDTH - 2 * WALL, HEIGHT, CORNER - WALL, frame(0, 0, WALL));
const rebateInset = WALL - REBATE_WIDTH;
const rebate = rounded(LENGTH - 2 * rebateInset, WIDTH - 2 * rebateInset, HEIGHT, CORNER - rebateInset, frame(0, 0, HEIGHT - REBATE_DEPTH));

const mounts = ["mountFrontLeft", "mountFrontRight", "mountBackLeft", "mountBackRight"].map((name) => board.anchor(name));
// Down from the board's underside into the floor, 0.5 mm past its top face.
const standoffs = mounts.map((mount) => cylinder(STANDOFF_RADIUS, BOARD_UNDERSIDE_Z - WALL + 0.5).in(mount, "bottom"));
const pilots = mounts.map((mount) => cylinder(PILOT_RADIUS, 8).in(mount));
// Out from the socket's mouth, centred on it, and long enough to pass the wall it faces.
const port = box(PORT_WIDTH, PORT_HEIGHT, 14).edges("|Z").fillet(PORT_ROUND).in(board.anchor("usb").at(0, 0, 7)).tag("port");

const shell = shellOutside.cut(cavity, rebate);
const tray = union(shell, ...standoffs).cut(port, ...pilots);
// The rim at the front, z up out of it, the way the lid comes down.
tray.anchor("rim", frame(0, -(WIDTH / 2 - rebateInset / 2), HEIGHT));

const lipInset = rebateInset + LIP_CLEARANCE;
const plate = rounded(LENGTH, WIDTH, LID_THICKNESS, CORNER).edges(">Z").fillet(EDGE_ROUND);
const lip = rounded(LENGTH - 2 * lipInset, WIDTH - 2 * lipInset, REBATE_DEPTH - LIP_CLEARANCE, CORNER - lipInset, frame(0, 0, -(REBATE_DEPTH - LIP_CLEARANCE)));
const lid = union(plate, lip);
// The same place on the lid's underside, z down out of it, the way the tray comes up.
lid.anchor("rim", frame(0, -(WIDTH / 2 - rebateInset / 2), 0).flip());

// Printed plate down, the lip up.
return { tray, lid: lid.mate(tray, "rim").printedUp("-z"), board: board.bought("dev board") };
