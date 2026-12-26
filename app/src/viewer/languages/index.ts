/**
 * The languages of the chat's page. A new one is a file of `Words` beside
 * these and a line here; the page picks it for whoever's chat, or browser, is
 * in it.
 */

import { EN, type Words } from "../../words-en";
import { de } from "./de";
import { es } from "./es";
import { fr } from "./fr";
import { it } from "./it";
import { ja } from "./ja";
import { ko } from "./ko";
import { pl } from "./pl";
import { pt } from "./pt";
import { ru } from "./ru";
import { zh } from "./zh";

export const LANGUAGES: Record<string, Words> = { en: EN, ru, es, pt, de, fr, it, pl, ja, ko, zh };

/** Written in the other Chinese script, which `zh` is not. */
const TRADITIONAL = /^zh-(hant|tw|hk|mo)\b/i;

/** The first of these languages the page has, as a person's list has them in order; English where it has none. */
export function languageFor(asked: readonly string[]): { language: string; words: Words } {
  for (const tag of asked) {
    const language = tag.toLowerCase().split(/[-_]/)[0]!;
    if (Object.hasOwn(LANGUAGES, language) && !TRADITIONAL.test(tag.replace(/_/g, "-"))) return { language, words: LANGUAGES[language]! };
  }
  return { language: "en", words: EN };
}
