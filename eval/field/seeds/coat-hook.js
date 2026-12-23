// A coat hook on two M5 screws, 36 mm apart, 5.5 mm clearance holes.
brief({ envelope: [60, 40, 26], holds: ["two M5 screws"], gesture: "hang a coat, take it off" });

const wide = 60;
const tall = 40;
const thick = 6;
const screw_hole = 5.5;
const between = 36;

const plate = box(wide, tall, thick).at(0, 0, thick / 2).edges("|Z").fillet(6);
const drill = cylinder(screw_hole, thick + 2).at(0, 8, thick / 2);
const peg = cylinder(7, 20).at(0, -8, thick + 10).edges(">Z").fillet(3);
const hook = plate.cut(drill.at(-between / 2, 0, 0), drill.at(between / 2, 0, 0)).union(peg);

return { hook, checks: [
  { size: { is: [wide, tall, thick + 20] } },
  { bodies: 1 },
  { watertight: true },
] };
