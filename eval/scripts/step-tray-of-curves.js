// A tray whose two ends are Bezier curves, its pocket an inset of the outline.
// The pocket's walls stand on offset curves, which the STEP writer had no
// entity for: 9 of 17 faces were missing from the file and nothing said so.
const outline = [[-20, -10], [20, -10], { bezier: [[30, -10], [30, 10]] }, [20, 10], [-20, 10], { bezier: [[-30, 10], [-30, -10]] }];
const pocket = extrude(inset(outline, 2), 8).at(0, 0, 2);
return extrude(outline, 8).cut(pocket).edges(">Z").fillet(0.4);
