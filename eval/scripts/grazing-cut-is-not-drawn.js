// A hole that breaks 0.3 mm through the side of a plate: a feather two features made, never a drawn corner.
return box(40, 20, 3).at(0, 0, 1.5).cut(cylinder(3, 5).at(0, 7.3, 1.5));
