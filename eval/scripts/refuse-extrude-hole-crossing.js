// Refusal: hole crosses the outer profile boundary.
const outer = [[-20, -20], [20, -20], [20, 20], [-20, 20]];
const crossing = [[15, -5], [25, -5], [25, 5], [15, 5]];
return extrude({ outer, holes: [crossing] }, 4);
