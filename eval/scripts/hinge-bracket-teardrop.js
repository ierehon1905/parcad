// The hinge bracket with its pin hole's roof pointed: two sides at 45°
// tangent to the Ø6.6 circle meet 4.667 mm over its axis, in each ear.
const plate = box(56, 30, 5).at(0, 0, 2.5).tag("plate");
const ear = (x) => union(box(6, 20, 17).at(x, 0, 13.5), cylinder(10, 6).rotate("y", 90).at(x, 0, 22));
const pin = holeFor("M6", 40, { through: true }).rotate("y", 90).at(20, 0, 22).tag("pin");
return union(plate, ear(-9), ear(9))
  .cut(holeFor("M5", 5, { through: true }).at(-21, 0, 5), holeFor("M5", 5, { through: true }).at(21, 0, 5), pin)
  .teardropHoles();
