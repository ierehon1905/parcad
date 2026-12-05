// A printed plate's bed edge relieved against elephant foot: 1.2 mm across
// the bed, 0.4 mm up the walls, round the whole rim in one call.
return box(40, 30, 10).fillet(5, "|Z")
  .edges("<Z").expect({ count: 8 })
  .chamfer(1.2, { face: "-z", other: 0.4 });
