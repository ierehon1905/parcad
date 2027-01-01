// A 30 x 20 plate with a slot 4 wide and 12 deep, stepped out by 3. The slot is
// narrower than twice the step, so its sides pass each other and it fills in:
// 36 x 26 x 5 = 4680 mm3.
return extrude(outset([[0, 0], [30, 0], [30, 20], [17, 20], [17, 8], [13, 8], [13, 20], [0, 20]], 3), 5);
