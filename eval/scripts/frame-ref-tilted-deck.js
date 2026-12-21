// Tilted desk controller built off a post-cut 12° deck face resolved in OCCT:
// knob on deck.edge("+y").at(0, -30), post-fillet keys on deck.edge("-y").at(x, 4)
// via Op::Place(BoxSides "bottom front"), and a turned board 8 mm below the deck.
const a = (12 * Math.PI) / 180;
const cutFrame = frame(0, 50, 40).tilt(12, "-y");
const cutter = box(80, 240, 40).in(cutFrame, "bottom").tag("deckCut");
const body = box(72, 100, 50).in(frame(), "bottom").cut(cutter);

const deck = body
  .faces({ on: "deckCut", facing: [0, -Math.sin(a), Math.cos(a)] })
  .expect({ count: 1 })
  .frame();

const knob = cylinder(30, 14).in(deck.edge("+y").at(0, -30), "bottom");
const key = box(22, 28, 3).edges({ parallel: "z" }).fillet(1);
const keys = union(...[-24, 0, 24].map((x) => key.in(deck.edge("-y").at(x, 4), "bottom front")));
const board = box(50, 25, 1.6)
  .in(deck.edge("+y").at(0, -30, -8).turn(30))
  .reference();

return { body, knob, keys, board };
