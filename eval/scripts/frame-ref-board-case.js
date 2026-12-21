// Board-case assembly driven by post-boolean kernel frames: open-face shell,
// inner floor via faces().frame(), post-shell rim via .face("+z"), USB rib via
// floor.over(board.anchor("usb")), post-fillet port cut, and mated stepped lid.
const outer = box(60, 40, 16).in(frame(), "bottom").edges({ parallel: "z" }).fillet(4);
const trayShell = outer.shell(2, {
  open: outer.faces({ facing: "+z", at: { z: "max" } }).expect({ count: 1 }),
});
const floor = trayShell.faces({ facing: "+z", at: { z: "min" } }).expect({ count: 1 }).frame();

const pcb = box(40, 24, 1.6).in(frame(), "bottom").edges({ parallel: "z" }).fillet(1);
const usb = box(9, 7, 3.2).in(pcb.face("+z").edge("-y"), "bottom front");
const boardRaw = union(pcb, usb).anchor("usb", usb.face("-y"));
const board = boardRaw.in(floor.at(0, 2, 4), "bottom");

const standoffs = grid(2, 2, 32, 16).map(([x, y]) =>
  cylinder(2, 4).in(floor.at(x, y + 2), "bottom"),
);
const usbRib = box(10, 4, 4).in(floor.over(board.anchor("usb")).at(0, 2), "bottom");
const port = box(11, 5.2, 20)
  .edges({ parallel: "z" })
  .fillet(1)
  .in(board.anchor("usb").at(0, 0, 10))
  .tag("port");
const tray = trayShell.union(...standoffs, usbRib).cut(port);

const lidPlate = box(60, 40, 2).in(frame(), "bottom").edges({ parallel: "z" }).fillet(4);
const lidLip = box(55.4, 35.4, 2).in(frame(0, 0, -2), "bottom").edges({ parallel: "z" }).fillet(1.7);
const lidRaw = union(lidPlate, lidLip);
const lidSeat = lidRaw.faces({ facing: "-z", at: { z: "max" } }).expect({ count: 1 }).frame();
const lid = lidRaw.mate(lidSeat, tray.face("+z"));

return { tray, lid, board: board.bought("dev board") };
