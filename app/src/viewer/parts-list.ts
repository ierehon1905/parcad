/**
 * What My parts shows of an account's listing, and in what order: the rules
 * without the page, so they are tested without one. Its folders are the
 * window's own (`listing.ts`).
 */

import { FIRST_EXAMPLES, newestFirst, openedFolder, type Listing } from "../listing";
import { flatten, search, within, type ProjectEntry, type ProjectPart } from "../projects";

/** The parts at the top, last changed first: as many as the widest page has columns. */
const RECENT = 5;
/** How many of them a page of `columns` shows: whole rows, so that none stands alone in the next one. */
export const recentIn = (columns: number) => (columns > 2 ? columns : 2 * columns);
/** With this many parts and no folder there is one list, not a recent one and another of the same parts. */
const ONE_LIST = 8;

export interface Section {
  /** The word over it, by its name in `words.ts`. */
  title?: "recent" | "allParts" | "examplesFirst";
  entries: ProjectEntry[];
}

export const hasParts = (listing: Listing) => flatten(listing.own).length > 0;

/** What the page shows with no folder open and nothing searched for. */
export function frontPage(listing: Listing): Section[] {
  const { own, examples } = listing;
  const parts = flatten(own);
  const shipped = examples.children.length ? [examples] : [];
  if (!parts.length) {
    const first = FIRST_EXAMPLES.flatMap((path) => flatten(examples.children).filter((part) => part.path === path));
    return examples.children.length ? [{ title: "examplesFirst", entries: [...first, examples] }] : [];
  }
  const folders = own.filter((entry) => entry.kind === "folder");
  if (!folders.length && parts.length <= ONE_LIST) return [{ entries: [...newestFirst(parts), ...shipped] }];
  return [
    { title: "recent", entries: newestFirst(parts).slice(0, RECENT) },
    { title: "allParts", entries: [...own, ...shipped] },
  ];
}

/** Every part that matches, the person's own before the examples; in the open folder where one is. */
export function found(listing: Listing, query: string, folder?: string): ProjectPart[] {
  const own = folder ? (openedFolder(listing, folder)?.children ?? within(listing.own, folder)) : listing.own;
  const mine = flatten(search(own, query));
  return folder ? mine : [...mine, ...flatten(search([listing.examples], query))];
}
