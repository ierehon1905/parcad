// A clamshell case drawn open and flat, folding -180° shut on its own pin.
const AY = -23;                 // the hinge axis, behind the base
const AZ = 12.2;
const GAP = 0.5;
const KNUCKLE = 4;
const shell = (cy) => box(64, 44, 12).at(0, cy, 6).cut(box(60, 40, 10).at(0, cy, 7));
const relief = (x, w) => box(w, 2 * KNUCKLE + 2, 2 * KNUCKLE + 2).at(x, AY, AZ);
const base = shell(0)
  .cut(relief(-21.5, 17), relief(21.5, 17))
  .cut(box(70, 2.4, 2.4).rotate("x", 45).at(0, -22, 12))
  .union(cylinder(KNUCKLE, 24.4).rotate("y", 90).at(0, AY, AZ))
  .cut(cylinder(1.9, 30).rotate("y", 90).at(0, AY, AZ));
const lid = shell(-46)
  .cut(relief(0, 25.4))
  
  .union(cylinder(KNUCKLE, 16).rotate("y", 90).at(-21.5, AY, AZ),
         cylinder(KNUCKLE, 16).rotate("y", 90).at(21.5, AY, AZ))
  .union(cylinder(1.5, 58).rotate("y", 90).at(0, AY, AZ));
return { base, lid, checks: [
  { turns: { body: "lid", about: "x", at: [0, AY, AZ], degrees: [0, -180] }, clearOf: ["base"], atLeast: 0.3 },
] };
