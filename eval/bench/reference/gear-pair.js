// Module 2, 20 and 40 teeth, meshing, lying on the bed.
const pair = spurGearPair({ module: 2, teeth: [20, 40], backlash: 0.1 });
const bore = (x) => cylinder(3, 12).at(x, 0, 4);
const pinion = extrude(pair.outlines[0], 8).at(0, 0, 4).cut(bore(0));
const wheel = extrude(pair.outlines[1], 8).rotate("z", pair.turn)
  .at(pair.centres, 0, 4).cut(bore(pair.centres));
return { pinion, wheel };
