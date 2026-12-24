// One plate, a hole of each section a request names by its widths, each
// written as a check in the request's numbers (docs/PERCEPTION.md §49). What
// no check reads is left for the reply to name: the cross, whose arms let a
// bar half its width in, and the second Ø4.4 hole, which has no pin in it.
const thick = 10;
const through = thick + 2;

const d_shaft = 6;
const d_flat = 5.5;
const d_bore = cylinder(d_shaft / 2, through).cut(box(10, 10, through).at(0, d_flat - d_shaft / 2 + 5, 0));

const nut_flats = 10;
const nut = ngon(6, nut_flats, through, { across: "flats" });

const slot_wide = 5;
const slot_long = 20;
const slot_end = (y) => cylinder(slot_wide / 2, through).at(0, y, 0);
const slot_reach = (slot_long - slot_wide) / 2;
const slot = box(slot_wide, 2 * slot_reach, through).union(slot_end(slot_reach), slot_end(-slot_reach));

const pocket_side = 8;
const pocket_deep = 4;
const pocket = box(pocket_side, pocket_side, pocket_deep + 1).at(0, 0, thick / 2 - pocket_deep / 2 + 0.5);

const keyed_shaft = 10;
const key_wide = 3;
const key_top = 6.4;
const keyed = cylinder(keyed_shaft / 2, through).union(box(key_wide, key_top, through).at(0, key_top / 2, 0));

const cross = box(9, 3, through).union(box(3, 9, through));

const pin_shaft = 4;
const pin_gap = 0.4;
const pin_hole = cylinder((pin_shaft + pin_gap) / 2, through);
const mark = box(6, 2, 1).at(0, 14, thick / 2 + 0.1);

const plate = box(150, 40, thick).cut(
  d_bore.at(-60, 0, 0),
  nut.at(-42, 0, 0),
  slot.at(-26, 0, 0),
  pocket.at(-10, 0, 0),
  keyed.at(8, 0, 0),
  cross.at(26, 0, 0),
  pin_hole.at(42, 0, 0),
  pin_hole.at(58, 0, 0),
  mark,
);
const pin = cylinder(pin_shaft / 2, 20).at(42, 0, 0);

return {
  plate,
  pin,
  checks: [
    { holes: { across: [d_flat, d_shaft], count: 1, through: true, at: [[-60, 0]] } },
    { holes: { across: [nut_flats, 11.547], count: 1, through: true, at: [[-42, 0]] } },
    { holes: { across: [slot_long, slot_wide], count: 1, through: true, at: [[-26, 0]] } },
    { holes: { across: [pocket_side, pocket_side], count: 1, through: false, at: [[-10, 0]] } },
    { holes: { across: [keyed_shaft, keyed_shaft / 2 + key_top], count: 1, through: true, at: [[8, 0]] } },
    { clear: ["plate", "pin"], atLeast: 0.19 },
    { holes: { diameter: d_shaft }, why: "a D-bore asked for as a round hole" },
  ],
};
