// Screw-top jar: a jar with a threaded neck and its cap, printed as two parts,
// in three heights. The neck and the cap rise with the body and nothing else of
// them changes, so one cap fits every jar, which the sameInEvery check holds.
//
// The thread is modelled, not drawn as a tap drill: M40 × 3 (ISO 261 fine)
// with the ISO 68-1 basic profile, `threadedRod` on the neck and
// `threadedHole` in the cap, each given the same radial clearance so the pair
// turns freely off the printer.
//
// A thread and its mate only fit in phase. Both functions put the tooth on +X
// at z = 0 of their own frame; the neck's frame is 3 mm over the body and the
// cap's cutter's 1, two millimetres, or 2/3 of a pitch, lower. Turning the
// cutter 360° × 2/3 = 240° backwards — the same as 120° forwards — puts it
// back in phase, and `between_bodies` reads the flank gap:
// clearance · (2/√3) / √(4/3 + (P / 2πr)²), 0.2499 mm at the cap's crest.
//
// The neck's top is turned down by a 45° lead-in, as a bought screw's end is.
// Cut square, a thread ends in a feather: the tooth's 30° lower flank meets the
// flat top at nothing, all the way round the last turn, and no nozzle lays it.
// The cone takes the tooth away before the top reaches it, so the sharpest
// corner left there is 75°, and it guides the cap on.
//
// As it opens, the jar is a Ø50 × 45 body with a 2 mm wall and floor, the neck's 7.5 mm of thread
// above it, and a Ø34 bore through the neck. Cap: Ø48 × 12, the thread cut
// 10 mm up into it from its open face, 2 mm of roof above.
//
// A horizontal slice of a thread has the same area at every height, so any
// length L of one is π r1² L + 2π L / P · ∫ r w(r) dr, w the tooth's width:
// 8369.020 mm³ for the neck's 7.5 mm above the body and 11758.317 mm³ for the
// cap's 10 mm of cutter. The lead-in takes 2π · ∫ r (r − 18) f(r) dr from 18 to
// the crest, f = 1 inside the root and w / P in the tooth: 64.036 mm³. Jar:
// 88357.293 + 8369.020 − 64.036 − 68138.003 (cavity) − 8625.243 (bore, 43 to
// 52.5) = 19899.032 mm³. Cap: 21714.688 − 11758.317 = 9956.371 mm³. The
// exact solids read 19899.019 and 9956.381.
const jarSize = partParams(
  { height: 45 },
  { variants: { usual: {}, low: { height: 25 }, tall: { height: 80 } } },
);
const neck = { diameter: 40, pitch: 3 };
const play = 0.25; // clearance on each part, radially; tune it on the printer
const bodyR = 25;
const bodyH = jarSize.height;
const wall = 2;
const floor = 2;
const neckLength = 9;
const neckZ = bodyH + 3; // 9 mm of thread about it, the lowest 1.5 inside the body
const neckTop = neckZ + neckLength / 2;
const landR = 18; // the flat left at the neck's top, just inside the thread's 18.126 root
const leadIn = 2; // past the 19.75 crest, so the whole tooth is tapered
const over = 1; // the cutter's reach past the neck's top
const boreR = 17;
const capR = 24;
const capBottom = bodyH + 1;
const capHeight = 12;
const capDepth = 10;

// Everything outside a 45° cone that meets the neck's top at landR.
const leadInCut = revolve([
  [landR - over, neckTop + over],
  [landR + leadIn, neckTop + over],
  [landR + leadIn, neckTop - leadIn],
]);
const neckThread = threadedRod(neck, neckLength, { clearance: play })
  .at(0, 0, neckZ)
  .cut(leadInCut);

const jar = cylinder(bodyR, bodyH)
  .at(0, 0, bodyH / 2)
  .union(neckThread)
  // The bore first, from past the neck's top down into where the cavity will
  // be, so the cavity's cut opens into it rather than sealing a void.
  .cut(cylinder(boreR, 13).at(0, 0, bodyH + 3.5))
  .cut(cylinder(bodyR - wall, bodyH - floor - wall).at(0, 0, floor + (bodyH - floor - wall) / 2))
  .tag("jar");

const cap = cylinder(capR, capHeight)
  .at(0, 0, capBottom + capHeight / 2)
  .cut(
    threadedHole(neck, capDepth, { clearance: play })
      .rotate("x", 180) // enter from below, going up
      .rotate("z", 120) // back in phase with the neck; see above
      .at(0, 0, capBottom),
  )
  .tag("cap");

return {
  bodies: { jar, cap },
  checks: [
    { clear: ["jar", "cap"], atLeast: 0.2, why: "the threads must turn without binding" },
    { sameInEvery: "cap", why: "one cap fits every jar" },
  ],
};
