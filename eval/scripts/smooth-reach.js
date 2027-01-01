// The same four edges as smooth-uprights with the curve started further out:
// reach 2 is 8 mm from each corner, in place of 6.12. The middle of the blend stays
// where fillet(4) has the middle of its arc, so the corner is as round and the
// sides give up more of their flat to it.
return box(40, 30, 10).edges("|Z").expect({ count: 4 }).smooth(4, { reach: 2 });
