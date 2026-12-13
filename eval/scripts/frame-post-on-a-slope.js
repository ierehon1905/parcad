// A post square to a wedge's 20° slope, on the slope's middle: the slope is the
// face of the extrude's straight edge that points nearest +z.
const wedge = extrude([[-30, 0], [30, 0], [30, 10 + 60 * Math.tan((20 * Math.PI) / 180)], [-30, 10]], 50).rotate("x", 90).rotate("z", 90);
const post = cylinder(6, 15).at(0, 0, 7.5).in(wedge.face("+z")).tag("post");
return wedge.union(post);
