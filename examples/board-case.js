// An open-top case for the 60 mm dev board in templates/dev-board, its USB
// socket facing +X. The standoffs, their pilot holes and the plug's opening
// are each placed on a frame the board names, so a longer board or a socket
// moved along its edge moves them with it; nothing here repeats a dimension
// of the board's.
const BOARD_UNDERSIDE_Z = 6;
const board = importPart("templates/dev-board", { length: 60 }).rotate("z", 90).at(0, 0, BOARD_UNDERSIDE_Z);

const LENGTH = 72;
const WIDTH = 32;
const HEIGHT = 18;
const WALL = 2;
const STANDOFF_RADIUS = 2.5;
const PILOT_RADIUS = 0.8; // M2 self-tapping
const PORT_WIDTH = 11; // a USB-C plug's overmould, with room
const PORT_HEIGHT = 6;

const outside = box(LENGTH, WIDTH, HEIGHT).in(frame(), "bottom");
const inside = box(LENGTH - 2 * WALL, WIDTH - 2 * WALL, HEIGHT).in(frame(0, 0, WALL), "bottom");
const tray = outside.cut(inside);

const mounts = ["mountFrontLeft", "mountFrontRight", "mountBackLeft", "mountBackRight"].map((name) => board.anchor(name));
// Down from the board's underside into the floor, 0.5 mm past its top face.
const standoffHeight = BOARD_UNDERSIDE_Z - WALL + 0.5;
const standoffs = mounts.map((mount) => cylinder(STANDOFF_RADIUS, standoffHeight).in(mount, "bottom"));
const pilots = mounts.map((mount) => cylinder(PILOT_RADIUS, 8).in(mount));
// From the socket's mouth outward, centred on it, and long enough to pass the wall it faces.
const port = box(PORT_WIDTH, PORT_HEIGHT, 10).in(board.anchor("usb"), "bottom").tag("port");

const enclosure = union(tray, ...standoffs).cut(port, ...pilots);
return { enclosure, board: board.bought("dev board") };
