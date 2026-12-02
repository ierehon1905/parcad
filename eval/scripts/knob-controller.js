// A knob controller in 24 bodies: a rounded case, its top plate, a board
// with eight encoders under eight knobs, a display behind a diffuser, a
// battery, a USB socket and a button. 276 body pairs, 24 of them inside the
// case's box, which is what made a hosted server stop at its 60 s kernel cap
// while it measured them; built here to hold every pair to the same numbers
// whether it is measured in one request or carried over several.
//
// Case: 160 x 80 x 30 outside, 2 mm walls and floor, upright edges rounded
// r = 6, open at the top. The plate sits 0.2 mm above the rim and carries a
// 6.4 mm hole over each encoder shaft and a 52 x 22 window. Each knob is a
// 20 mm cylinder 14 tall, 24 flutes of 2 mm round its rim, with a 3.1 mm
// bore 10 deep, so the 3 mm shaft runs 0.1 mm clear of its bore wall. Knob 1
// rests on the plate; the others stand 0.5 mm above it. Where knob 1 meets
// the plate is a ring with 24 scallops out of its rim, an area only the kernel
// measures.
const caseL = 160;
const caseW = 80;
const caseH = 30;
const wall = 2;
const plateT = 3;
const plateZ = caseH + 0.2 + plateT / 2;
const pcbT = 1.6;
const pcbZ = 12;
const knobR = 10;
const knobH = 14;
const knobZ = caseH + 0.2 + plateT + 0.5 + knobH / 2;
const shaftR = 3;
const pitch = 34;
const rows = [-18, 18];
const columns = [-1.5, -0.5, 0.5, 1.5].map((k) => k * pitch);

const outer = box(caseL, caseW, caseH).at(0, 0, caseH / 2).edges("|Z").expect({ count: 4 }).fillet(6);
const pocket = box(caseL - 2 * wall, caseW - 2 * wall, caseH).at(0, 0, wall + caseH / 2);
const housing = outer.cut(pocket).tag("housing");

const centres = rows.flatMap((y) => columns.map((x) => [x, y]));
let plate = box(caseL, caseW, plateT).at(0, 0, plateZ).edges("|Z").expect({ count: 4 }).fillet(6);
for (const [x, y] of centres) {
  plate = plate.cut(cylinder(shaftR + 0.2, plateT + 2).at(x, y, plateZ));
}
plate = plate.cut(box(52, 22, plateT + 2).at(0, 0, plateZ)).tag("plate");

const pcb = box(caseL - 10, caseW - 10, pcbT).at(0, 0, pcbZ).tag("pcb");
const display = box(50, 20, 3).at(0, 0, pcbZ + pcbT / 2 + 1.5).tag("display");
const diffuser = box(52, 22, 1).at(0, 0, caseH - 0.5).tag("diffuser");
const battery = box(60, 30, 8).at(0, 0, wall + 4).tag("battery");
const usb = box(9, 7, 3.2).at(caseL / 2 - wall - 4.5, 0, pcbZ + pcbT / 2 + 1.6).tag("usb");
const button = cylinder(4, 6).at(-caseL / 2 + 12, 0, pcbZ + pcbT / 2 + 3).tag("button");

const boardTop = pcbZ + pcbT / 2;
const shaftTop = knobZ + 2;
const bodies = { housing, plate, pcb, display, diffuser, battery, usb, button };
centres.forEach(([x, y], i) => {
  const body = box(12, 12, 7).at(x, y, boardTop + 3.5);
  const shaft = cylinder(shaftR, shaftTop - boardTop).at(x, y, (boardTop + shaftTop) / 2);
  bodies[`encoder${i + 1}`] = body.union(shaft).tag(`encoder${i + 1}`);
  const knob = cylinder(knobR, knobH).edges(">Z").expect({ count: 1 }).fillet(2);
  const flutes = around(cylinder(1, knobH * 1.2).at(knobR, 0), 24);
  const bore = cylinder(shaftR + 0.1, 10).at(0, 0, -knobH / 2 + 5 - 0.01);
  const seated = i === 0 ? 0.5 : 0;
  bodies[`knob${i + 1}`] = knob.cut(flutes, bore).at(x, y, knobZ - seated).tag(`knob${i + 1}`);
});

return bodies;
