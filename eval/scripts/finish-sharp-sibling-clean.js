// finish-sharp-sibling.js with all four rims broken: the same plate and
// posts, and nothing for `uneven_finish` to say. The pair is what holds the
// rule to its planted edge and to nothing else on the part: the posts' roots
// are four alike sharp edges too, and so are the plate's uprights.
const plateT = 5;
const postR = 4;
const postH = 12;
const plate = box(60, 40, plateT).at(0, 0, plateT / 2).tag("plate");
// Buried 1 mm in the plate: a post standing exactly on the face is two solids touching.
const post = cylinder(postR, postH + 1).at(0, 0, plateT - 1 + (postH + 1) / 2);
const posts = repeat(post, [[-20, -10], [20, -10], [-20, 10], [20, 10]]).tag("post");
return union(plate, posts)
  .edges({ on: "post", curve: "circle", at: { z: "max" } })
  .expect({ count: 4 })
  .chamfer(1);
