import { expect, test } from "bun:test";

import { readdirSync, readFileSync } from "node:fs";

import { day, when } from "../projects";
import { EN, type Words } from "../words-en";
import { askedFor, wordsOf } from "./speaking";

const FOLDER = `${import.meta.dir}/languages`;
const lists = readdirSync(FOLDER).map((file) => [file.replace(".json", ""), JSON.parse(readFileSync(`${FOLDER}/${file}`, "utf8"))] as const);
const others = lists.map(([language, list]) => [language, wordsOf(language, list)] as const);
const LANGUAGES: Record<string, Words> = { en: EN, ...Object.fromEntries(others) };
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
  const named = (list: object, at = ""): string[] =>
    Object.entries(list).flatMap(([name, word]) => (typeof word === "object" && !("other" in word) ? named(word, `${at}${name}.`) : [`${at}${name}`]));
  const paths = said(EN).map(([path]) => path).sort();
  for (const [language, list] of lists) expect(named(list).sort(), language).toEqual(paths);
  for (const [language, words] of others) {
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
  const { ru, pl, en } = LANGUAGES;
  expect([1, 3, 5, 11, 21, 22].map(ru!.parts)).toEqual(["1 деталь", "3 детали", "5 деталей", "11 деталей", "21 деталь", "22 детали"]);
  expect([1, 2, 5].map(pl!.allBodies)).toEqual(["1 bryła", "2 bryły", "5 brył"]);
  expect([ru!.someBodies(3, 21), ru!.someBodies(3, 8)]).toEqual(["3 из 21 тела", "3 из 8 тел"]);
  expect([1, 2].map(en!.parts)).toEqual(["1 part", "2 parts"]);
});

test("a card's dates are the language's own", () => {
  const { ru, en, ja } = LANGUAGES;
  expect([30, 600, 57_600, 86_400, 432_000].map((s) => ago(s, en!))).toEqual(["just now", "10 min ago", "16 h ago", "yesterday", "5 days ago"]);
  expect([30, 86_400].map((s) => ago(s, ru!))).toEqual(["только что", "вчера"]);
  expect(ago(432_000, ru!)).toMatch(/^5 д.* назад$/);
  expect(day("2027-01-05", ru)).toMatch(/^5 янв/);
  expect(day("2027-01-05", ja)).toBe("1月5日");
});

test("the server is asked for the person's languages, and for none where they read English", () => {
  const asked = (name: string, locale: string | undefined, ...browser: string[]) => askedFor({ name, locales: locale ? [locale] : [] }, browser);
  expect(asked("chatgpt", "ru-RU", "en-US")).toEqual(["ru-RU"]);
  expect(asked("chatgpt", "en-US", "ru-RU")).toEqual([]);
  expect(asked("Claude", undefined, "ru-RU", "en", "de")).toEqual(["ru-RU"]);
  expect(asked("Claude", "es-419", "ru-RU")).toEqual(["es-419"]);
  // Claude in English, for a person whose language it does not have.
  expect(asked("Claude", "en-US", "ru-RU", "ru", "en-US", "en")).toEqual(["ru-RU", "ru"]);
  expect(asked("Claude", "en-US", "uk-UA", "ru", "en")).toEqual(["uk-UA", "ru"]);
  // Claude has these: English there is what the person set.
  expect(asked("Claude", "en-US", "de-DE", "en")).toEqual([]);
  expect(asked("Claude", "en-US", "en-US", "ru")).toEqual([]);
});

test("a word the server's list lacks, or has in another shape, is said in English", () => {
  const words = wordsOf("ru", { more: "Ещё", print: { deep: 1 }, parts: { one: "{0} деталь" }, scenes: { studio: ["Студия"] }, unheardOf: "?" });
  expect([words.more, words.print, words.parts(2)]).toEqual(["Ещё", EN.print, "2 parts"]);
  expect(words.scenes.studio).toEqual(["Студия", EN.scenes.studio[1]]);
  expect(wordsOf("ru", undefined).myParts).toBe(EN.myParts);
});
