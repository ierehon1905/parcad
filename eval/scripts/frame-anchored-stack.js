// Parts stood on one another by anchors, with no half sizes: a plate on the bed
// by its bottom, a post on the plate's top by its bottom, a ball centred on the
// post's top, and a block flush in the plate's front left corner.
const plate = box(60, 40, 4).in(frame(), "bottom");
const top = plate.face("+z");
const post = cylinder(5, 20).in(top, "bottom");
const cap = sphere(5).in(post.face("+z"));
const block = box(10, 10, 10).in(top.edge("-x").edge("-y"), "bottom left front");
return union(plate, post, cap, block);
