/** What the browser knows of a language, so that no list of words says it. */

import type { Unit } from "../../words-en";

/** "5 деталей": a number with the form of the word it takes. */
export function counted(language: string, forms: Partial<Record<Intl.LDMLPluralRule, string>> & { other: string }) {
  const rules = new Intl.PluralRules(language);
  return (n: number) => `${n} ${forms[rules.select(n)] ?? forms.other}`;
}

export function calendar(language: string) {
  const relative = new Intl.RelativeTimeFormat(language, { numeric: "auto", style: "short" });
  return {
    day: (date: Date) => date.toLocaleDateString(language, { day: "numeric", month: "short" }),
    ago: (n: number, unit: Unit) => relative.format(-n, unit),
  };
}
