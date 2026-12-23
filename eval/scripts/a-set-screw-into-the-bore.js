// Two hubs a set screw holds on a shaft, each drilled from +x, where the seam
// of a round face runs. The collar's screw bears on the flat of its D-bore;
// the coupler's bore is round, with a lead-in.
const grub = cylinder(1.65, 20).rotate("y", 90).at(10, 0, 0);

const dBore = cylinder(3, 20).intersect(box(5.5, 6, 20).at(-0.25, 0, 0)).tag("d_bore");
const collar = cylinder(12, 10).cut(dBore, grub);

const roundBore = cylinder(4, 20).tag("round_bore");
const coupler = cylinder(12, 10)
  .cut(roundBore, grub)
  .edges({ curve: "circle", role: "hole", adjacentTo: { faceNormal: "+z" } })
  .expect({ count: 1 })
  .chamfer(0.8);

return {
  collar,
  coupler: coupler.at(40, 0, 0),
  checks: [
    { holes: { across: [5.5, 6], through: true, count: 1, at: [[0, 0]] } },
    { size: { is: [64, 24, 10] } },
  ],
};
