// A rim 3 wide and 2 thick, even all round a plate with Bezier ends. Its wall
// stands on an offset curve, so the STEP file is read back.
const outline = [[-20, -10], [20, -10], { bezier: [[30, -10], [30, 10]] }, [20, 10], [-20, 10], { bezier: [[-30, 10], [-30, -10]] }];
return union(extrude(outline, 8).at(0, 0, 4), extrude(outset(outline, 3), 2).at(0, 0, 1));
