// Goes over the card slot of a cash machine, same colour as the panel.
// The recess behind holds the reader head and the battery so nobody sees them.
const cover = box(90, 40, 14);
const cardSlot = box(60, 3, 20);
const recess = box(70, 24, 6).at(0, 0, -5);
return cover.cut(cardSlot, recess);
