// A drawing of three colours: a 100 x 50 black field, a white circle of radius 10 stretched by
// scale(2 1) into a 20 x 10 ellipse, and a green triangle mirrored by scale(-1 1) and coloured
// through a <style> class. One unit is 1 mm and every layer is 1 mm thick, so each volume is an area:
// white 200π = 628.319, green 200 (the triangle (0,-10) (15,10) (-5,10)), black 5000 less both = 4171.681.
const drawing = `<svg viewBox="0 0 100 50" xmlns="http://www.w3.org/2000/svg">
  <style>.cls-1 { fill: #3cb043; }</style>
  <rect width="100" height="50" fill="#202020"/>
  <g transform="translate(25 25) scale(2 1)"><circle r="10" fill="white"/></g>
  <g transform="translate(75 25) scale(-1 1)"><polygon class="cls-1" points="0,-10 15,10 -5,10"/></g>
</svg>`;
return { art: printedTogether(svg(drawing, 1)) };
