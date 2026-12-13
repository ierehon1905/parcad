// Lettering engraved 0.5 mm: its sharpest places are points of the letters' own outlines.
const plate = box(60, 20, 3).at(0, 0, 1.5);
return plate.cut(text("PUMP 2", 6, 1.0).at(0, 0, 3));
