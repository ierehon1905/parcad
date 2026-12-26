// Phase 4A: composable multi-body groups placed on a tilted frame via combined
// bounds (.in(tiltedFrame, "bottom")) and mated via a group anchor (.mate()),
// staying unfused with distinct materials, marks, and group-aware checks.
const basePlate = box(80, 50, 4).at(0, 0, 2).tag("base");
const rearWall = box(4, 50, 20).at(38, 0, 10).tag("wall");
const tray = union(basePlate, rearWall)
  .material({ color: "#8a9099" })
  .anchor("port", frame(36, 0, 12).facing("-x"));

// Sub-assembly 1: PCB + USB connector placed on a 15 deg tilted frame ("bottom"
// aligns the combined bounds of both solids onto the tilted plane).
const pcb = box(36, 20, 2).material({ color: "#1d6f42" }).bought("MCU PCB");
const usb = box(8, 8, 4).at(14, 0, 3).material({ color: "#b8bec8" }).bought("USB-C");
const board = group({ pcb, usb })
  .anchor("usb", usb.face("+x"))
  .in(frame(-12, 0, 10).tilt(15, "+y"), "bottom");

// Sub-assembly 2: sensor carrier + chip mated onto tray's rear wall port anchor.
const carrier = box(10, 14, 2).material({ color: "#2b5b84" }).bought("Sensor carrier");
const chip = box(4, 4, 2).at(-3, 0, 2).material({ color: "#222222" }).bought("IMU IC");
const sensorUnit = group({ carrier, chip }).anchor("mount", carrier.face("+x"));
const sensor = sensorUnit.mate(sensorUnit.anchor("mount"), tray.anchor("port"));

return {
  tray,
  board,
  sensor,
  checks: [
    { clear: ["tray", "board"], atLeast: 3.0 },
    { touching: ["tray", "carrier"] },
    { touching: ["pcb", "usb"] },
    { touching: ["carrier", "chip"] },
  ],
};
