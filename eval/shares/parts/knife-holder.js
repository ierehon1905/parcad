// Under-shelf holder for four kitchen knives, blades down.
const width = 120;
const depth = 40;
const height = 60;
const slot = { thick: 4, deep: 28 };
const body = box(width, depth, height);
const slots = [-42, -14, 14, 42].map((x) => box(slot.thick, slot.deep, height + 2).at(x, 0, 0));
return body.cut(...slots);
