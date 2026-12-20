// Open-face shell on a 40×30×20 box removing the +Z face with a 2 mm wall.
// Exact volume: 40*30*20 - 36*26*18 = 7152 mm³, 11 faces, 0 internal voids.
const body = box(40, 30, 20).tag("outer");
return body.shell(2, {
  open: body.faces({ facing: "+z" }).expect({ count: 1 }),
});
