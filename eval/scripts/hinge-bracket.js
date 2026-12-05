// A hinge bracket printed as drawn: a base plate on two M5 screws, two ears
// with an M6 pin through them. The pin hole lies on its side, and its roof
// faces down 45° each side of its top.
const plate = box(56, 30, 5).at(0, 0, 2.5).tag("plate");
const ear = (x) => union(box(6, 20, 17).at(x, 0, 13.5), cylinder(10, 6).rotate("y", 90).at(x, 0, 22));
const pin = holeFor("M6", 40, { through: true }).rotate("y", 90).at(20, 0, 22).tag("pin");
return union(plate, ear(-9), ear(9)).cut(
  holeFor("M5", 5, { through: true }).at(-21, 0, 5),
  holeFor("M5", 5, { through: true }).at(21, 0, 5),
  pin,
);
