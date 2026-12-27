// Sign for the counter of our repair shop.
const board = box(150, 60, 4).at(0, 0, 2);
const line1 = text("VELO FIX", 14, 1).at(0, 12, 4.5);
const line2 = text("OPEN 10-18  555 0142", 7, 1).at(0, -12, 4.5);
return board.union(line1, line2);
