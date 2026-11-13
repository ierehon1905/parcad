// A drawer in its frame, drawn shut, sliding 60 mm out of the front.
const GAP = 0.3;
const frame = box(60, 80, 40).at(0, 0, 20)
  .cut(box(54, 78, 34).at(0, 2, 20));
const drawer = box(54 - 2 * GAP, 70, 34 - 2 * GAP).at(0, 5, 20)
  .cut(box(44, 64, 30).at(0, 5, 23));
return { frame, drawer };
