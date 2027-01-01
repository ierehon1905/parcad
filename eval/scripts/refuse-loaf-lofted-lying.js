// A loaf lying along X, stacked from plan outlines up Z the way a small model
// writes it. Its bulge is refused, and the refusal must give the call that lays
// the loaf's one slice along the same axis.
const plan = (length, width) => [
  [-length / 2, -width / 2],
  [length / 2, -width / 2],
  [length / 2, width / 2],
  [-length / 2, width / 2],
];
return loft(
  [
    { z: 0, outline: plan(90, 40) },
    { z: 15, outline: plan(90, 40) },
    { z: 28, outline: plan(90, 42) },
    { z: 42, outline: plan(90, 16) },
  ],
  { smooth: true },
).tag("loaf");
