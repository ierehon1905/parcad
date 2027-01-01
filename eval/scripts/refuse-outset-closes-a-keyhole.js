// A plate with a round pocket of radius 8 behind a neck 2 wide, stepped out by
// 2: the neck closes and leaves the pocket as a hole, which one outline cannot
// hold. The neck allows 1.
return extrude(outset([[-20, -20], [20, -20], [20, 20], [1, 20], [1, 7.937], { through: [0, -8] }, [-1, 7.937], [-1, 20], [-20, 20]], 2), 5);
