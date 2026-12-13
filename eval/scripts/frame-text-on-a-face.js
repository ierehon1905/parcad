// Text engraved by the face's frame instead of a computed height: the same
// plate and word as text-engraved-label, 0.6 mm deep (a 1.2 mm cutter centred
// on the face).
const plate = box(50, 16, 3).at(0, 0, 1.5);
return plate.cut(text("PWR", 6, 1.2, { on: plate.face("+z") }));
