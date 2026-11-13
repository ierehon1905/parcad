// A shelf bracket: 120 mm wall leg, 140 mm arm, two triangular webs between
// them, clear of the centre line the four holes run down.
const W = 40;
const LEG_T = 6;
const ARM_T = 8;
const H = 120;
const REACH = 140;
const HOLE = clearance("M4");
const G = 55;
const leg = box(W, LEG_T, H).at(0, LEG_T / 2, H / 2);
const arm = box(W, REACH, ARM_T).at(0, REACH / 2, H - ARM_T / 2);
const web = (x) => box(5, G, G).at(x, LEG_T + G / 2, H - ARM_T - G / 2)
  .cut(box(20, 200, 200).rotate("x", 45).at(x, (LEG_T + G + 200 / Math.SQRT2) / 2 + 3,
                                            (2 * (H - ARM_T) + LEG_T - G - 200 / Math.SQRT2) / 2 - 3));
const wallHole = (z) => cylinder(HOLE / 2, LEG_T * 3).rotate("x", 90).at(0, LEG_T / 2, z);
const armHole = (y) => cylinder(HOLE / 2, ARM_T * 3).at(0, y, H - ARM_T / 2);
return leg.union(arm, web(-14), web(14))
  .cut(wallHole(20), wallHole(100), armHole(40), armHole(120));
