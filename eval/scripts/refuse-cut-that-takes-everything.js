// A cutter larger than the plate it was meant to pocket: nothing is left.
// Refused at the cut, naming its line, rather than as a part with no faces.
const plate = box(40, 30, 4);
const pocket = box(50, 40, 10);
return plate.cut(pocket);
