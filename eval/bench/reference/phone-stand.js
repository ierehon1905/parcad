// A dock: the phone drops into an angled pocket, with the front open for the cable.
const LEAN = 20;
const PW = 76;
const PT = 8.5;
const PL = 160;
const FIT = 0.2;
const RISE = [0, -Math.sin((LEAN * Math.PI) / 180), Math.cos((LEAN * Math.PI) / 180)];
const SEAT = [0, 20, 7.5];                       // where the phone's bottom face sits
const C = SEAT.map((v, i) => v + (PL / 2) * RISE[i]);
const slotAt = C.map((v, i) => v + 50 * RISE[i]);
const phone = box(PW, PT, PL).rotate("x", LEAN).at(C[0], C[1], C[2]).reference();
const slot = box(PW + 2 * FIT, PT + 2 * FIT, PL + 100).rotate("x", LEAN)
  .at(slotAt[0], slotAt[1], slotAt[2]);
const stand = box(100, 80, 60).at(0, -5, 30)
  .cut(slot)
  .cut(box(30, 40, 14).at(0, 25, 7));            // the cable comes in here
return { stand, phone };
