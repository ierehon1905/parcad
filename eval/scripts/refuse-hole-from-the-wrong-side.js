// A flat head from below, its countersink placed on the bottom face and not turned over: the
// cutter runs down into the air, and the 0.5 mm it starts behind its face is all that cuts.
const size = [60, 50, 12];
const top = size[2] / 2;
const bottom = -top;

const through = holeFor("M6", size[2], { through: true }).at(0, 0, top);
const sink = countersink("M6").at(0, 0, bottom);

return box(...size).cut(through).cut(sink);
