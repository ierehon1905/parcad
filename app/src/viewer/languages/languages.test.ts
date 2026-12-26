import { expect, test } from "bun:test";

import { day, when } from "../../projects";
import { EN, type Words } from "../../words-en";
import { LANGUAGES, languageFor } from ".";

const others = Object.entries(LANGUAGES).filter(([language]) => language !== "en");
const NOW = Date.UTC(2026, 11, 26, 12);
const ago = (seconds: number, words: Words) => when(NOW / 1000 - seconds, NOW, words);

/** Every word of a list by its path, a function called with a value that has to be in what it says. */
function said(words: object, at = ""): [string, string, string[]][] {
  return Object.entries(words).flatMap(([name, word]): [string, string, string[]][] => {
    const path = `${at}${name}`;
    if (path === "day" || path === "ago") return [];
    if (typeof word === "string") return [[path, word, []]];
    if (typeof word !== "function") return said(word, `${path}.`);
    const given = Array.from({ length: Math.max(word.length, 1) }, (_, i) => String(37 + i));
    return [[path, word(...given), given]];
  });
}

test("every language says everything, with the names and the numbers it is given", () => {
  const paths = said(EN).map(([path]) => path);
  for (const [language, words] of others) {
    expect(said(words).map(([path]) => path).sort()).toEqual([...paths].sort());
    for (const [path, word, given] of said(words)) {
      expect(word.trim(), `${language} ${path}`).not.toBe("");
      for (const value of given) expect(word, `${language} ${path}`).toContain(value);
    }
  }
});

test("no language carries a character that cannot be seen, which Claude's directory refuses", () => {
  for (const [language, words] of others) {
    for (const [path, word] of said(words)) expect(word, `${language} ${path}`).not.toMatch(/[\p{Cf}\p{Cc}\p{Co}\u00a0\u2000-\u200f\u2028-\u202f]/u);
  }
});

test("a number takes the word's own form", () => {
  const { ru, pl, en } = LANGUAGES as Record<string, Words>;
  expect([1, 3, 5, 11, 21, 22].map(ru!.parts)).toEqual(["1 деталь", "3 детали", "5 деталей", "11 деталей", "21 деталь", "22 детали"]);
  expect([1, 2, 5].map(pl!.allBodies)).toEqual(["1 bryła", "2 bryły", "5 brył"]);
  expect([ru!.someBodies(3, 21), ru!.someBodies(3, 8)]).toEqual(["3 из 21 тела", "3 из 8 тел"]);
  expect([1, 2].map(en!.parts)).toEqual(["1 part", "2 parts"]);
});

test("a card's dates are the language's own", () => {
  const { ru, en, ja } = LANGUAGES as Record<string, Words>;
  expect([30, 600, 57_600, 86_400, 432_000].map((s) => ago(s, en!))).toEqual(["just now", "10 min ago", "16 h ago", "yesterday", "5 days ago"]);
  expect([30, 86_400].map((s) => ago(s, ru!))).toEqual(["только что", "вчера"]);
  expect(ago(432_000, ru!)).toMatch(/^5 д.* назад$/);
  expect(day("2027-01-05", ru)).toMatch(/^5 янв/);
  expect(day("2027-01-05", ja)).toBe("1月5日");
});

test("the page speaks the first language asked for that it has", () => {
  const picked = (...asked: string[]) => languageFor(asked).language;
  expect(picked("ru-RU")).toBe("ru");
  expect(picked("pt_BR")).toBe("pt");
  expect(picked("sv-SE", "de-AT", "en")).toBe("de");
  expect(picked("en-US", "ru")).toBe("en");
  expect(picked("zh-Hans-CN")).toBe("zh");
  expect(picked("zh-TW", "en")).toBe("en");
  expect(picked("constructor")).toBe("en");
  expect(picked()).toBe("en");
});
