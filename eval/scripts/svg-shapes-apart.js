// Shapes whose boxes overlap though the shapes do not, the way drawn art is laid out. One unit is 1 mm, 1 mm thick:
// red 100π = 314.159 (a circle) and blue 12.5 (a triangle in the corner of the circle's box, clear of it);
// orange 72 (a 20 x 6 pill, 84 + 9π, less the 12 + 9π that the yellow pill beside it covers) and yellow 84 + 9π = 112.274;
// white 36π = 113.097, with a black square wholly under it that leaves no body.
const drawing = `<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg">
  <circle cx="15" cy="15" r="10" fill="red"/>
  <path d="M24 29 L29 24 L29 29 Z" fill="blue"/>
  <rect x="10" y="30" width="20" height="6" rx="3" fill="orange"/>
  <rect x="22" y="30" width="20" height="6" rx="3" fill="yellow"/>
  <rect x="43" y="10" width="4" height="4" fill="black"/>
  <circle cx="45" cy="12" r="6" fill="white"/>
</svg>`;
return { art: printedTogether(svg(drawing, 1)) };
