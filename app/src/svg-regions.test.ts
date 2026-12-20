import { describe, expect, test } from "bun:test";
import { type Contour, type Curve, type PaintedShape, type Point, paintedRegions } from "./svg-regions";

const polygon = (...corners: Point[]): Curve[] => corners.map((from, k) => ({ kind: "line", from, to: corners[(k + 1) % corners.length] }));
const rectangle = (x: number, y: number, w: number, h: number) => polygon([x, y], [x + w, y], [x + w, y + h], [x, y + h]);
const arc = (centre: Point, radius: number, start: number, sweep: number): Curve => ({ kind: "ellipse", centre, u: [radius, 0], v: [0, radius], start, sweep });
const circle = (x: number, y: number, radius: number): Curve[] => [arc([x, y], radius, 0, Math.PI), arc([x, y], radius, Math.PI, Math.PI)];
const painted = (color: string, ...outlines: Curve[][]): PaintedShape => ({ color, fillRule: "nonzero", outlines });

/** A contour as chords, read from the entries the kernel is given. */
function chords({ entries }: Contour): Point[] {
  const corner = (k: number) => entries[(k + entries.length) % entries.length] as Point;
  return entries.flatMap((entry, k): Point[] => {
    if (Array.isArray(entry)) return [entry];
    const steps = Array.from({ length: 63 }, (_, i) => (i + 1) / 64);
    if ("bezier" in entry) {
      return steps.map((t) => {
        let row = [corner(k - 1), ...entry.bezier, corner(k + 1)];
        while (row.length > 1) row = row.slice(1).map((p, i): Point => [row[i][0] + (p[0] - row[i][0]) * t, row[i][1] + (p[1] - row[i][1]) * t]);
        return row[0];
      });
    }
    const [a, m, b] = [corner(k - 1), entry.through, corner(k + 1)];
    const d = 2 * (a[0] * (m[1] - b[1]) + m[0] * (b[1] - a[1]) + b[0] * (a[1] - m[1]));
    const square = (p: Point) => p[0] ** 2 + p[1] ** 2;
    const x = (square(a) * (m[1] - b[1]) + square(m) * (b[1] - a[1]) + square(b) * (a[1] - m[1])) / d;
    const y = (square(a) * (b[0] - m[0]) + square(m) * (a[0] - b[0]) + square(b) * (m[0] - a[0])) / d;
    const full = 2 * Math.PI;
    const angle = (p: Point) => Math.atan2(p[1] - y, p[0] - x);
    const turn = (from: number, to: number) => (((to - from) % full) + full) % full;
    const ccw = turn(angle(a), angle(m)) < turn(angle(a), angle(b));
    const sweep = ccw ? turn(angle(a), angle(b)) : turn(angle(a), angle(b)) - full;
    return steps.map((t): Point => [x + Math.hypot(a[0] - x, a[1] - y) * Math.cos(angle(a) + sweep * t), y + Math.hypot(a[0] - x, a[1] - y) * Math.sin(angle(a) + sweep * t)]);
  });
}
const signedArea = (points: Point[]) => points.reduce((sum, [x, y], k) => sum + x * points[(k + 1) % points.length][1] - points[(k + 1) % points.length][0] * y, 0) / 2;
const areas = (shapes: PaintedShape[]) => Object.fromEntries([...paintedRegions(shapes)].map(([color, contours]) => [color, contours.reduce((sum, contour) => sum + signedArea(chords(contour)), 0)]));
const winding = (points: Point[], [x, y]: Point) =>
  points.reduce((w, [ax, ay], k) => {
    const [bx, by] = points[(k + 1) % points.length];
    return ay > y === by > y || x >= ax + ((bx - ax) * (y - ay)) / (by - ay) ? w : w + (by > ay ? 1 : -1);
  }, 0);

describe("paintedRegions", () => {
  test("a covered shape keeps what shows of it, exactly, and its neighbour is the other side of one border", () => {
    const found = paintedRegions([painted("red", circle(0, 0, 10)), painted("blue", rectangle(0, -20, 20, 40))]);
    expect(signedArea(chords(found.get("red")![0]))).toBeCloseTo(50 * Math.PI, 1);
    expect(found.get("red")![0].entries.filter((entry) => "through" in entry)).toHaveLength(2);
    expect(areas([painted("red", circle(0, 0, 10)), painted("blue", rectangle(0, -20, 20, 40))]).blue).toBeCloseTo(800, 6);
  });

  test("an outline drawn twice, microns apart, is one border", () => {
    const wave = (offset: number): Curve => ({ kind: "bezier", points: [[10 + offset, 0], [13, 4 + offset], [7, 6], [10, 10 + offset]] });
    const back = (offset: number): Curve => ({ kind: "bezier", points: [[10, 10 + offset], [7, 6], [13, 4 + offset], [10 + offset, 0]] });
    const left: Curve[] = [{ kind: "line", from: [0, 0], to: [10, 0] }, wave(0), { kind: "line", from: [10, 10], to: [0, 10] }, { kind: "line", from: [0, 10], to: [0, 0] }];
    const right: Curve[] = [{ kind: "line", from: [10.004, 0], to: [20, 0] }, { kind: "line", from: [20, 0], to: [20, 10.004] }, { kind: "line", from: [20, 10.004], to: [10, 10.004] }, back(0.004)];
    const found = paintedRegions([painted("red", left), painted("blue", right)]);
    const border = (color: string) => found.get(color)!.flatMap(chords).filter(([x, y]) => x > 6 && x < 14 && y > 1 && y < 9);
    expect(found.size).toBe(2);
    const blue = border("blue");
    for (const p of border("red")) expect(Math.min(...blue.map((q) => Math.hypot(p[0] - q[0], p[1] - q[1])))).toBeLessThan(1e-9);
  });

  test("two colours whose edges run on in one line past a shared corner keep all their area", () => {
    // Fluent's chopstick: the handle's side carries on along the tip's, turning by 0.00002 rad at the corner between them.
    const at = (x: number, y: number): Point => [(x - 16) * 2.4375, (16 - y) * 2.4375];
    const tip = polygon(at(14.0431, 8.09876), at(14.0943, 8.16844), at(8.71359, 29.3538), at(7.02359, 28.9338), at(11.7416, 7.75166), at(11.8175, 7.71399));
    const handle = polygon(at(12.8036, 2.98384), at(11.7416, 7.75172), at(14.0943, 8.1685), at(15.2536, 3.60384));
    const found = areas([painted("red", tip), painted("black", handle)]);
    expect(Math.abs(found.red - Math.abs(signedArea(chords({ entries: tip.flatMap(edgeEntries), depth: 0, solid: true }))))).toBeLessThan(1);
    expect(Math.abs(found.black - Math.abs(signedArea(chords({ entries: handle.flatMap(edgeEntries), depth: 0, solid: true }))))).toBeLessThan(1);
  });

  test("a colour that touches itself at a point is parted there", () => {
    const bow = paintedRegions([painted("red", polygon([0, 0], [10, 5], [0, 10]), polygon([20, 0], [20, 10], [10, 5]))]).get("red")!;
    expect(bow).toHaveLength(2);
    const [left, right] = bow.map(chords);
    expect(Math.min(...right.map(([x]) => x)) - Math.max(...left.map(([x]) => x))).toBeGreaterThan(0.015);
    expect(signedArea(left) + signedArea(right)).toBeCloseTo(100, 2);
  });

  test("a tip of no angle is squared off where it is 0.02 mm wide", () => {
    const corner: Curve[] = [{ kind: "line", from: [0, 10], to: [0, 0] }, { kind: "line", from: [0, 0], to: [10, 0] }, arc([10, 10], 10, 1.5 * Math.PI, -Math.PI / 2)];
    const [contour] = paintedRegions([painted("red", corner)]).get("red")!;
    expect(signedArea(chords(contour))).toBeCloseTo(100 - 25 * Math.PI - 0.016, 1);
    expect(Math.max(...chords(contour).map(([x]) => x))).toBeLessThan(9.6);
  });

  test("a crescent of two circles that touch is squared off at its horns", () => {
    const [moon] = paintedRegions([painted("red", circle(0, 0, 10)), painted("blue", circle(2, 0, 8))]).get("red")!;
    // A border is moved by 0.01 mm at most, all the way round the two circles.
    expect(Math.abs(signedArea(chords(moon)) - 36 * Math.PI)).toBeLessThan(0.01 * 36 * Math.PI);
    expect(Math.max(...chords(moon).map(([x]) => x))).toBeLessThan(9.99);
  });

  test("a hidden colour is left out, and so is a seam too thin to lay", () => {
    expect([...paintedRegions([painted("red", rectangle(1, 1, 4, 4)), painted("blue", rectangle(0, 0, 3, 9)), painted("green", rectangle(3, 0, 4, 9))]).keys()]).toEqual(["blue", "green"]);
    expect([...paintedRegions([painted("red", rectangle(0, 0, 10, 10)), painted("blue", rectangle(0, 0, 9.97, 10))]).keys()]).toEqual(["blue"]);
  });

  test("random drawings on a coarse grid, where borders coincide everywhere, show what a painter shows", () => {
    let seed = 7;
    const random = (n: number) => ((seed = (seed * 48271) % 2147483647) / 2147483647) * n;
    const whole = (n: number) => Math.floor(random(n));
    for (let drawing = 0; drawing < 40; drawing++) {
      const shapes = Array.from({ length: 3 + whole(9) }, () => {
        const [x, y] = [whole(12), whole(12)];
        const form = whole(4);
        const outline =
          form === 0
            ? rectangle(x, y, 1 + whole(6), 1 + whole(6))
            : form === 1
              ? circle(x, y, 1 + whole(4))
              : form === 2
                ? polygon([x, y], [x + 1 + whole(6), y], [x + whole(6), y + 1 + whole(6)])
                : ([{ kind: "bezier", points: [[x, y], [x + whole(8), y - whole(4)], [x + 4, y + whole(6)], [x + 5, y + 5]] }, { kind: "line", from: [x + 5, y + 5], to: [x, y] }] as Curve[]);
        return painted(["red", "blue", "green", "gold"][whole(4)], outline);
      });
      const direct = shapes.map(({ outlines }) => outlines.map((outline) => chords({ entries: outline.flatMap(edgeEntries), depth: 0, solid: true })));
      const settled = [...paintedRegions(shapes)].map(([color, contours]) => ({ color, loops: contours.map(chords) }));
      let wrong = 0;
      for (let k = 0; k < 800; k++) {
        const p: Point = [random(20) - 2, random(20) - 2];
        let top = direct.length - 1;
        while (top >= 0 && direct[top].reduce((w, loop) => w + winding(loop, p), 0) === 0) top--;
        const inside = settled.filter(({ loops }) => loops.reduce((w, loop) => w + winding(loop, p), 0) !== 0).map(({ color }) => color);
        if (inside.length > 1 || inside[0] !== shapes[top]?.color) wrong++;
      }
      expect(`drawing ${drawing}: ${wrong <= 3 ? "as painted" : `${wrong} of 800 points wrong`}`).toBe(`drawing ${drawing}: as painted`);
    }
  });
});

/** An input edge as the entries a contour would hold, for painting it directly. */
function edgeEntries(curve: Curve): Contour["entries"] {
  if (curve.kind === "line") return [curve.from];
  if (curve.kind === "bezier") return [curve.points[0], { bezier: curve.points.slice(1, -1) }];
  const at = (t: number): Point => {
    const angle = curve.start + curve.sweep * t;
    return [curve.centre[0] + curve.u[0] * Math.cos(angle) + curve.v[0] * Math.sin(angle), curve.centre[1] + curve.u[1] * Math.cos(angle) + curve.v[1] * Math.sin(angle)];
  };
  return [at(0), { through: at(0.5) }];
}
