/** The language on screen. The words themselves, and what is one of them, are in `words-en.ts`. */

import { signal } from "@preact/signals";

import { EN, type Words } from "./words-en";

export { EN, said, type Said, type Words } from "./words-en";

/** Read while rendering or in an effect, what shows them changes with them. */
export const words = signal<Words>(EN);

/** A measured number as it is written in a language. */
export const measured = (value: number, digits: number, { decimal } = words.value) => value.toFixed(digits).replace(".", decimal);
