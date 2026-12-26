// A pendant lamp: a black dome lined with gold, pierced on one side by holes in a sunflower spiral.
const RADIUS = 60;
const SHELL = 2;
const LINER = 1;
const LINER_GAP = 0.1; // air between the dome and its lining, so the lining slides in
const LINER_RADIUS = RADIUS - SHELL - LINER_GAP;
const MOUTH = -34; // height of the open rim
const HOLES = 60;
const GOLDEN_ANGLE = 137.50776;
const STEP = 4.3; // degrees: the n-th hole stands STEP * sqrt(n) off the middle of the area
const AREA_LEAN = 76; // degrees from the top of the dome to the middle of the area

const belowTheMouth = box(200, 200, 100).at(0, 0, MOUTH - 50);

const holes = [];
for (let n = 0; n < HOLES; n++) {
  const off = STEP * Math.sqrt(n + 0.5);
  const width = 3.4 + 1.8 * Math.sin((Math.PI * n) / HOLES);
  holes.push(
    cone(width / 2, width / 2 + 0.55, 12)
      .at(0, 0, RADIUS - (SHELL + LINER) / 2)
      .rotate("y", off)
      .rotate("z", n * GOLDEN_ANGLE)
      .rotate("x", AREA_LEAN),
  );
}

const dome = sphere(RADIUS).cut(sphere(RADIUS - SHELL), belowTheMouth, ...holes).tag("dome");
const liner = sphere(LINER_RADIUS).cut(sphere(LINER_RADIUS - LINER), belowTheMouth, ...holes).tag("liner");
const cap = revolve([
  [0, 59.5],
  [13, 58.6],
  { at: [13, 62], round: 1.2 },
  { at: [7, 66], round: 2.5 },
  { at: [7, 78], round: 1.5 },
  { at: [3, 81], round: 1 },
  [3, 84],
  [0, 84],
]).cut(sphere(RADIUS)).tag("cap");

return {
  dome: dome.material({ color: "#101216", roughness: 0.35 }),
  liner: liner.material({ color: "#f0b24a", metalness: 1, roughness: 0.3 }),
  cap: cap.material({ color: "#d9a24a", metalness: 1, roughness: 0.22 }),
};
