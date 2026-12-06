// A hook to screw under a desk, printed on its side: a column, an arm on a
// sloped underside and a tip that carries the strap.
const w = 15;
const tan = (deg) => Math.tan((deg * Math.PI) / 180);
const armFoot = 30;
const armTop = armFoot + 30 * tan(40);
const tipTop = armTop + 20 * tan(20);
const side = (outline, tag) => extrude(outline, w).rotate("x", 90).tag(tag);
const column = box(12, w, 68).at(6, 0, 34).tag("column");
const arm = side([[12, armFoot], [42, armTop], [42, 68], [12, 68]], "arm");
const tip = side([[42, armTop], [62, tipTop], [62, 68], [42, 68]], "tip");
return column.union(arm, tip);
