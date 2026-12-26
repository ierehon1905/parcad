// Refusal: symbolic Frame.toward when target coincides with this frame's origin.
const a = box(10, 10, 10).cut(cylinder(2, 12));
const top = a.faces({ facing: "+z" }).frame();
return cylinder(2, 10).in(top.toward(top));
