// mate: a plug onto a board's named mouth with the board turned and tilted,
// and a lid onto a box by two faces.
const pcb = box(21, 51, 1).in(frame(), "bottom");
const socket = box(9, 7.5, 3.2).in(pcb.face("+z").edge("-y"), "bottom front");
const board = union(pcb, socket).anchor("usb", socket.face("-y")).rotate("x", 20).rotate("z", 30).at(10, 5, 12);

// A plug standing on its tip, the tip's z out of the plug, the way the socket comes from.
const plug = box(8.4, 2.6, 20).in(frame(), "bottom").tag("plug");
plug.anchor("tip", plug.face("-z"));

const base = box(40, 30, 20).at(0, 60, 10);
const lid = box(40, 30, 3).at(100, 0, 0).tag("lid");

return {
  board,
  plug: plug.mate(plug.anchor("tip"), board.anchor("usb")),
  base,
  lid: lid.mate(lid.face("-z"), base.face("+z")),
};
