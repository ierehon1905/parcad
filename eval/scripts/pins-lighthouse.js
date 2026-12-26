// A lighthouse too tall for the printer: flat halves on two loose pins, the same number in both cut faces.
const wall = [[0, 0], [26, 0], [26, 7], [22, 9], [15, 115], [19, 119], [19, 123], [12, 124], [12, 145], [16, 147], [7, 161], [0, 167]];
const [lower, upper, pinA, pinB] = revolve(wall).splitAt(75, { pins: 2, mark: true });
return { lower, upper, pinA, pinB };
