// A camera plate on inch screws: every size comes from the screw's name.
const size = [60, 50, 12];
const top = size[2] / 2;
const CAMERA = '1/4"-20 UNC';
const CORNER = "#8";

const head = counterbore(CAMERA);
const cameraHole = holeFor(CAMERA, size[2], { through: true }).at(0, 0, top);
const cameraHead = cylinder(head.diameter / 2, head.depth + 0.5).at(0, 0, -top + (head.depth - 0.5) / 2);

const corner = holeFor(CORNER, size[2], { through: true }).union(countersink(CORNER));
const corners = [-1, 1].flatMap((x) => [-1, 1].map((y) => corner.at(x * 22, y * 17, top)));

const tapped = holeFor("10-32", 8, { tapped: true }).at(20, 0, top);

return box(...size).cut(cameraHole, cameraHead, ...corners, tapped);
