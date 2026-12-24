// A 260 mm shelf arm on a foot 150 mm wide, in two halves for a 256 mm bed.
// The cut face is 24.7 mm across and the part reaches 75 mm either side of it.
const thick = 8;
const arm = box(260, 24.7, thick).at(0, 0, thick / 2);
const foot = box(20, 150, thick).at(-120, 0, thick / 2);
const [wall, tip] = union(arm, foot).splitAt(20, { up: "x", seam: "puzzle" });
return { wall, tip };
