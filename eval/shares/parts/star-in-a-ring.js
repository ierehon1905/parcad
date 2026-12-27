const rim = cylinder(20, 4).cut(cylinder(17.5, 6));
const ray = extrude([[-3, 0], [3, 0], [0, 19]], 4);
const star = union(ray, ray.rotate("z", 120), ray.rotate("z", 240), cylinder(3.4, 4));
const loop = cylinder(4, 4).cut(cylinder(2, 6)).at(0, 23, 0);
return union(rim, star, loop);
