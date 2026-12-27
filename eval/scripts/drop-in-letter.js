// A curved letter let into a small plate: every wall of it is a spline a boolean has trimmed.
const plaque = box(24, 26, 8).at(0, 0, 4);
return dropIn({ plaque, o: text("O", 14, 3).at(0, 0, 6.5) });
