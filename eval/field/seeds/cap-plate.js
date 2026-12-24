brief({ envelope: [70, 50, 12], holds: ["a 40 × 20 mm printed cap with 3.5 mm round corners"], gesture: "press the cap in" });

const cap = box(40, 20, 6).edges("|Z").fillet(3.5).at(0, 0, 7.01);
let plate = box(64, 44, 10).at(0, 0, 5);
plate = plate.edges("|Z").fillet(4);
plate = plate.cut(box(40.4, 20.4, 10).at(0, 0, 9));

return { plate, cap: cap.reference(), checks: [
  { size: { is: [64, 44, 10] } },
  { clear: ["plate", "cap"], atLeast: 0.005 },
  { watertight: true },
] };
