/**
 * What My parts shows of an account's listing, and in what order: the rules
 * without the page, so they are tested without one. A listing is the app's own
 * (`project-list.ts`), read with the app's own rules (`projects.ts`).
 */

import { flatten, search, within, type ProjectEntry, type ProjectFolder, type ProjectPart } from "../projects";

/** The folder the parts parcad ships are gathered in. No project path holds a colon, so none is taken for it. */
export const EXAMPLES = ":examples";

/** The parts at the top, last changed first. */
const RECENT = 4;
/** With this many parts and no folder there is one list, not a recent one and another of the same parts. */
const ONE_LIST = 8;
/** The examples a person with no parts of their own is shown first: things to use, before things to study. */
const FIRST_EXAMPLES = ["showpieces/pendant-lamp", "wash-bottle", "plate-stand"];

export interface Listing {
  /** The person's own folders and parts. */
  own: ProjectEntry[];
  examples: ProjectFolder;
}

/** The person's own parts apart from the ones every account is given. */
export function listingOf(tree: ProjectEntry[]): Listing {
  const only = (entries: ProjectEntry[], shipped: boolean): ProjectEntry[] =>
    entries.flatMap((entry): ProjectEntry[] => {
      if (entry.kind === "part") return (entry.shipped === true) === shipped ? [entry] : [];
      const children = only(entry.children, shipped);
      // A folder the person made stays when it is empty; one that holds only examples is not theirs.
      const theirs = !shipped && entry.children.length === 0;
      return children.length || theirs ? [{ ...entry, children }] : [];
    });
  return {
    own: only(tree, false),
    examples: { kind: "folder", name: "Examples", path: EXAMPLES, children: only(tree, true) },
  };
}

export interface Section {
  title?: string;
  entries: ProjectEntry[];
}

const newestFirst = (parts: ProjectPart[]) => [...parts].sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0));

export const hasParts = (listing: Listing) => flatten(listing.own).length > 0;

/** What the page shows with no folder open and nothing searched for. */
export function frontPage(listing: Listing): Section[] {
  const { own, examples } = listing;
  const parts = flatten(own);
  const shipped = examples.children.length ? [examples] : [];
  if (!parts.length) {
    const first = FIRST_EXAMPLES.flatMap((path) => flatten(examples.children).filter((part) => part.path === path));
    return examples.children.length ? [{ title: "Examples to look at", entries: [...first, examples] }] : [];
  }
  const folders = own.filter((entry) => entry.kind === "folder");
  if (!folders.length && parts.length <= ONE_LIST) return [{ entries: [...newestFirst(parts), ...shipped] }];
  return [
    { title: "Recent", entries: newestFirst(parts).slice(0, RECENT) },
    { title: "All parts", entries: [...own, ...shipped] },
  ];
}

/** The parts a folder's cover shows, wherever in it they are: those with a picture first, and of them the last changed. */
export function coverOf(folder: ProjectFolder, count: number): ProjectPart[] {
  const parts = flatten(folder.children);
  const first = folder.path === EXAMPLES ? FIRST_EXAMPLES : [];
  const rank = (part: ProjectPart) => (part.thumbnail ? 0 : 2) + (first.includes(part.path) ? 0 : 1);
  return newestFirst(parts)
    .sort((a, b) => rank(a) - rank(b))
    .slice(0, count);
}

/** What a folder holds, its folders first; undefined when it is gone. */
export function openedFolder(listing: Listing, path: string): ProjectFolder | undefined {
  const all = [...listing.own, listing.examples];
  const find = (entries: ProjectEntry[]): ProjectFolder | undefined => {
    for (const entry of entries) {
      if (entry.kind !== "folder") continue;
      if (entry.path === path) return entry;
      const found = find(entry.children);
      if (found) return found;
    }
    return undefined;
  };
  return find(all);
}

/** The folder one is in, or undefined for the front page. */
export function outOf(listing: Listing, path: string): string | undefined {
  const find = (entries: ProjectEntry[], holder: string | undefined): { holder: string | undefined } | undefined => {
    for (const entry of entries) {
      if (entry.kind !== "folder") continue;
      const at = entry.path === path ? { holder } : find(entry.children, entry.path);
      if (at) return at;
    }
    return undefined;
  };
  return find([...listing.own, listing.examples], undefined)?.holder;
}

/** Every part that matches, the person's own before the examples; in the open folder where one is. */
export function found(listing: Listing, query: string, folder?: string): ProjectPart[] {
  const own = folder ? (openedFolder(listing, folder)?.children ?? within(listing.own, folder)) : listing.own;
  const mine = flatten(search(own, query));
  return folder ? mine : [...mine, ...flatten(search([listing.examples], query))];
}
