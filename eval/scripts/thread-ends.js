// The M8 pair of thread-bolt-and-nut with every end finished: the bolt's two
// turned down by a 45° cone, the nut's two mouths opened by one.
//
// A thread fills the same share f(r) of a circle of radius r at every height:
// 1 inside the root r1, w(r) / P in the tooth, 0 past the crest r2. So a cone
// that crosses a line at r over a length l(r) takes or adds 2π ∫ r l f dr:
//   bolt, r1 = 3.123418, land = r1 − P/16 = 3.045293, l = r − land
//     one end 2.230385, so 738.740412 − 2 × 2.230385 = 734.279643 mm³
//   nut, r2 = 4.2, mouth = r2 + P/16 = 4.278125, l = mouth − r, f → 1 − f
//     one mouth 3.319000, so 983.731029 − 2 × 3.319000 = 977.093030 mm³
// The flanks between are untouched, so the pair is still 0.200 mm apart.
const bolt = threadedRod("M8", 20, { clearance: 0.2, chamfer: true }).at(0, 0, -5);
const nut = box(13, 13, 8)
  .at(0, 0, 6)
  .cut(threadedHole("M8", 8, { through: true, clearance: 0.2, chamfer: true }).at(0, 0, 10));
return { bolt, nut };
