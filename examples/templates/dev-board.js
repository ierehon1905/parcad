// A small microcontroller board, 21 × 51 × 1 mm, written as a template: a
// USB-C socket on its front edge (-Y), 2.5 mm right of centre and 1.3 mm proud
// of the edge, and an M2 hole 2 mm in from each corner. It names the frames a
// case or a cable is built against, so a part that imports it places by name:
// importPart("templates/dev-board").anchor("usb").
const p = partParams({ length: 51, width: 21, thickness: 1 });

// A mid-mount USB-C receptacle's body, as it sits on the board.
const SOCKET_WIDTH = 9;
const SOCKET_DEPTH = 7.5;
const SOCKET_HEIGHT = 3.2;
const SOCKET_RIGHT_OF_CENTRE = 2.5;
const SOCKET_PROUD = 1.3;
const HOLE_INSET = 2;
const M2_CLEARANCE = 2.2;

const pcb = box(p.width, p.length, p.thickness).in(frame(), "bottom");
const top = pcb.face("+z");
const underside = pcb.face("-z");
const socketSeat = top.edge("-y").at(SOCKET_RIGHT_OF_CENTRE, -SOCKET_PROUD);
const socket = box(SOCKET_WIDTH, SOCKET_DEPTH, SOCKET_HEIGHT).in(socketSeat, "bottom front");

const holeX = p.width / 2 - HOLE_INSET;
const holeY = p.length / 2 - HOLE_INSET;
const mountAt = (x, y) => underside.over([x, y, 0]);
const corners = [[-holeX, -holeY], [holeX, -holeY], [-holeX, holeY], [holeX, holeY]];
const holes = corners.map(([x, y]) => cylinder(M2_CLEARANCE / 2, p.thickness + 1).in(mountAt(x, y)));
const board = union(pcb, socket).cut(...holes);

// Each z points the way the neighbour comes from: out of the socket's mouth
// for a plug, down out of the underside for the standoff under a hole.
board.anchor("usb", socket.face("-y"));
board.anchor("mountFrontLeft", mountAt(-holeX, -holeY));
board.anchor("mountFrontRight", mountAt(holeX, -holeY));
board.anchor("mountBackLeft", mountAt(-holeX, holeY));
board.anchor("mountBackRight", mountAt(holeX, holeY));
return board;
