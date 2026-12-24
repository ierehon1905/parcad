brief({ envelope: [40, 40, 20], holds: ["10 mm shaft with a 3 mm key"], gesture: "crank by the rim" });

const shaft = cylinder(5, 40).union(box(3, 4, 40).at(0, 4.4, 0));
const bore = cylinder(5.1, 40).union(box(3.2, 4.1, 40).at(0, 4.45, 0));

let hub = cylinder(18, 16).tag("rim");
hub = hub.edges({ curve: "circle", longerThan: 60 }).chamfer(1);
hub = hub.cut(bore);

return { hub, shaft: shaft.reference(), checks: [
  { size: { is: [36, 36, 16] } },
  { clear: ["hub", "shaft"], atLeast: 0.05 },
  { watertight: true },
] };
