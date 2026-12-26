// Selector-based split piece selection (Op::SelectBody / shape.piece(query)):
// 1. Axis-aligned 3-post gate split at z = 20:
//    - left post:   6x6x20 at (-16, 0, 10)  -> vol 720 mm^3
//    - center post: 10x10x20 at (0, 0, 10)  -> vol 2000 mm^3 (largest)
//    - right post:  4x4x20 at (16, 0, 10)   -> vol 320 mm^3 (smallest)
//    - lintel:      40x10x4 at (0, 0, 22)   -> vol 1600 mm^3
//    Picked by { at: "-x" }, { size: "largest" }, { size: "smallest" }, and { nearest: [15, 0, 10] }.
// 2. Tilted 30 deg frame split:
//    - two pads (6x6x6 at local z = -8 and 6x6x10 at local z = +8) connected by a bridge,
//      split along deck.z; picking upper pad via { at: "+z", in: deck }.

const leftPost = box(6, 6, 20).at(-16, 0, 10).tag("left");
const midPost = box(10, 10, 20).at(0, 0, 10).tag("mid");
const rightPost = box(4, 4, 20).at(16, 0, 10).tag("right");
const lintel = box(40, 10, 4).at(0, 0, 22).tag("lintel");
const gate = union(leftPost, midPost, rightPost, lintel);

const [under, over] = gate.splitAt(20);
const left = under.piece({ at: "-x" });
const largest = under.piece({ size: "largest" });
const smallest = under.piece({ size: "smallest" });
const nearRight = under.piece({ nearest: [15, 0, 10] }).at(0, 20, 0);

const deck = frame(0, 45, 15).tilt(30, "+x");
const tiltedPair = union(
  box(6, 6, 6).in(deck.at(0, 0, -8)),
  box(6, 6, 10).in(deck.at(0, 0, 8)),
);
const tiltedUpper = tiltedPair.piece({ at: "+z", in: deck });

return {
  over,
  left,
  largest,
  smallest,
  nearRight,
  tiltedUpper,
};
