// A 20 x 10 rectangle stepped out by 3: its corners stay corners, so it is
// 26 x 16, and 5 thick is 2080 mm3.
return extrude(outset([[-10, -5], [10, -5], [10, 5], [-10, 5]], 3), 5);
