import { expect, test } from "bun:test";

import { savedName } from "./saved-name";

test("a file is saved under its part's own name, in whatever script that is", () => {
  expect(savedName("bracket")).toBe("bracket");
  expect(savedName("Mounts/Wall hook v1.2")).toBe("Wall hook v1.2");
  expect(savedName("loose.js")).toBe("loose");
  expect(savedName("Полки/Кронштейн.parcad")).toBe("Кронштейн");
  expect(savedName("壁掛けフック", "M6")).toBe("壁掛けフック-M6");
  expect(savedName('5" clamp; 50%', "photo")).toBe('5" clamp; 50%-photo');
});

test("a part with no name is part, and a variant adds no folder", () => {
  expect(savedName(undefined)).toBe("part");
  expect(savedName(undefined, "M6")).toBe("part-M6");
  expect(savedName("box", "1/2: inch.")).toBe("box-1-2- inch");
});
