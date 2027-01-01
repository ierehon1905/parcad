// A square post leaning 15 degrees out of a plate and through it, smoothed where it
// enters and where it leaves. At every corner a blend on a leaning wall meets one on
// an upright wall, so the two are no mirror images of each other.
const thickness = 8;
const plate = box(80, 80, thickness).at(0, 0, -thickness / 2).tag("plate");
const post = box(20, 20, 40).rotate("y", 15).at(0, 0, 10).tag("post");
return union(plate, post)
  .edges({ between: ["plate", "post"], dihedral: "concave" })
  .expect({ count: 8 })
  .smooth(1.2);
