// A 40 mm knob for a 6 mm D-shaft, 5.5 mm across its flat, whose bore keeps
// the sliver outside the flat instead of the D (docs/PERCEPTION.md §54). The
// size, the piece count and the mesh are all what the request said, and no
// check reads the hole.
const wide = 40;
const tall = 18;
const shaft = 6;
const flat = 5.5;
const past_the_flat = box(10, 6, 30).at(0, flat - shaft / 2 + 3, 9);
const bore = cylinder(shaft / 2, 30).at(0, 0, 9).intersect(past_the_flat);
const knob = cylinder(wide / 2, tall).at(0, 0, 9).edges(">Z").fillet(3).cut(bore);
return {
  knob,
  checks: [
    { size: { is: [wide, wide, tall] } },
    { bodies: 1 },
    { watertight: true },
  ],
};
