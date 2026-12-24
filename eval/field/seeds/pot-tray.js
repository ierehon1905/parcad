// The pot lifts out for watering, so it stands loose in the tray: 3 mm all round.
brief({ envelope: [90, 90, 20], holds: ["a 70 mm square pot, 3 mm loose all round"], gesture: "lift the pot out" });

const pot = box(70, 70, 60).at(0, 0, 33.1);
let tray = box(84, 84, 16).at(0, 0, 8);
tray = tray.edges("|Z").fillet(4);
tray = tray.cut(box(76, 76, 20).at(0, 0, 13));

return { tray, pot: pot.reference(), checks: [
  { size: { is: [84, 84, 16] } },
  { clear: ["tray", "pot"], atLeast: 0.05 },
  { watertight: true },
] };
