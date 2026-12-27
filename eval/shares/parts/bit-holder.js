// Drill bits and end mills, 3 to 10 mm, for the shelf by the machine.
const block = box(140, 40, 24);
const bores = [3, 4, 5, 6, 8, 10].map((d, i) => cylinder(d / 2 + 0.2, 30).at(-58 + i * 23, 0, 6));
return block.cut(...bores);
