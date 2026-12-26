// Refusal: draft != 0 combined with holes.
const outer = [[-20, -20], [20, -20], [20, 20], [-20, 20]];
const hole = [[-5, -5], [5, -5], [5, 5], [-5, 5]];
return extrude({ outer, holes: [hole] }, 6, { draft: 5 });
