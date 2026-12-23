brief({ envelope: [40, 40, 18], holds: ["6 mm D-shaft"], gesture: "grip and turn between finger and thumb" });

let knob = cylinder(20, 18).at(0, 0, 9).tag("body");
knob = knob.edges({ curve: "circle", facing: "+z", longerThan: 60 }).fillet(3);
knob = knob.edges({ curve: "circle", facing: "-z", longerThan: 60 }).chamfer(2);

const a0 = Math.PI / 36;
const flute = cylinder(1, 30).at(20.45 * Math.cos(a0), 20.45 * Math.sin(a0), 9);
const knurl = around(flute, 36);

const bore = cylinder(3, 30).at(0, 0, 9).intersect(box(10, 6, 30).at(0, 5.5, 9));

knob = knob.cut(knurl, bore);

return { knob, checks: [
  { size: { is: [40, 40, 18] } },
  { bodies: 1 },
  { watertight: true },
] };
