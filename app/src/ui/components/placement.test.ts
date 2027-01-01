import { describe, expect, test } from "bun:test";

import { MARGIN, placed, type Box } from "./placement";

const WINDOW: Box = { left: 0, top: 0, width: 710, height: 487 };
const MENU = { width: 190, height: 180 };
const DOWN = { side: "down", align: "start", gap: 6 } as const;

describe("a panel stays whole inside the window", () => {
  test("below its button, lined up with its left edge, where there is room", () => {
    const button = { left: 100, top: 10, width: 60, height: 30 };
    expect(placed(MENU, button, WINDOW, DOWN)).toEqual({ left: 100, top: 46, room: 433 });
  });

  test("a button at the right edge: the panel slides in", () => {
    const button = { left: 672, top: 236, width: 24, height: 22 };
    const { left } = placed(MENU, button, WINDOW, DOWN);
    expect(left + MENU.width).toBe(WINDOW.width - MARGIN);
  });

  test("a button at the left edge, lined up by its right one: the panel slides in", () => {
    const button = { left: 4, top: 10, width: 24, height: 22 };
    expect(placed(MENU, button, WINDOW, { ...DOWN, align: "end" }).left).toBe(MARGIN);
  });

  test("no room below: it opens above, its bottom at the button", () => {
    const button = { left: 100, top: 440, width: 24, height: 22 };
    expect(placed(MENU, button, WINDOW, DOWN).top + MENU.height).toBe(434);
  });

  test("no room above: one that opens up opens below", () => {
    const button = { left: 100, top: 40, width: 24, height: 22 };
    expect(placed(MENU, button, WINDOW, { ...DOWN, side: "up" }).top).toBe(68);
  });

  test("room on neither side: the roomier one, and no more than it has", () => {
    const button = { left: 100, top: 285, width: 60, height: 26 };
    const { top, room } = placed({ width: 430, height: 900 }, button, WINDOW, DOWN);
    expect(top).toBe(MARGIN);
    expect(top + room).toBe(285 - 6);
  });

  test("the window seen above a phone's keyboard is the one it stays in", () => {
    const button = { left: 300, top: 200, width: 24, height: 22 };
    const seen = { left: 0, top: 0, width: 375, height: 330 };
    expect(placed(MENU, button, seen, DOWN)).toEqual({ left: 375 - MARGIN - MENU.width, top: 14, room: 186 });
  });

  test("a button scrolled out of the window: the panel stays at the edge it left by", () => {
    const below = placed(MENU, { left: 100, top: 600, width: 24, height: 22 }, WINDOW, DOWN);
    expect(below.top + MENU.height).toBe(WINDOW.height - MARGIN);
    const above = placed(MENU, { left: 100, top: -200, width: 24, height: 22 }, WINDOW, DOWN);
    expect(above.top).toBe(MARGIN);
  });

  test("every spot in every window", () => {
    for (const [width, height] of [[320, 480], [375, 812], [710, 487], [1440, 900]])
      for (let x = 0; x <= width; x += 20)
        for (let y = 0; y <= height; y += 20)
          for (const side of ["down", "up"] as const)
            for (const align of ["start", "center", "end"] as const) {
              const size = { width: 300, height: 260 };
              const seen = { left: 0, top: 0, width, height };
              const at = placed(size, { left: x, top: y, width: 0, height: 0 }, seen, { side, align, gap: 0 });
              expect(at.left).toBeGreaterThanOrEqual(MARGIN);
              expect(at.left + size.width).toBeLessThanOrEqual(width - MARGIN);
              expect(at.top).toBeGreaterThanOrEqual(0);
              expect(at.top + Math.min(size.height, at.room)).toBeLessThanOrEqual(height);
            }
  });
});
