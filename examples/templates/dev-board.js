// A small microcontroller board, 21 × 51 × 1 mm, written as a template: a
// USB-C socket on its front edge (-Y), 2.5 mm right of centre and 1.3 mm proud
// of the edge, a row of header holes down each long edge, the chip, and an M2
// hole 2 mm in from each corner. It names the frames a case or a cable is
// built against, so a part that imports it places by name:
// importPart("templates/dev-board").anchor("usb").
const p = partParams({ length: 51, width: 21, thickness: 1 });

// A mid-mount USB-C receptacle's body, as it sits on the board, its ends round.
const SOCKET_WIDTH = 9;
const SOCKET_DEPTH = 7.5;
const SOCKET_HEIGHT = 3.2;
const SOCKET_END_ROUND = 1.2;
const SOCKET_RIGHT_OF_CENTRE = 2.5;
const SOCKET_PROUD = 1.3;
const HOLE_INSET = 2;
const M2_CLEARANCE = 2.2;
const PIN_PITCH = 2.54; // 0.1 in headers
const PINS_PER_ROW = 18;
const PIN_HOLE = 1.0;
const CORNER_ROUND = 1;

const pcb = box(p.width, p.length, p.thickness).in(frame(), "bottom").edges("|Z").fillet(CORNER_ROUND);
const top = pcb.face("+z");
const underside = pcb.face("-z");
const socketSeat = top.edge("-y").at(SOCKET_RIGHT_OF_CENTRE, -SOCKET_PROUD);
const socket = box(SOCKET_WIDTH, SOCKET_DEPTH, SOCKET_HEIGHT).in(socketSeat, "bottom front").edges("|Y").fillet(SOCKET_END_ROUND);
const chip = box(7, 7, 0.9).in(top.at(0, 4), "bottom");
const button = box(3.5, 4.5, 1.6).in(top.at(-5, -14), "bottom");

const holeX = p.width / 2 - HOLE_INSET;
const holeY = p.length / 2 - HOLE_INSET;
const mountAt = (x, y) => underside.over([x, y, 0]);
const corners = [[-holeX, -holeY], [holeX, -holeY], [-holeX, holeY], [holeX, holeY]];
const mountHoles = corners.map(([x, y]) => cylinder(M2_CLEARANCE / 2, p.thickness + 1).in(mountAt(x, y)));
const pinX = p.width / 2 - PIN_PITCH / 2;
const pinYs = Array.from({ length: PINS_PER_ROW }, (_, i) => (i - (PINS_PER_ROW - 1) / 2) * PIN_PITCH);
const pinHoles = [-pinX, pinX].flatMap((x) => pinYs.map((y) => cylinder(PIN_HOLE / 2, p.thickness + 1).at(x, y, p.thickness / 2)));
const board = union(pcb, socket, chip, button).cut(...mountHoles, ...pinHoles).material({ color: "#1f6b46" });

// Each z points the way the neighbour comes from: out of the socket's mouth
// for a plug, down out of the underside for the standoff under a hole.
board.anchor("usb", socket.face("-y"));
board.anchor("mountFrontLeft", mountAt(-holeX, -holeY));
board.anchor("mountFrontRight", mountAt(holeX, -holeY));
board.anchor("mountBackLeft", mountAt(-holeX, holeY));
board.anchor("mountBackRight", mountAt(holeX, holeY));
return board;
