import { expect, test } from "bun:test";

import { exportTitle, savedName } from "./saved-name";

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

test("a file says it is the part it is saved as, in every format", () => {
  expect(exportTitle("Mounts/Wall hook v1.2", undefined, "3mf")).toEqual({ part: "Wall hook v1.2", file: "Wall hook v1.2.3mf" });
  expect(exportTitle("box", "M6", "step")).toEqual({ part: "box-M6", file: "box-M6.step" });
  expect(exportTitle(undefined, undefined, "stl")).toEqual({ part: "part", file: "part.stl" });
});
