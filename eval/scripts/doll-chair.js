// A doll's chair drawn as one body: a 40 x 40 x 5 seat on four Ø6 x 35
// legs, and a back 5 thick rising 40 over the seat along its rear edge.
// Printed as drawn the seat's underside is a ceiling on four legs.
const leg = (x, y) => cylinder(3, 35).at(x, y, 17.5).tag("leg");
const seat = box(40, 40, 5).at(0, 0, 37.5).tag("seat");
const back = box(40, 5, 40).at(0, 17.5, 60).tag("back");
const chair = union(seat, back, leg(-16, -16), leg(16, -16), leg(-16, 16), leg(16, 16));
return chair;
