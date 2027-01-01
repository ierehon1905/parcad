import { expect, test } from "bun:test";

import { copyAsked, linkWords, when, type SharedLink } from "./shared-link";

const now = new Date(2026, 11, 27, 18, 30);
const at = (...parts: [number, number, number, number, number]) => new Date(...parts).getTime() / 1000;
const open: SharedLink = {
  url: "https://parcad.dev/p/twisted-vase-7hq2mk9xw4dn",
  open: true,
  in_search: false,
  shared_on: at(2026, 11, 27, 14, 5),
  changed_since: false,
};

test("a time is said as a person would, and with its year only when that is another one", () => {
  expect(when(at(2026, 11, 27, 14, 5), now)).toBe("today at 14:05");
  expect(when(at(2026, 11, 26, 23, 59), now)).toBe("yesterday at 23:59");
  expect(when(at(2026, 11, 3, 9, 7), now)).toBe("on 3 December at 09:07");
  expect(when(at(2025, 11, 27, 9, 7), now)).toBe("on 27 December 2025 at 09:07");
  // The first of a month has a yesterday too.
  expect(when(at(2026, 10, 30, 8, 0), new Date(2026, 11, 1, 8, 0))).toBe("yesterday at 08:00");
});

test("what a public link lets people do is said before there is one", () => {
  const words = linkWords(null, false, now);
  expect(words.title).toBe("Only you can open this part");
  expect(words.lines).toEqual(["Anyone with a public link can view it, download it and copy it with its script."]);
  expect(words.press?.label).toBe("Make and copy a public link");
});

test("a shared part leaves nothing to press until it is changed", () => {
  expect(linkWords(open, false, now)).toEqual({
    title: "Anyone with the link can open this part",
    lines: ["They see the version you shared today at 14:05."],
  });
  const changed = linkWords({ ...open, changed_since: true }, false, now);
  expect([changed.title, changed.lines[0], changed.press?.label]).toEqual([
    "The link shows an older version",
    "You changed the part after sharing it today at 14:05.",
    "Update what the link shows",
  ]);
});

test("a change not saved yet is a change, and the panel says the press saves it", () => {
  const words = linkWords(open, true, now);
  expect(words.title).toBe("The link shows an older version");
  expect(words.lines).toContain("This also saves your changes.");
  expect(linkWords(null, true, now).lines).toContain("This also saves your changes.");
});

test("a stopped link says what its people see, and comes back as itself", () => {
  const words = linkWords({ ...open, open: false }, false, now);
  expect(words.title).toBe("Only you can open this part");
  expect(words.press?.label).toBe("Share it again at the same link");
});

test("a link that was taken down gives the reason and nothing to press", () => {
  const words = linkWords({ ...open, open: false, taken_down: { on: at(2026, 11, 20, 1, 0), why: "It copies a protected design." } }, false, now);
  expect(words.lines[0]).toBe("20 December: It copies a protected design.");
  expect(words.press).toBeUndefined();
});

test("a copy is asked for by a link and by nothing else", () => {
  const asked = (query: string) => copyAsked(new URL(`https://parcad.dev/app/${query}`));
  expect(asked("?copy=twisted-vase-7hq2mk9xw4dn")).toBe("twisted-vase-7hq2mk9xw4dn");
  for (const query of ["", "?copy=", "?copy=short", "?copy=../../etc/passwd", "?copy=https://evil.test/aaaaaaaaaaaa", `?copy=${"a".repeat(61)}`]) {
    expect(asked(query), query).toBeUndefined();
  }
});
