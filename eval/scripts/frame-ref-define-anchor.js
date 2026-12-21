// Op::DefineAnchor on post-boolean faces, propagation through translate and
// Op::Place(MateFrame), floor.over(otherFrame) projection, and measured anchors.
const raw = box(40, 30, 14)
  .in(frame(), "bottom")
  .cut(box(32, 22, 10).at(0, 0, 10).tag("pocket"));
raw.anchor("floor", raw.faces({ on: "pocket", facing: "+z" }).expect({ count: 1 }).frame());
raw.anchor("rim", raw.faces({ facing: "+z", at: { z: "max" } }).expect({ count: 1 }).frame());

const moved = raw.at(10, -5, 0);

const lidRaw = union(
  box(40, 30, 3).in(frame(), "bottom"),
  box(31.2, 21.2, 3).in(frame(0, 0, -3), "bottom"),
);
lidRaw.anchor("seat", lidRaw.faces({ facing: "-z", at: { z: "max" } }).expect({ count: 1 }).frame());
lidRaw.anchor("top", lidRaw.faces({ facing: "+z", at: { z: "max" } }).expect({ count: 1 }).frame());

const lidSeated = lidRaw.mate(lidRaw.anchor("seat"), moved.anchor("rim").at(0, 0, 0.2));
const knob = cylinder(4, 5).in(lidSeated.anchor("top"), "bottom");
const pin = cylinder(2, 4).in(moved.anchor("floor").over(lidSeated.anchor("top").at(6, 0)), "bottom");

return {
  housing: moved.union(pin),
  lid: lidSeated.union(knob),
};
