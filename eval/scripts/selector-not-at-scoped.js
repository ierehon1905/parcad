// Scoped reduction after negation: excluding the top-facing edges first leaves
// the four upright edges (z = 0) and four bottom edges (z = -10); `at: { z: "max" }`
// must reduce over that surviving set and select the four uprights, not empty.
return box(40, 30, 20)
  .edges({ not: { facing: "+z" }, at: { z: "max" } })
  .expect({ count: 4 })
  .chamfer(3);
