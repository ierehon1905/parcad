// A round ring, an oval and a pebble let into one plaque, each with its top edge rounded.
const TOP = 0.8;
const ring = cylinder(20, 3).cut(cylinder(14, 5)).at(-43.34, 0.894, 6.5).fillet(TOP, ">Z");
const oval = cylinder(18, 3).scale(1.3, 1, 1).at(2.5, -1.25, 6.5).fillet(TOP, ">Z");
const outline = [{ spline: [[20, 0], [14, 14], [0, 22], [-15, 13], [-20, 0], [-13, -15], [0, -19], [15, -14]] }];
const pebble = extrude(outline, 3).at(53.439, 2.534, 6.5).fillet(TOP, ">Z");
const plaque = box(160, 60, 8).at(0, 0, 4);
return dropIn({ plaque, ring, oval, pebble });
