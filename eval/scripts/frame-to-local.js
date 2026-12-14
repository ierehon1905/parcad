// A 12° deck placed through its inverse: a standoff square to the deck rises from the plate to a sensor
// given in world mm (toLocal), and an upright pilot hole crosses a boss's axis at a world height (reach).
const deckHeight = 20;
const deck = frame(0, 0, deckHeight).tilt(12, "-y");
const plateThickness = 3;
const plate = box(60, 80, plateThickness).in(deck, "bottom");

// the boss hangs square under the deck, 30 up its slope
const bossSeat = deck.at(0, 30);
const boss = cylinder(4, 25).in(bossSeat.flip(), "bottom");

// the sensor's place on the deck and its height above it, from its world point
const sensor = [10, -5, 33];
const [sensorU, sensorV, sensorW] = deck.toLocal(sensor);
const standoffFoot = deck.at(sensorU, sensorV, plateThickness);
const standoff = cylinder(3, sensorW - plateThickness).in(standoffFoot, "bottom").tag("standoff");

// a screw from below, upright, meets the boss's axis 12 mm above the bed
const pilotHeight = 12;
const crossing = bossSeat.reach("z", { z: pilotHeight }).origin;
const pilot = cylinder(1.25, 20).at(crossing[0], crossing[1], 10).tag("pilot");

return plate.union(boss, standoff).cut(pilot);
