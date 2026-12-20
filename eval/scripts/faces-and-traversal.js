// First-class face selector with face -> edge traversal: select the top planar
// face, verify count, traverse to its circular hole rim, and fillet only that rim.
const plate = box(40, 40, 10);
const hole = cylinder(4, 20).at(5, 0, 0);
const drilled = plate.cut(hole);
return drilled
  .faces({ facing: "+z", surface: "plane" })
  .expect({ count: 1 })
  .edges({ curve: "circle", role: "hole" })
  .expect({ count: 1 })
  .fillet(1.5);
