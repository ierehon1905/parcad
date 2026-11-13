// A knob for a 6 mm D-shaft, fluted so fingers can turn it.
const OD = 30;
const H = 18;
const BORE = 12;
const FLUTES = 14;
const FLUTE_R = 2.2;
const FIT = 0.2;
const flute = cylinder(FLUTE_R, H + 2).at(0, 0, H / 2);
const knob = cylinder(OD / 2, H).at(0, 0, H / 2)
  .cut(repeat(flute, polar(FLUTES, OD / 2)));
const shaft = cylinder((6 + FIT) / 2, BORE * 2).at(0, 0, 0)
  .cut(box(8, 8, BORE * 3).at(0, (5.5 + FIT) / 2 + 4, 0));
return knob.cut(shaft);
