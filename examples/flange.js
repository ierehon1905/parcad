// A raised-face slip-on pipe flange: ASME B16.5-2003, class 150, NPS 2, from
// the metric tables. All millimetres.
//
// The standard is sold, so the numbers come from published copies of its tables,
// each one from two copies that agree. OD 150, thickness 17.5, hub 78, 24 through
// the hub. Bore 61.9, which a 60.3 pipe slips into. Raised face 92.1 across, from
// copies that name no edition, and 2 high. Four 3/4 inch bolt holes on a 120.7
// circle straddle the centrelines, which is the part people get wrong: they sit
// at 45°, not at 0°.
//
// Since 2003 the thickness leaves the raised face out, and the length through the
// hub is shorter by the same 1/16 inch. Older inch charts print 6.00, 0.75 and
// 1.00 (152.4, 19.1, 25.4), so take every number from one edition.
//
// The 3 mm hub radius and the 1.5 mm chamfers are ours; no copy we read prints them.
//
// The real one is forged and turned. Printed as drawn, hub up, the raised face
// holds the plate 2 mm off the bed, so it needs supports.
//
// `polar()` is the rotational counterpart to `grid()`, and `straddle` is the
// convention itself: the holes sit half a step off the centrelines. Written as
// arithmetic it was a `+ 0.5` nobody could check against a drawing.

const od = 150;
const thickness = 17.5;         // flange face to the back of the plate
const bore = 61.9;
const hubOd = 78;
const throughHub = 24;          // flange face to the top of the hub
const raisedFaceOd = 92.1;      // where the gasket seats
const raisedFaceHeight = 2;
const boltCircle = 120.7;
const boltDia = 19.1;           // 3/4 inch
const bolts = 4;

// The flange plate straddles z = 0. The hub grows up off its back, and the
// raised face stands down off its flange face, which is at z = -thickness / 2.
const plate = cylinder(od / 2, thickness).tag("plate");

// The hub is modelled buried to the plate's mid-plane rather than standing on
// its top. Two coaxial cylinders that meet exactly on a face cannot be
// blended — the kernel refuses at any radius, including 1 mm — and an
// overlap is both the fix and what a forging actually is. See docs/DSL_GAPS.md.
const hubTop = throughHub - thickness / 2;
const hub = cylinder(hubOd / 2, hubTop)
  .at(0, 0, hubTop / 2)
  .tag("hub");

// A small blend at the hub root: a sharp internal corner there is a stress
// riser, and every real forging has a radius at it.
const blank = union(plate, hub, { blend: 3 });

// The raised face is buried the same way, and joined after the blend: joined in
// the same union, its own step would be blended too, and a 3 mm round does not
// fit under a 2 mm step.
const raisedFaceDepth = thickness / 2 + raisedFaceHeight;
const raisedFace = cylinder(raisedFaceOd / 2, raisedFaceDepth)
  .at(0, 0, -raisedFaceDepth / 2)
  .tag("raised_face");

const body = union(blank, raisedFace).tag("body");

// Overlength on purpose. A cutting tool that ends exactly on a face leaves a
// zero-thickness sliver that booleans handle badly — extend it past both ends.
const throughBore = cylinder(bore / 2, throughHub * 4).tag("bore");

const boltHoles = polar(bolts, boltCircle / 2, { straddle: true });

// One tagged cut, not two. `generatedBy` names a single operation, so bore and
// bolt holes have to be drilled by the same node for one selector to reach all
// five rims: split the cut in two and the count below refuses what is left.
const drilled = body
  .cut(throughBore, repeat(cylinder(boltDia / 2, thickness * 4), boltHoles))
  .tag("drilled");

// Break the five rims on the gasket side. They lie at two heights, the bore's on
// the raised face and the bolts' 2 mm behind it, so `at: { z: "min" }` finds one.
// `generatedBy` finds the ten rims the cut made and no outside edge, and
// `adjacentTo` keeps the five on this side. `curve` and `role` drop nothing more
// here: they say what is meant, so a later edit that breaks it fails the count.
return drilled
  .edges({
    generatedBy: "drilled",
    curve: "circle",
    role: "hole",
    adjacentTo: { faceNormal: "-z" },
  })
  .expect({ count: 5 })
  .chamfer(1.5)
  .tag("gasket_side_breaks");
