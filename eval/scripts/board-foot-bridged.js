// A foot for a small sensor board, printed as drawn: a Ø32 base 6 mm thick
// with a pocket 3 mm deep in its underside for the board, open to the rim on
// one side for the cable, a hollow Ø6 post on top that the sensor head pushes
// onto, two slots through to the pocket for the board's lead rows, and a
// groove in the top for a wire.
const base = cylinder(16, 6).at(0, 0, 3).tag("base");
const pocket = box(24, 14, 3).at(4, 0, 1.5).tag("pocket");
const leads = repeat(box(12, 2.4, 6).at(0, 0, 4), [[0, -3.5], [0, 3.5]]).tag("lead_slot");
const post = cylinder(3, 14).at(0, 0, 13).tag("post");
const bore = cylinder(2.4, 12).at(0, 0, 14).tag("bore");
const groove = box(2, 4, 1.5).at(-14.2, 0, 5.25).tag("wire_groove");
return base.cut(pocket, leads, groove).union(post).cut(bore).bridgeHoles();
