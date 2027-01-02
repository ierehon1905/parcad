// A base and its lid, drawn together. A flat head enters the base from below, turned over. Two
// screws enter from the lid's top and are cut from both bodies; the lid carries a spot 0.4 deep.
const width = 60;
const depth = 50;
const baseThickness = 12;
const lidThickness = 4;
const lidTop = baseThickness + lidThickness;

const through = holeFor("M6", baseThickness, { through: true });
const flatScrew = union(through, countersink("M6")).rotate("x", 180);

const lidScrew = union(
  holeFor("M4", lidThickness).at(0, 0, lidTop),
  holeFor("M4", 8, { tapped: true }).at(0, 0, baseThickness),
);
const lidScrews = [lidScrew.at(-20, 0, 0), lidScrew.at(20, 0, 0)];

const spot = holeFor("M3", 0.4).at(0, 15, lidTop);

const base = box(width, depth, baseThickness).at(0, 0, baseThickness / 2);
const lid = box(width, depth, lidThickness).at(0, 0, baseThickness + lidThickness / 2);

return {
  bodies: {
    base: base.cut(flatScrew, ...lidScrews),
    lid: lid.cut(...lidScrews, spot),
  },
};
