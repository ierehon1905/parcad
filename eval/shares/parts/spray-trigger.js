// Replacement trigger for a window cleaner spray bottle.
const lever = box(12, 8, 60);
const fingerRest = cylinder(5, 12).rotate("y", 90).at(0, 4, -26);
const head = cylinder(9, 12).rotate("y", 90).at(0, 0, 32);
const pivot = cylinder(2, 20).rotate("y", 90).at(0, 0, 32);
return union(lever, fingerRest, head).cut(pivot);
