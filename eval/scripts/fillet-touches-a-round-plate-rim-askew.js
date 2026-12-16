const plateRadius = 30;
const postRadius = 9;
const filletRadius = 4;
const postFromCentre = plateRadius - postRadius - filletRadius;
const towardsRim = (40 * Math.PI) / 180;

const plate = cylinder(plateRadius, 10).at(0, 0, 5);
const post = cylinder(postRadius, 30)
  .rotate("z", 45)
  .at(postFromCentre * Math.cos(towardsRim), postFromCentre * Math.sin(towardsRim), 20);
return union(plate, post).fillet(filletRadius, { dihedral: "concave" });
