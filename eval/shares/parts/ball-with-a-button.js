const half = 25;
const ball = sphere(half);
const band = torus(half, 1.2);
const button = cylinder(6, 6).rotate("x", 90).at(0, -half, 0);
return ball.cut(band).union(button);
