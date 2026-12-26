/**
 * The languages of the chat's page. It carries English alone and asks the
 * server for the person's (`parts_page { words }`): a list there is a file of
 * `languages/` and a line of `crates/parcad-host/src/words.rs`, and reaches the
 * pages chats already keep.
 *
 * A list is data, since a page may run nothing that was sent to it: `{0}` and
 * `{1}` stand for what a word is given, and a word with forms takes the one of
 * the last number it names.
 */

import { EN, type Unit, type Words } from "../words-en";

type Forms = Partial<Record<Intl.LDMLPluralRule, string>> & { other: string };

const primary = (tag: string) => tag.toLowerCase().split(/[-_]/)[0]!;

/** What Claude's own interface can be set to, read in claude.ai on 2026-12-26; it is in English for everyone else. */
const CLAUDE_SPEAKS = ["en", "de", "fr", "ko", "ja", "es", "it", "hi", "pt", "id"];

/**
 * The languages to ask the server for, best first; none where English is what
 * the person reads. The chat's where it names one, else the browser's. Claude in
 * English says nothing of a person whose language it does not have, so there the
 * browser is asked.
 */
export function askedFor(chat: { name?: string; locales: readonly string[] }, browser: readonly string[]): string[] {
  const english = chat.locales.length > 0 && primary(chat.locales[0]!) === "en";
  const claudeInEnglish = english && /claude/i.test(chat.name ?? "");
  const theirs = !chat.locales.length || claudeInEnglish ? browser : chat.locales;
  const settled = theirs.findIndex((tag) => (claudeInEnglish ? CLAUDE_SPEAKS : ["en"]).includes(primary(tag)));
  return settled < 0 ? [...theirs] : theirs.slice(0, settled);
}

/** The server's list as the page speaks it. A word it lacks, or has in a shape this page does not know, is said in English. */
export function wordsOf(language: string, list: unknown): Words {
  const rules = new Intl.PluralRules(language);
  const relative = new Intl.RelativeTimeFormat(language, { numeric: "auto", style: "short" });
  return {
    ...(inPlaceOf(EN, list, rules) as Words),
    day: (date: Date) => date.toLocaleDateString(language, { day: "numeric", month: "short" }),
    ago: (n: number, unit: Unit) => relative.format(-n, unit),
  };
}

function inPlaceOf(english: unknown, theirs: unknown, rules: Intl.PluralRules): unknown {
  if (typeof english === "string") return typeof theirs === "string" ? theirs : english;
  if (typeof english === "function") return isWord(theirs) ? (...given: unknown[]) => filled(theirs, given, rules) : english;
  const from = (theirs ?? {}) as Record<string, unknown>;
  const said = Object.entries(english as object).map(([name, word]) => [name, inPlaceOf(word, Object.hasOwn(from, name) ? from[name] : undefined, rules)] as const);
  return Array.isArray(english) ? said.map(([, word]) => word) : Object.fromEntries(said);
}

const isWord = (word: unknown): word is string | Forms =>
  typeof word === "string" || (typeof word === "object" && word !== null && typeof (word as Forms).other === "string");

function filled(word: string | Forms, given: unknown[], rules: Intl.PluralRules): string {
  const put = (form: string) => form.replace(/\{(\d)\}/g, (_, at: string) => String(given[Number(at)]));
  if (typeof word === "string") return put(word);
  const last = Math.max(...Array.from(word.other.matchAll(/\{(\d)\}/g), ([, at]) => Number(at)));
  return put(word[rules.select(Number(given[last]))] ?? word.other);
}
