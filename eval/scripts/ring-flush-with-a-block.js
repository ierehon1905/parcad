// A ring lying on the plane its block stands on, half inside the block. The
// flat bottom of the block touches the ring along its lowest circle.
const block = box(3, 6, 5).at(1, -4, -5);
const ring = torus(2.5, 0.5).at(-1, -5, -7);
return block.union(ring);
