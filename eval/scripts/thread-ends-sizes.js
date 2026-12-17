// Rods of three sizes standing on an end, each end chamfered, and the cutter
// that failed first: a left-handed hole of whole turns, opened at both faces.
// Volumes by the integral in thread-ends:
//   M4 × 0.7, L 5.6:    47.4963 − 2 × 0.3356  = 46.8252 mm³
//   M12 × 1.75, L 14:   1225.8150 − 2 × 6.7259 = 1212.3632 mm³
//   M40 × 3, L 9:       10042.8241 − 2 × 70.2547 = 9902.3147 mm³
//   the nut:            1920 − 345.2522 − 2 × 3.3190 = 1568.1098 mm³
// With no end left square the thinnest place is the M4 tooth under its crest:
// the ball between two flanks 60° apart and a crest P/8 wide is √3 P/8 across,
// 0.1516 mm, and not a feather at 0.
const m4 = threadedRod("M4", 5.6, { clearance: 0.15, chamfer: true }).at(0, 0, 2.8);
const m12 = threadedRod("M12", 14, { clearance: 0.2, chamfer: true }).at(15, 0, 7);
const m40 = threadedRod({ diameter: 40, pitch: 3 }, 9, { clearance: 0.25, chamfer: true }).at(50, 0, 4.5);
const leftNut = box(16, 16, 7.5)
  .at(-16, 0, 3.75)
  .cut(threadedHole("M8", 7.5, { through: true, clearance: 0.2, hand: "left", chamfer: true }).at(-16, 0, 7.5));
return { m4, m12, m40, leftNut };
