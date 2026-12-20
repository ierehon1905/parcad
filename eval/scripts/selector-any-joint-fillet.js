// Set union (`any`) selecting three mutually perpendicular edges meeting at one
// corner so OCCT fillets all three in a single rolling-ball pass with a shared
// spherical corner patch (10 faces total, closed-form volume).
return box(40, 30, 20)
  .edges({
    any: [
      { parallel: "x", at: { y: "max", z: "max" } },
      { parallel: "y", at: { x: "max", z: "max" } },
      { parallel: "z", at: { x: "max", y: "max" } },
    ],
  })
  .expect({ count: 3 })
  .fillet(4);
