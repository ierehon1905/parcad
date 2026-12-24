// Pins as wide as the wall they would stand in.
const [lower, upper, pinA, pinB] = cylinder(20, 80).cut(cylinder(12, 90)).splitAt(0, { pins: { count: 2, across: 8, deep: 10 } });
return { lower, upper, pinA, pinB };
