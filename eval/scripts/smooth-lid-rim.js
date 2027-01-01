// The rim of a lid: four smoothed edges, meeting two and two at its corners.
return box(50, 36, 12)
  .edges({ at: { z: "max" } })
  .expect({ count: 4 })
  .smooth(1.2);
