// A seam's walls stand on the bed, so a cut lying on the bed cannot have one.
const post = box(20, 20, 300);
const [under, over] = post.splitAt(0, { seam: "puzzle" });
return { under, over };
