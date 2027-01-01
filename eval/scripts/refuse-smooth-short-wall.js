// A smooth takes more wall than the fillet of its radius: fillet(4) fits twice on
// a side 10 mm wide and smooth(4) does not, for it starts 6.12 mm from each corner.
// The refusal gives that distance and the largest radius that was built.
return box(40, 10, 10).edges("|Z").expect({ count: 4 }).smooth(4);
