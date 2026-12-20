// A 50° knife edge 10 mm high in a block 7 mm high of another colour: carried to past its middle, and bare above.
const reach = 10;
const half = reach * Math.tan(25 * Math.PI / 180);
const blade = extrude([[0, 0], [reach, -half], [reach, half]], 10).at(0, 0, 5);
const round = box(20, 20, 7).at(0, 0, 3.5).cut(blade);
return { art: printedTogether({ blade, round }) };
