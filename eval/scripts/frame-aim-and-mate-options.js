// Closed-form verification of Frame.toward / Frame.awayFrom (numeric & symbolic)
// and Shape.mate / Group.mate options ({ gap, turn, flush }).
//
// 1. postA (12x12x10 at (-20,0,5) less r=2 bore): top face at (-20, 0, 10).
// 2. postB (12x12x20 at (20,0,10) less r=2 bore): top face at (20, 0, 20).
// 3. strut (r=2, h=20) placed along postA.top.toward(postB.top) starting 10 mm along aim:
//    completely clear of both posts, vol = 80*pi = 251.327 mm^3.
// 4. boss (10x6x4) placed at frame(0,0,30).awayFrom([0,0,0], { up: "+y" }) "bottom":
//    x in [-5,5], y in [-3,3], z in [30,34], vol = 240 mm^3.
// 5. panel (40x20x6 at (0,40,3) less r=2 bore at x=-12 and 9x9 through cutout at x=12):
//    top face at z = 6 (symbolic).
// 6. cap (16x10x4) mated opposing onto panel top with { gap: 0.5, turn: 90 }:
//    size 10x16x4, z in [6.5, 10.5], clearing panel by 0.5 mm.
// 7. button (8x8x4) mated flush onto panel top.at(12,0,0) with { flush: true }:
//    sits inside the 9x9 cutout with 0.5 mm gap, top flush at z = 6 (z in [2, 6]).
// 8. sensor group ({ carrier 8x8x2, die 4x4x2 on top }) mated flush + gap 1 onto
//    panel top.at(0,-18,0): die top at z = 7, clear of panel.

const postA = box(12, 12, 10).at(-20, 0, 5).cut(cylinder(2, 14).at(-20, 0, 5));
const postB = box(12, 12, 20).at(20, 0, 10).cut(cylinder(2, 24).at(20, 0, 10));

const aimAB = postA.faces({ facing: "+z" }).frame().toward(postB.faces({ facing: "+z" }).frame());
const strut = cylinder(2, 20).in(aimAB.at(0, 0, 10), "bottom");

const boss = box(10, 6, 4).in(frame(0, 0, 30).awayFrom([0, 0, 0], { up: "+y" }), "bottom");

const panel = box(40, 20, 6)
  .at(0, 40, 3)
  .cut(cylinder(2, 10).at(-12, 40, 3), box(9, 9, 10).at(12, 40, 3));
const panelTop = panel.faces({ facing: "+z" }).expect({ count: 1 }).frame();

const cap0 = box(16, 10, 4);
const cap = cap0.mate(cap0.face("-z"), panelTop, { gap: 0.5, turn: 90 });

const btn0 = box(8, 8, 4);
const button = btn0.mate(btn0.face("+z"), panelTop.over([12, 40, 0]), { flush: true });

const carrier = box(8, 8, 2).bought("Carrier");
const die = box(4, 4, 2).at(0, 0, 2).bought("Sensor die");
const sensor0 = group({ carrier, die }).anchor("top", die.face("+z"));
const sensor = sensor0.mate(sensor0.anchor("top"), panelTop.at(0, -18, 0), { flush: true, gap: 1 });

return {
  postA,
  postB,
  strut,
  boss,
  panel,
  cap,
  button,
  sensor,
  checks: [
    { clear: ["panel", "cap"], atLeast: 0.49 },
    { clear: ["panel", "button"], atLeast: 0.49 },
    { clear: ["postA", "strut"], atLeast: 1.0 },
    { clear: ["postB", "strut"], atLeast: 1.0 },
    { clear: ["panel", "sensor"], atLeast: 3.0 },
  ],
};
