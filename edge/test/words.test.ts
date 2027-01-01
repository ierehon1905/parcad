/** The languages of the sign-in, its email and the first requests (src/words.ts). */
import { expect, test } from "bun:test";
import { readdirSync } from "node:fs";

import { codeMail } from "../src/mail";
import { appOf, enterCode, openingAChat, signIn, welcome } from "../src/pages";
import { ENGLISH, LANGUAGES, languageOf } from "../src/words";

const read = (list?: string) => languageOf(new Request("https://mcp.parcad.dev/authorize", { headers: list === undefined ? {} : { "accept-language": list } })).tag;
const holes = (word: string) => (word.match(/\{\w+\}|\]\(\/\w+\)/g) ?? []).sort();
const CHOICES = { handle: "h", back: "/authorize?x=1", client: "Claude", domain: "claude.ai", google: true, github: true, chatgpt: false, email: true, access: false, test: false };

test("the browser's first language there are words in, by the weight it gives each", () => {
  expect(read("ja,en-US;q=0.9,en;q=0.8")).toBe("ja");
  expect(read("sv-SE,sv;q=0.9,de-AT;q=0.7,en;q=0.5")).toBe("de");
  expect(read("en;q=0.5, ko-KR;q=0.9")).toBe("ko");
  expect(read("en-GB,ja;q=0.9")).toBe("en");
  expect(read("ja;q=0,fr;q=0.1")).toBe("fr");
});

test("Chinese is read in the script of the place", () => {
  expect(["zh-CN", "zh", "zh-Hans-SG"].map(read)).toEqual(["zh-Hans", "zh-Hans", "zh-Hans"]);
  expect(["zh-TW", "zh-Hant", "zh-HK,en;q=0.8"].map(read)).toEqual(["zh-Hant", "zh-Hant", "zh-Hant"]);
});

test("no list, one of a stranger's making, or none of ours is English", () => {
  expect([undefined, "", "*", ";;q=,,", "constructor", "sv"].map(read)).toEqual(Array(6).fill("en"));
  expect(read(`${"sv,".repeat(50)}ja`)).toBe("en");
});

test("every file of words is read, says everything, and keeps the names and links it is given", () => {
  expect(readdirSync(`${import.meta.dir}/../src/languages`)).toHaveLength(LANGUAGES.length);
  for (const { tag, words, first } of LANGUAGES) {
    expect(Object.keys(words), tag).toEqual(Object.keys(ENGLISH.words));
    for (const [name, word] of Object.entries(words)) {
      expect(word.trim(), `${tag} ${name}`).not.toBe("");
      expect(holes(word), `${tag} ${name}`).toEqual(holes(ENGLISH.words[name as keyof typeof words]));
    }
    expect(first.request, tag).toContain("ParCAD");
    expect(first.request, tag).toContain("{0}");
  }
});

test("a page is in one language, and says which", () => {
  for (const language of LANGUAGES) {
    const { tag, words, first } = language;
    const pages = [
      signIn(CHOICES, language),
      enterCode("s", "a@b.test", "/authorize?x=1", language, words.wrongCode),
      ...["https://claude.ai/x", "https://chatgpt.com/x", "someone-elses"].map((client) => welcome("t", appOf(client)!, language)),
      openingAChat(true, language),
    ];
    for (const page of pages) {
      expect(page).toContain(`<html lang="${tag}">`);
      expect(page, tag).not.toMatch(/\{\w+\}<|\]\(\//);
    }
    expect(pages[2]).toContain(first.requests["screw-top-jar"].slice(1));
    if (language !== ENGLISH) expect(pages.join("")).not.toMatch(/Sign in|Cancel<|Copy<|Back to|Paste it|Opening/);
  }
});

test("phones find the code in every language: it stands alone, and no other number comes before it", () => {
  for (const language of LANGUAGES) {
    const { subject, text, html } = codeMail("402913", "https://mcp.parcad.dev", language);
    expect(subject.match(/\d+/)?.[0], language.tag).toBe("402913");
    expect(text.split("\n\n")[1], language.tag).toBe("402913");
    expect(html).toContain(`<html lang="${language.tag}">`);
  }
});
