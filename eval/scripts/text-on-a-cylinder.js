// "I", a plain rectangle, engraved 0.6 mm into a cylinder of radius 20 by radial projection.
return cylinder(20, 30).cut(text("I", 10, 1.2, { on: { cylinder: 20 } }));
