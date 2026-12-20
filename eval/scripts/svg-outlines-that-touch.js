// The three things in drawn art that used to stop a build, each at 1 mm thick, one unit to the mm, with its area in closed form.
// A beak ending on a ring's rim: blue circle 25π = 78.540 less the dark beak's share of it; gold behind both.
// Two red halves meeting at one point, 50 + 50 = 100: no solid closes there, so they are parted by some 0.02 mm.
// A green corner whose straight edges run into its arc at no angle, 100 - 25π = 21.460, less two tips thinner than 0.02 mm.
// An orange and a violet field whose shared wave was drawn twice, 0.004 mm apart: 100 each, meeting along one border.
const drawing = `<svg viewBox="0 0 80 40" xmlns="http://www.w3.org/2000/svg">
  <rect x="0" y="0" width="24" height="20" fill="gold"/>
  <circle cx="12" cy="10" r="5" fill="blue"/>
  <path d="M12 15 L2 10 L2 16 Z" fill="#222222"/>
  <path d="M30 0 L40 5 L30 10 Z" fill="red"/>
  <path d="M50 0 L50 10 L40 5 Z" fill="red"/>
  <path d="M56 10 L56 0 L66 0 A10 10 0 0 0 56 10 Z" fill="green"/>
  <path d="M0 24 H10 C13 28 7 30 10 34 H0 Z" fill="orange"/>
  <path d="M10.004 24 H20 V34.004 H10 C7 30 13 28.004 10.004 24 Z" fill="violet"/>
</svg>`;
return { art: printedTogether(svg(drawing, 1)) };
