// Refusal: symbolic Frame.toward when `up` is parallel to the aim axis.
const a = box(10, 10, 10).cut(cylinder(2, 12));
const top = a.faces({ facing: "+z" }).frame();
return cylinder(2, 10).in(top.toward([0, 0, 25], { up: "+z" }));
