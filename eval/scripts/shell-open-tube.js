// Open-both-ends tube via `any` face selector on a cylinder (r = 20, h = 30, t = 2).
// Exact volume: π * (20² - 18²) * 30 = 2280π ≈ 7162.831 mm³, 4 faces, 0 voids.
const cyl = cylinder(20, 30);
return cyl.shell(2, {
  open: cyl.faces({ any: [{ facing: "+z" }, { facing: "-z" }] }).expect({ count: 2 }),
});
