// A block with a round channel along its top corner, and a ring lying in the
// block whose middle plane touches the channel's floor. Where the tube comes up
// into the channel, OpenCASCADE's fuse leaves out a piece of it and reports no
// error.
const block = box(12, 12, 8);
const channel = cylinder(2, 9).rotate("x", 90).at(-5, -1, 3);
const ring = torus(2.5, 0.5).at(-2, -1, 1);
return block.cut(channel).union(ring);
