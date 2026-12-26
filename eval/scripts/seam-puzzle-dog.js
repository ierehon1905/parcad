// A 200 mm sausage dog cut where the kernel's inset of the whole outline failed.
const thick = 8;
const frame = { viewBox: [0, 0, 410, 150], width: 200 };
const outline =
  "M20 60 C10 42 3 28 7 14 C9 7 18 7 19 15 C22 34 30 50 46 56 C70 52 100 54 130 56 L290 56" +
  " C306 56 312 50 316 40 C322 22 340 14 356 18 C368 21 376 30 392 34 C405 37 406 50 394 53" +
  " C378 57 360 58 352 62 C346 78 332 88 332 106 L332 126 C332 132 328 134 322 134 L306 134" +
  " C300 134 298 130 298 126 L298 112 C250 106 140 106 86 110 L86 126 C86 132 82 134 76 134" +
  " L58 134 C52 134 50 130 50 126 L48 110 C30 100 22 80 20 60 Z";
const dog = svgPath(outline, thick, frame).at(0, 0, thick / 2);
const [tail, head] = dog.splitAt(-42.439, { up: "x", seam: "puzzle" });
return { tail, head };
