// Every kind of body a STEP file holds at once: mirrored, one shape in two
// places, in two pieces, and a sheet, under names in quotes, at length and in
// the scripts people write in.
const housing = box(40, 30, 8).fillet("|Z", 3).material({ color: "#c83c32" });
const lid = box(40, 30, 3).at(0, 0, 5.5).material({ color: "#3a6ea5" });
const arm = union(box(20, 6, 4), box(6, 16, 4).at(10, 5, 0)).at(40, 0, 0).material({ color: "#8a9099" });
const pin = cylinder(2, 12).chamfer(">Z", 0.5);
const pads = union(box(5, 5, 2).at(-40, -10, 0), box(5, 5, 2).at(-40, 10, 0)).material({ color: "#111111" });
const sheet = surfaceExtrude([[-20, 30], [20, 30]], 10).material({ color: "#ffcc00" });
const bench = box(200, 200, 4).at(0, 0, -6);

// Names as people write them: the two spellings of "café" are one word to a
// reader and two names to a file, and the last three are more than one code to
// a letter.
const words = [
  "外壳",
  "𠮷野の蓋",
  "ハウジング（上）",
  "하우징",
  "غطاء 2 (M3)",
  "מכסה עליון",
  "ढक्कन",
  "ฝาปิด",
  "Κάλυμμα",
  "Gehäuse für Ø8 – ½″",
  "Nắp đậy",
  "caf\u00e9",
  "cafe\u0301",
  "👩🏽\u200d🔧",
  "a\ttab",
];
const plate = box(6, 6, 2);
const named = Object.fromEntries(words.map((word, i) => [word, plate.at(-56 + 8 * i, -40, 0)]));

return {
  bodies: {
    "Корпус": housing,
    "lid 'A' \\X2\\": lid,
    "the arm on the right, mirrored from the one on the left and named at a length no line holds": arm.mirror("x"),
    arm,
    pin: pin.at(0, 50, 0).material({ color: "#00ff00" }),
    "pin 🙂": pin.at(20, 50, 3),
    pads,
    sheet,
    ...named,
    bench: bench.reference(),
  },
};
