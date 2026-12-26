// One silhouette rounded along its whole top edge, standing in four places.
// Where a solid stands is no part of its shape, so the three 3 mm ones have one
// volume between them. Before kernel patches 0018 and 0019 only `asDrawn` built.

const THICK = 18;
const OUTLINE = "M20 60 C10 42 3 28 7 14 C9 7 18 7 19 15 C22 34 30 50 46 56 C70 52 100 54 130 56 L290 56 C306 56 312 50 316 40 C322 22 340 14 356 18 C368 21 376 30 392 34 C405 37 406 50 394 53 C378 57 360 58 352 62 C346 78 332 88 332 106 L332 126 C332 132 328 134 322 134 L306 134 C300 134 298 130 298 126 L298 112 C250 106 140 106 86 110 L86 126 C86 132 82 134 76 134 L58 134 C52 134 50 130 50 126 L48 110 C30 100 22 80 20 60 Z";
const DRAWN_AT_1_TO_1 = { viewBox: [0, 0, 410, 150], width: 410 };

const slab = svgPath(OUTLINE, THICK, DRAWN_AT_1_TO_1).at(0, 0, THICK / 2);
const roundedBy3 = slab.fillet(3, ">Z").expect({ count: 23 });
const roundedByHalfThat = slab.fillet(1.5, ">Z").expect({ count: 23 });

return {
  asDrawn: roundedBy3,
  // Refused: the walk past a corner stopped on a fold, and no surface fitted it.
  pastAFold: roundedBy3.at(5, 150, 0),
  // Broken: a corner curve began on the seam of the fillet's own cylinder.
  onASeam: roundedBy3.at(5, -150, 0),
  // Refused as running into itself at a corner, for the same seam.
  crossingItself: roundedByHalfThat.at(0, 300, 0),
};
