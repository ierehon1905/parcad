/**
 * A person's parts as folders to go into and back out of: the rules both lists
 * share, the window's (`ui/project-browser.tsx`) and the chat's (`viewer/parts-page.tsx`).
 */

import { flatten, search, type ProjectEntry, type ProjectFolder, type ProjectPart } from "./projects";

/** The folder the parts parcad ships are gathered in. No project path holds a colon, so none is taken for it. */
export const EXAMPLES = ":examples";

/** The examples a person with no parts of their own is shown first: things to use, before things to study. */
export const FIRST_EXAMPLES = ["showpieces/pendant-lamp", "wash-bottle", "plate-stand"];

/** A part said to expire no sooner than this many days ahead keeps it to itself. */
const EXPIRES_SOON_DAYS = 7;
const DAY_MS = 86_400_000;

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
      // A copy of an example is saved under the example's own path, so its folder is there twice.
      const path = shipped ? `${EXAMPLES}/${entry.path}` : entry.path;
      return children.length || theirs ? [{ ...entry, path, children }] : [];
    });
  return {
    own: only(tree, false),
    examples: { kind: "folder", name: "Examples", path: EXAMPLES, children: only(tree, true) },
  };
}

/** The window's listing: the examples are a folder beside one's own parts, and are the list itself until there are any. */
export function windowListingOf(tree: ProjectEntry[]): Listing {
  const listing = listingOf(tree);
  return listing.own.length ? listing : { own: tree, examples: { ...listing.examples, children: [] } };
}

/** The window's list with no folder open: folders, the examples last of them, then the parts in none. */
export function topOf({ own, examples }: Listing): ProjectEntry[] {
  return [
    ...own.filter((entry) => entry.kind === "folder"),
    ...(examples.children.length ? [examples] : []),
    ...own.filter((entry) => entry.kind === "part"),
  ];
}

export const newestFirst = (parts: ProjectPart[]) => [...parts].sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0));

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
  const find = (entries: ProjectEntry[]): ProjectFolder | undefined => {
    for (const entry of entries) {
      if (entry.kind !== "folder") continue;
      if (entry.path === path) return entry;
      const found = find(entry.children);
      if (found) return found;
    }
    return undefined;
  };
  return find([...listing.own, listing.examples]);
}

/** The folder a folder or a part is in, or undefined at the top. */
export function outOf(listing: Listing, path: string): string | undefined {
  const find = (entries: ProjectEntry[], holder: string | undefined): { holder: string | undefined } | undefined => {
    for (const entry of entries) {
      if (entry.path === path) return { holder };
      const at = entry.kind === "folder" ? find(entry.children, entry.path) : undefined;
      if (at) return at;
    }
    return undefined;
  };
  return find([...listing.own, listing.examples], undefined)?.holder;
}

/** The folder on disk a new part goes into from here: the examples take none, so from them it is the top. */
export const writableFolder = (path: string | undefined) => (!path || path.startsWith(EXAMPLES) ? "" : path);

/** What the window's search brings up from every folder: folders of that name, then parts, one's own before the examples. */
export function searchAll(listing: Listing, query: string): ProjectEntry[] {
  const needle = query.trim().toLowerCase();
  const all = [...listing.own, ...listing.examples.children];
  const folders = (entries: ProjectEntry[]): ProjectFolder[] =>
    entries.flatMap((entry) => (entry.kind === "folder" ? [entry, ...folders(entry.children)] : []));
  return [...folders(all).filter((folder) => folder.name.toLowerCase().includes(needle)), ...flatten(search(all, query))];
}

/** Whether the day a hosted server deletes this part is near enough to say. */
export const expiresSoon = (part: ProjectPart, now = Date.now()) =>
  part.expires !== undefined && Date.parse(part.expires) - now < EXPIRES_SOON_DAYS * DAY_MS;
