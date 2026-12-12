// A press fit, and the slit that takes the hoop out of it.
//
// Two 30 x 20 x 6 plates, each with a Ø4.8 hole through it and a bought Ø5
// dowel in the hole: 0.1 mm a side over the plate's 6 mm, on the hole's own
// axis. The second plate is slit 0.6 mm wide from its hole out through the
// edge at y = 10. Both pairs are `interfering` and read the same depth; what
// differs is whether the plate is whole round the bore, which is what says
// whether the bore has to stretch for the dowel to go in. The first tube is
// π·(2.5² - 2.4²)·6 = 9.236 mm³; the slit takes its own width out of the
// second, 0.361 mm³.
const bore = 2.4;
const dowel = (x) => cylinder(2.5, 10).at(x, 0, 0).bought("Ø5 x 10 dowel pin");
const plate = () => box(30, 20, 6).cut(cylinder(bore, 10));
const slit = box(0.6, 12, 10).at(0, 6, 0);
return {
  plate: plate().tag("plate"),
  pin: dowel(0),
  slitPlate: plate().cut(slit).at(40, 0, 0).tag("slit"),
  slitPin: dowel(40),
};
