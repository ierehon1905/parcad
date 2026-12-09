// A three-lobed body lofted smooth through fitted outlines, with a turned cap
// sunk into its top. The cap's rim lands on the loft's fitted surface.
const outline = (radius, turnDeg) => [{
  fit: Array.from({ length: 90 }, (_, i) => {
    const a = (i / 90) * 2 * Math.PI;
    const r = radius * (1 + 0.14 * Math.cos(3 * (a - (turnDeg * Math.PI) / 180)));
    return [r * Math.cos(a), r * Math.sin(a)];
  }),
  tolerance: 0.02,
}];

const body = loft(
  [
    { z: 0, outline: outline(28, 0) },
    { z: 30, outline: outline(20, 30) },
    { z: 60, outline: outline(22, 60) },
  ],
  { smooth: true },
).tag("body");

const cap = revolve([[0, 58], [8, 58], [8, 63], [13, 68], [13, 70], { through: [9.2, 76] }, [0, 78]]).tag("cap");

return union(body, cap);
