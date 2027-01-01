// A lid that slips over a 60 x 40 tray with rounded corners: 0.2 clear of it
// all round, walls 1.6, top 1.6. Each rounded corner is the same arc further
// out, so the wall is 1.6 there too.
const tray = [{ at: [-30, -20], round: 6 }, { at: [30, -20], round: 6 }, { at: [30, 20], round: 6 }, { at: [-30, 20], round: 6 }];
return extrude(outset(tray, 1.8), 12).cut(extrude(outset(tray, 0.2), 12).at(0, 0, -1.6));
