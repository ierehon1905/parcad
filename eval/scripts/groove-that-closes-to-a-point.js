// A ring groove whose plane of the wall touches the inside of the ring, so the
// mouth of the groove is a figure of eight. A foot then covers part of one half.
// The merged wall has two holes that share a corner, and each is its own outline.
const block = box(12, 12, 8);
const ring = torus(1.5, 0.5).at(-1, -7, 0);
const foot = box(4, 4, 3).rotate("y", 90).at(1, -4, -2);
return block.cut(ring).union(foot);
