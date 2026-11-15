// A desk stand. The phone leans back 20° on an angled rest, its bottom edge
// caught by a lip — and it is held 20 mm up on a plinth with a channel cut
// right through it, so the charging plug has somewhere to go.
const LEAN = 20;
const PW = 76;
const PT = 8.5;
const PL = 160;
const FIT = 0.2;
const BASE_T = 5;
const SEAT_Z = 20;                                    // the phone's bottom edge, clear of the desk
const rad = (LEAN * Math.PI) / 180;
const UP = [0, -Math.sin(rad), Math.cos(rad)];        // along the phone, bottom to top
const OUT = [0, Math.cos(rad), Math.sin(rad)];        // out of its front face
const SEAT = [0, 20, SEAT_Z + (PT / 2) * Math.sin(rad)];
const C = SEAT.map((v, i) => v + (PL / 2) * UP[i]);
const along = (from, d, by) => from.map((v, i) => v + by * d[i]);

const base = box(110, 100, BASE_T).at(0, -8, BASE_T / 2).fillet("|Z", 12);
const plinth = box(96, 54, SEAT_Z).at(0, 8, SEAT_Z / 2).fillet("|Z", 10);

const restAt = along([0, SEAT[1] - (PT / 2) * OUT[1], SEAT[2] - (PT / 2) * OUT[2]], UP, 55);
const rest = box(PW - 10, 6, 125).rotate("x", LEAN)
  .at(0, restAt[1] - (FIT + 3) * OUT[1], restAt[2] - (FIT + 3) * OUT[2]);

const lipAt = along([0, SEAT[1] + (PT / 2) * OUT[1], SEAT[2] + (PT / 2) * OUT[2]], UP, 5);
const lip = box(PW - 6, 3, 26).rotate("x", LEAN)
  .at(0, lipAt[1] + (FIT + 1.5) * OUT[1], lipAt[2] + (FIT + 1.5) * OUT[2]);

// The channel the plug lives in: through the lip, through the plinth, out of
// the front, and down to the desk.
const channel = box(32, 70, SEAT_Z + 30).at(0, 22, (SEAT_Z + 30) / 2 - 1);
const belowTheBed = box(400, 400, 200).at(0, 0, -100);
const stand = base.union(plinth, rest, lip).cut(channel, belowTheBed);
const phone = box(PW, PT, PL).rotate("x", LEAN).at(C[0], C[1], C[2]).reference();
return { stand, phone };
