// Mixed-frame solid (FK01 pattern): a 12°-tilted deck with a hole perpendicular
// to the deck, sliced flat on its high nose by a world horizontal plane at z = 27.5.
// Selects the tilted deck face via `facing: deck.z`, traverses to its hole rim,
// selects a tilted deck edge via `in: deck`, and selects the world flat cut face
// via `facing: "+z"` — all on the same solid.
const deck = frame(0, 0, 20).tilt(12, "-y");
const slab = box(40, 60, 10).tag("deck").in(deck);
const bore = cylinder(4, 30).tag("hole").in(deck);
const cut = box(120, 120, 40).at(0, 0, 47.5).tag("slice");
const body = slab.cut(bore).cut(cut);
return body
  .faces({ on: "deck", facing: deck.z })
  .expect({ count: 1 })
  .edges({ curve: "circle", role: "hole" })
  .expect({ count: 1 })
  .fillet(1)
  .edges({ in: deck, parallel: "y", at: { x: "max", z: "min" } })
  .expect({ count: 1 })
  .chamfer(1.5)
  .faces({ facing: "+z" })
  .expect({ count: 1 })
  .edges({ parallel: "x", at: { y: "max" } })
  .expect({ count: 1 })
  .chamfer(1);
