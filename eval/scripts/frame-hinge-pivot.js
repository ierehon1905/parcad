// A lid swung open 100° about its hinge: the line along X through y = 20,
// z = 20 at its back lower edge, given to rotate as the point it turns about.
const lid = box(60, 40, 4).in(frame(0, 0, 20), "bottom");
return lid.rotate("x", -100, { at: [0, 20, 20] });
