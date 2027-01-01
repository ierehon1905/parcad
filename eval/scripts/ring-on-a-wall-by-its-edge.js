// A ring half sunk in the side of a block, so close to the block's edge that the
// next wall touches the inside of the ring. The outline of that wall and the
// loop the ring cuts in it share one point of the edge.
const block = box(12, 12, 8);
const ring = torus(1.5, 0.5).at(-6, -5, -2);
return block.union(ring);
