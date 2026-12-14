// What the reply measures of an anchor: one on a face with z out, the same face turned over,
// one in the air over the part, one buried in it.
const block = box(40, 30, 10).in(frame(), "bottom");
block.anchor("top", block.face("+z"));
block.anchor("topTurnedOver", block.face("+z").flip());
block.anchor("above", frame(0, 0, 13));
block.anchor("buried", frame(15, 10, 9));
return block;
