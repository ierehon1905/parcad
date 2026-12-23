// An 8 mm bar has no room for a knob with a neck that prints.
const bar = box(300, 8, 8).at(0, 0, 4);
const [left, right] = bar.splitAt(0, { up: "x", seam: "puzzle" });
return { left, right };
