// Six compartments in a 300 x 220 x 60 mm drawer, 0.5 mm clearance all round.
const T = 2;
const X = 299;
const Y = 219;
const H = 50;
const FLOOR = 2;
const cellX = (X - 4 * T) / 3;
const cellY = (Y - 3 * T) / 2;
let tray = box(X, Y, H).at(0, 0, H / 2);
for (const cx of [-(cellX + T), 0, cellX + T]) {
  for (const cy of [-(cellY + T) / 2, (cellY + T) / 2]) {
    tray = tray.cut(box(cellX, cellY, H).at(cx, cy, FLOOR + H / 2));
  }
}
return tray;
