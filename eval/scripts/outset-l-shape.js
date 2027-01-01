// An L, 30 x 25 with arms 10 wide, stepped out by 2: its outward corners stay
// corners and its inward one closes up by 2. 34*14 + 14*15 = 686 mm2.
return extrude(outset([[0, 0], [30, 0], [30, 10], [10, 10], [10, 25], [0, 25]], 2), 5);
