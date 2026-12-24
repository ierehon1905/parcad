// A long beam cut across, its halves lying down: three pins of the script's own outline, stated sizes, a 0.3 gap.
brief({ jointGapMm: 0.3 });
const key = [[-4, -2], [4, -2], { at: [4, 2], round: 1 }, { at: [-4, 2], round: 1 }];
const [left, right, ...pins] = box(300, 60, 24).at(0, 0, 12).splitAt(10, { up: "x", pins: { count: 3, outline: key, deep: 9 } });
return { left, right, one: pins[0], two: pins[1], three: pins[2] };
