/**
 * The languages of the sign-in, its email and the first requests: those the
 * chat's page has (`app/src/viewer/languages`), whose first requests these are.
 * The browser says which with each request, and nothing is kept of it.
 */

import * as chatDe from "../../app/src/viewer/languages/de.json";
import * as chatEs from "../../app/src/viewer/languages/es.json";
import * as chatFr from "../../app/src/viewer/languages/fr.json";
import * as chatId from "../../app/src/viewer/languages/id.json";
import * as chatIt from "../../app/src/viewer/languages/it.json";
import * as chatJa from "../../app/src/viewer/languages/ja.json";
import * as chatKo from "../../app/src/viewer/languages/ko.json";
import * as chatPl from "../../app/src/viewer/languages/pl.json";
import * as chatPt from "../../app/src/viewer/languages/pt.json";
import * as chatRu from "../../app/src/viewer/languages/ru.json";
import * as chatTr from "../../app/src/viewer/languages/tr.json";
import * as chatZh from "../../app/src/viewer/languages/zh.json";
import * as chatZhTw from "../../app/src/viewer/languages/zh-tw.json";
import de from "./languages/de.json";
import en from "./languages/en.json";
import es from "./languages/es.json";
import fr from "./languages/fr.json";
import id from "./languages/id.json";
import it from "./languages/it.json";
import ja from "./languages/ja.json";
import ko from "./languages/ko.json";
import pl from "./languages/pl.json";
import pt from "./languages/pt.json";
import ru from "./languages/ru.json";
import tr from "./languages/tr.json";
import zh from "./languages/zh.json";
import zhTw from "./languages/zh-tw.json";

export type Words = typeof en;

/** The first requests by their picture, and the sentence that asks for one: `{0}` is the part. */
interface Requests {
  requests: Record<"twisted-planter" | "screw-top-jar" | "knurled-knob", string>;
  request: string;
}

const REQUESTS: Requests = {
  requests: {
    "twisted-planter": "a twisted planter for a small succulent, about 80 mm tall, with a saucer",
    "screw-top-jar": "a little jar with a screw-on lid for my spare screws, 40 mm across",
    "knurled-knob": "a new volume knob for my amp, 30 mm wide, the shaft is 6 mm with one flat side",
  },
  request: "With ParCAD, make {0}",
};

export interface Language {
  /** As `<html lang>` has it. */
  tag: string;
  words: Words;
  first: Requests;
}

export const ENGLISH: Language = { tag: "en", words: en, first: REQUESTS };

export const LANGUAGES: Language[] = [
  ENGLISH,
  { tag: "de", words: de, first: chatDe },
  { tag: "es", words: es, first: chatEs },
  { tag: "fr", words: fr, first: chatFr },
  { tag: "id", words: id, first: chatId },
  { tag: "it", words: it, first: chatIt },
  { tag: "ja", words: ja, first: chatJa },
  { tag: "ko", words: ko, first: chatKo },
  { tag: "pl", words: pl, first: chatPl },
  { tag: "pt-BR", words: pt, first: chatPt },
  { tag: "ru", words: ru, first: chatRu },
  { tag: "tr", words: tr, first: chatTr },
  { tag: "zh-Hans", words: zh, first: chatZh },
  { tag: "zh-Hant", words: zhTw, first: chatZhTw },
];

/** Chinese in the traditional script, by the places that write it: the one language here with two lists. */
const TRADITIONAL = /^zh-(hant|tw|hk|mo)\b/;

/** A browser's list of languages is short; one longer was made up. */
const MOST_ASKED = 20;

/** The first language of the browser's list there are words in, by the weight it gives each. */
export function languageOf(request: Request): Language {
  const asked = (request.headers.get("accept-language") ?? "")
    .toLowerCase()
    .split(",", MOST_ASKED)
    .map((entry) => {
      const [tag, weight] = entry.trim().split(/\s*;\s*q=/);
      return { tag: tag!, weight: weight === undefined ? 1 : Number(weight) || 0 };
    })
    .filter(({ weight }) => weight > 0)
    .sort((a, b) => b.weight - a.weight);
  for (const { tag } of asked) {
    const found = TRADITIONAL.test(tag)
      ? LANGUAGES.find((language) => language.tag === "zh-Hant")
      : LANGUAGES.find((language) => language.tag.split("-")[0] === tag.split("-")[0]);
    if (found) return found;
  }
  return ENGLISH;
}

/** A word with its `{names}` filled in. */
export const filled = (word: string, given: Record<string, string>): string =>
  word.replace(/\{(\w+)\}/g, (whole, name: string) => given[name] ?? whole);
