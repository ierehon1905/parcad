// A Ø10 port drilled into a Ø8 bore and stopping exactly at the bore's lowest
// line, z = -4, so its flat floor is tangent to the bore's wall. The cut
// builds; a 1 mm lead-in on the port's rim, 25 mm above, comes back from
// OpenCASCADE with a port wall its own checker refuses. A floor at z = -4.1,
// or one at z = -3.9, builds.
const block = box(80, 50, 40);
const bore = cylinder(4, 96).rotate("y", 90).tag("bore");
const port = cylinder(5, 50).at(-22, 0, 21).tag("port");
return block.cut(bore, port)
  .edges({ curve: "circle", role: "hole", at: { z: "max" } })
  .chamfer(1)
  .tag("lead_in");
