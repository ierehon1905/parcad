// A lid seated on its box, and the number a contact leaves out: how far the
// lip is from the wall it drops inside.
//
// The base is 60 x 40 x 20 with a 2 mm wall and floor, so its pocket is
// 56 x 36. The lid's plate rests on the rim at z = 20: the pair is
// `touching`, clearance 0, over the rim's 60·40 - 56·36 = 384 mm². The lip
// under the plate is 55.4 x 35, so it stands 0.3 mm from the pocket's long
// walls and 0.5 mm from its short ones, and `gap_mm` is the 0.3. Nothing
// else in the reply says so: drawn 2 mm narrower the lid rattles, and the
// verdict, the clearance and the contact all read the same.
const base = box(60, 40, 20)
  .at(0, 0, 10)
  .cut(box(56, 36, 20).at(0, 0, 12))
  .tag("base");
const lid = box(60, 40, 3)
  .at(0, 0, 21.5)
  .union(box(55.4, 35, 4).at(0, 0, 18))
  .tag("lid");
return {
  base,
  lid,
  checks: [
    { touching: ["base", "lid"], contactAtLeast: 380, gapAtLeast: 0.25, gapAtMost: 0.35, why: "the lid drops in and does not rattle" },
  ],
};
