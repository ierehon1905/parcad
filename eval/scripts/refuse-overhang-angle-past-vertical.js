// An overhang angle of 120 from the bed is past a vertical wall: no face
// leans that far, so nothing it would measure means anything. The refusal
// says what the angle is measured from and how to convert a slicer's
// number measured from the vertical.
brief({ overhangFromBedDeg: 120 });
return box(20, 20, 10);
