// Three uneven slices round a block, each drawn where it stands: on the plane of
// x and z, on the plane of y and z, and on the block's top. None is turned.
const block = box(10, 10, 10).at(0, -5, 5);
const alongY = extrude([[0, 0], [40, 0], [0, 30]], 4, { on: "YZ" });
const alongX = extrude([[0, 0], [60, 0], [0, 20]], 4, { on: "XZ" }).at(5, -5, 0);
const onTop = extrude([[0, 0], [4, 0], [0, 4]], 3, { on: block.face("top").at(0, 0, 1.5) });
return union(block, alongY, alongX, onTop);
