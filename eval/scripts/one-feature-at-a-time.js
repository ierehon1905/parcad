// A plate, its holes and its pegs, each a join or a cut of its own.
const TILE = 10;
const DEPTH = 40;
const THICK = 6;
const TILES = 20;
const TOP = THICK / 2;
const PEG_HEIGHT = 5;
const DISC = 2;

const start = -(TILES * TILE) / 2;
const seamAt = (i) => start + TILE * i;

let part = box(TILE, DEPTH, THICK).at(start + TILE / 2, 0, 0);
for (let i = 1; i < TILES; i++) {
  part = part.union(box(TILE, DEPTH, THICK).at(seamAt(i) + TILE / 2, 0, 0));
}
for (let i = 1; i < TILES; i++) {
  part = part.cut(cylinder(2, 10).at(seamAt(i), 10, 0));
  part = part.union(cylinder(3, PEG_HEIGHT).at(seamAt(i), -10, TOP + PEG_HEIGHT / 2));
}

// Cut in two across the middle hole and peg, then joined again.
part = part.cut(box(8, 60, 40));
part = part.union(box(8, DEPTH, THICK));

for (let i = 0; i < 10; i++) {
  part = part.union(cylinder(5, DISC).at(50, 0, TOP + DISC * (i + 0.5)));
}
return part;
