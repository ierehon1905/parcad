// Pen barrel. The spring sits on the step inside, the refill passes through.
const length = 90;
const barrel = cylinder(5.5, length);
const refillBore = cylinder(3.2, length + 2);
const springSeat = cylinder(4, 30).at(0, 0, length / 2 - 14);
return barrel.cut(refillBore, springSeat);
