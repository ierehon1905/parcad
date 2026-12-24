// Holes that a width alone does not describe, each with what a request says of
// it (docs/PERCEPTION.md §49): crush ribs along a magnet pocket, pimples on a
// bore's wall, a detent ring, a cross, an L, a pocket with a round floor and one
// whose floor rises, a bore that narrows on its way, and two whose mouths are on a ball or run over a
// ridge, so that no face is missing a loop for them.
const thick = 12;
const through = thick + 2;

const magnet = 10;
const rib_crown = 0.1;
const rib_radius = 0.25;
const pocket_deep = 8;
const crush_ribs = repeat(cylinder(rib_radius, pocket_deep), polar(3, magnet / 2 - rib_crown + rib_radius));
const ribbed_pocket = cylinder(magnet / 2, pocket_deep).cut(crush_ribs);

const pin = 8;
const pimple = 0.5;
const pimples = repeat(sphere(pimple), polar(6, pin / 2));

const detent = 0.4;
const detent_ring = torus(pin / 2, detent);

const arm_long = 12;
const arm_wide = 4;
const cross = box(arm_long, arm_wide, through).union(box(arm_wide, arm_long, through));

const leg = 5;
const l_wide = 12;
const l_tall = 13;
const l_hole = extrude([[0, 0], [l_wide, 0], [l_wide, leg], [leg, leg], [leg, l_tall], [0, l_tall]], through);

const magnet_seat = cylinder(magnet / 2, 6).union(sphere(magnet / 2).at(0, 0, -3));

const wide_end = 10;
const narrow_end = 8;
const narrowing = cone(narrow_end / 2, wide_end / 2, thick);

const plate = box(156, 30, thick)
  .at(18, 0, 0)
  .cut(
    ribbed_pocket.at(-48, 0, thick / 2 - pocket_deep / 2),
    cylinder(pin / 2, through).at(-28, 0, 0),
    cylinder(pin / 2, through).at(-10, 0, 0),
    cross.at(12, 0, 0),
    l_hole.at(34 - l_wide / 2, -l_tall / 2, 0),
    magnet_seat.at(56, 0, 3),
    narrowing.at(78, 0, 0),
  )
  .union(pimples.at(-28, 0, 0), detent_ring.at(-10, 0, 0));

const ball = sphere(12).cut(cylinder(pin / 2, 40)).at(0, 40, 0);

const nut_flats = 10;
const nut_corners = 11.547;
const ridge_to_ridge = 20;
const lens = extrude([[-20, 0], [0, -ridge_to_ridge / 2], [20, 0], [0, ridge_to_ridge / 2]], 30)
  .rotate("x", 90)
  .cut(ngon(6, nut_flats, 40, { across: "flats" }))
  .at(50, 45, 0);

const socket = 8;
const crown = 60;
const crown_top = 2.5;
const rising_floor = sphere(crown).at(0, 0, crown_top - crown);
const socketed = box(24, 24, thick)
  .cut(box(socket, socket, 2 * pocket_deep).at(0, 0, 1 + pocket_deep).cut(rising_floor))
  .at(90, 45, 0);

return {
  plate,
  ball,
  lens,
  socketed,
  checks: [
    { holes: { diameter: magnet, bar: magnet - 2 * rib_crown, through: false, at: [[-48, 0]] } },
    { holes: { diameter: pin, bar: pin - 2 * detent, count: 1, through: true, at: [[-10, 0]] }, why: "the pimpled bore is Ø8 too, and is another hole" },
    { holes: { across: [arm_long, arm_long], bar: arm_wide * Math.SQRT2, count: 1, through: true, at: [[12, 0]] } },
    { holes: { across: [l_wide, l_tall], count: 1, through: true, at: [[34, 0]] } },
    { holes: { across: [nut_flats, nut_corners], count: 1, through: true, at: [[50, 45]] } },
    { holes: { across: [socket, socket], bar: socket, count: 1, through: false, at: [[90, 45]] } },
  ],
};
