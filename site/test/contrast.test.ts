// The text colours of app/app.css against the backgrounds they stand on, by WCAG 2.2's own formula (1.4.3, level AA).
import { expect, test } from "bun:test";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const app = join(import.meta.dir, "../app");
const css = readFileSync(join(app, "app.css"), "utf8");

const NORM = 4.5;
const BACKGROUNDS = ["bg", "panel", "tile"];
const LEVELS = ["ink", "ink-dim", "ink-faint"];
const HUES = ["accent", "gold", "good", "cut", "tag", "bad"];
/** Below this two greys side by side read as one. */
const STEP = 1.4;

type Rgb = [number, number, number];

function token(name: string): Rgb {
  const hex = css.match(new RegExp(`--color-${name}: #([0-9a-f]{6});`))?.[1];
  if (!hex) throw new Error(`app.css has no --color-${name} written as six hex digits`);
  return [0, 2, 4].map((at) => parseInt(hex.slice(at, at + 2), 16)) as Rgb;
}

function luminance(colour: Rgb) {
  const [r, g, b] = colour.map((c) => (c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: Rgb, b: Rgb) {
  const [dark, light] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (light + 0.05) / (dark + 0.05);
}

const over = (top: Rgb, alpha: number, under: Rgb) => top.map((c, i) => c * alpha + under[i] * (1 - alpha)) as Rgb;

test("the formula gives the two values WCAG states", () => {
  expect(contrast([0, 0, 0], [255, 255, 255])).toBeCloseTo(21, 5);
  expect(contrast([255, 255, 255], [255, 255, 255])).toBe(1);
});

for (const name of [...LEVELS, ...HUES])
  for (const background of BACKGROUNDS)
    test(`${name} on ${background} is at least ${NORM}`, () => {
      expect(contrast(token(name), token(background))).toBeGreaterThanOrEqual(NORM);
    });

// HUE in app/content.ts: a label stands on a tenth of its own colour, and a button's black text on the accent.
for (const hue of HUES)
  test(`${hue} on its own tint is at least ${NORM}`, () => {
    expect(contrast(token(hue), over(token(hue), 0.1, token("bg")))).toBeGreaterThanOrEqual(NORM);
  });

test(`black on the accent is at least ${NORM}`, () => {
  expect(contrast([0, 0, 0], token("accent"))).toBeGreaterThanOrEqual(NORM);
});

test("the three levels of text stay apart", () => {
  expect(contrast(token("ink"), token("ink-dim"))).toBeGreaterThanOrEqual(STEP);
  expect(contrast(token("ink-dim"), token("ink-faint"))).toBeGreaterThanOrEqual(STEP);
});

test("no text colour is thinned with an opacity, which nothing here measures", () => {
  const thinned = new RegExp(`\\btext-(${[...LEVELS, ...HUES].join("|")})/\\d+`, "g");
  const files = (readdirSync(app, { recursive: true }) as string[]).filter((f) => /\.tsx?$/.test(f));
  expect(files.length).toBeGreaterThan(10);
  expect(files.flatMap((f) => (readFileSync(join(app, f), "utf8").match(thinned) ?? []).map((use) => `${f}: ${use}`))).toEqual([]);
});
