// Refusal: hole lies strictly outside the outer profile.
const outer = [[-20, -20], [20, -20], [20, 20], [-20, 20]];
const outside = [[26, -4], [34, -4], [34, 4], [26, 4]];
return extrude({ outer, holes: [outside] }, 4);
