// A label engraved 0.6 mm into the top face of a plate.
const plate = box(50, 16, 3).at(0, 0, 1.5);
return plate.cut(text("PWR", 6, 1.2).at(0, 0, 3));
