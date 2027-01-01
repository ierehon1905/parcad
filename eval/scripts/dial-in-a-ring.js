// A fluted dial that turns inside a ring of fluted posts, off centre by 2.6 mm:
// 112 motion pairs, about 12 s of sweeping on an M4 Pro. See
// eval/field/a-bigger-dial-in-the-ring.md.
const POSTS = 16;
const RING_R = 60;
const PLATE = 4;
const DIAL_R = 44;
const OFF_CENTRE = 2.6;
const fluted = (r, h, flutes, fluteR) => {
  let body = cylinder(r, h);
  for (let i = 0; i < flutes; i++) {
    const a = (i / flutes) * 2 * Math.PI;
    body = body.cut(cylinder(fluteR, h + 2).at(r * Math.cos(a), r * Math.sin(a), 0));
  }
  return body;
};
const bodies = { base: cylinder(RING_R + 14, PLATE).at(0, 0, PLATE / 2) };
bodies.dial = fluted(DIAL_R, 10, 24, 3).at(-OFF_CENTRE, 0, PLATE + 6);
const posts = [];
for (let i = 0; i < POSTS; i++) {
  const a = (i / POSTS) * 2 * Math.PI;
  const name = "post" + i;
  posts.push(name);
  bodies[name] = fluted(6, 12, 9, 1.2).at(RING_R * Math.cos(a), RING_R * Math.sin(a), PLATE + 6);
}
const turn = { body: "dial", about: "z", at: [0, 0, 0], degrees: [0, 360] };
return { bodies, checks: [{ turns: turn, clearOf: posts, atLeast: 2 }] };
