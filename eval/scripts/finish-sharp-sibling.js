// A base plate carrying four locating posts. Three were drawn first, tagged,
// and their top rims broken with a 1 mm chamfer so a cover drops over them;
// the fourth was added later outside the tag and the chamfer's query never
// reached it. Four rims are alike, three are treated and one is sharp, which
// is what the reply's `uneven_finish` says.
const plateT = 5;
const postR = 4;
const postH = 12;
const plate = box(60, 40, plateT).at(0, 0, plateT / 2).tag("plate");
// Buried 1 mm in the plate: a post standing exactly on the face is two solids touching.
const post = cylinder(postR, postH + 1).at(0, 0, plateT - 1 + (postH + 1) / 2);
const posts = repeat(post, [[-20, -10], [20, -10], [-20, 10]]).tag("post");
const latePost = repeat(post, [[20, 10]]);
return union(plate, posts, latePost)
  .edges({ on: "post", curve: "circle", at: { z: "max" } })
  .expect({ count: 3 })
  .chamfer(1);
