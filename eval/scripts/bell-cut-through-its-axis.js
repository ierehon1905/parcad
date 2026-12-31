// Half of a hollow bell. The inner wall is an offset of the spline the bell is
// turned from, and the cut runs through its tip, where that offset has a pole.
const RIM_RADIUS = 24;
const HEIGHT = 30;
const WALL = 1;
const shoulder = { spline: [[20, 14]], start: [0, 1], end: [-1, 0] };
const solidBell = revolve([[0, 0], [RIM_RADIUS, 0], shoulder, [0, HEIGHT]]);
const bell = solidBell.shell(WALL, { open: solidBell.faces({ facing: "-z" }) });
const frontHalf = box(60, 60, 120).at(0, -30, 0);
return bell.cut(frontHalf);
