// Two M3 cap screws from below, printed as drawn: each head's Ø6.5 pocket is
// 3.5 mm deep in the face on the bed, with the Ø3.4 hole in its roof. `on`
// names one screw's cutter, so only that roof is stepped; the other is left
// as drawn and still hangs.
const plateHeight = 8;
const plate = box(40, 20, plateHeight).at(0, 0, plateHeight / 2).tag("plate");
const headPocket = (x) => cylinder(3.25, 3.5).at(x, 0, 1.75);
const shankHole = (x) => cylinder(1.7, 10).at(x, 0, 4);
const screw = (x, name) => union(headPocket(x), shankHole(x)).tag(name);
return plate.cut(screw(-10, "stepped_screw"), screw(10, "round_screw")).bridgeHoles({ on: "stepped_screw" });
