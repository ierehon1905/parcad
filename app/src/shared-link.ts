/**
 * A part's public link as its owner sees it, and what the share panel says of
 * each state it can be in. The words are here, apart from the panel, so that a
 * test reads every one of them. docs/notes/share-a-part/README.md has why.
 */

/** As the host answers for one part (`shared.rs`, `Link`). */
export interface SharedLink {
  url: string;
  /** Whether it opens now. One that does not is the one sharing brings back. */
  open: boolean;
  in_search: boolean;
  /** When the version it shows was shared, in seconds since 1970. */
  shared_on?: number;
  /** The saved part is not what the link shows any more. */
  changed_since: boolean;
  variant?: string;
  /** Why the page offers no copy, where it offers none. */
  not_copied?: string;
  taken_down?: { on: number; why: string };
}

export interface LinkWords {
  title: string;
  lines: string[];
  /** The one thing to press, and what it says while that is done; absent when nothing is left to do. */
  press?: { label: string; busy: string };
}

const time = (date: Date) => date.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
const day = (date: Date, now: Date) =>
  date.toLocaleDateString("en-GB", { day: "numeric", month: "long", ...(date.getFullYear() !== now.getFullYear() && { year: "numeric" }) });

/** "today at 14:05", in the clock of whoever reads it. */
export function when(seconds: number, now: Date): string {
  const date = new Date(seconds * 1000);
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (date.toDateString() === now.toDateString()) return `today at ${time(date)}`;
  if (date.toDateString() === yesterday.toDateString()) return `yesterday at ${time(date)}`;
  return `on ${day(date, now)} at ${time(date)}`;
}

/** What the panel says of `link`, null for a part that never had one. `unsaved` is what the editor holds and the host does not. */
export function linkWords(link: SharedLink | null, unsaved: boolean, now: Date): LinkWords {
  const saves = unsaved ? ["This also saves your changes."] : [];
  if (!link) {
    return {
      title: "Only you can open this part",
      lines: ["Anyone with a public link can view it, download it and copy it with its script.", ...saves],
      press: { label: "Make and copy a public link", busy: "Making the link…" },
    };
  }
  if (link.taken_down) {
    const { on, why } = link.taken_down;
    return {
      title: "This link was taken down",
      lines: [`${day(new Date(on * 1000), now)}: ${why}`, "It can’t be opened again. The part is still yours, and only you can open it."],
    };
  }
  if (!link.open) {
    return {
      title: "Only you can open this part",
      lines: ["People who open its link see that it is no longer shared. Files and copies they already took stay with them.", ...saves],
      press: { label: "Share it again at the same link", busy: "Sharing…" },
    };
  }
  const shared = when(link.shared_on ?? 0, now);
  const about = [
    ...(link.variant ? [`It is shown as “${link.variant}”, the variant it opens as.`] : []),
    ...(link.not_copied ? [`People can download it, but not copy it with its script: ${link.not_copied}.`] : []),
  ];
  if (link.changed_since || unsaved) {
    return {
      title: "The link shows an older version",
      lines: [`You changed the part after sharing it ${shared}.`, ...about, ...saves],
      press: { label: "Update what the link shows", busy: "Updating the link…" },
    };
  }
  return { title: "Anyone with the link can open this part", lines: [`They see the version you shared ${shared}.`, ...about] };
}

/** The shared part `?copy=` in the page's address names, where a page of one leads for a copy; undefined for anything else. */
export function copyAsked(address: URL): string | undefined {
  const link = address.searchParams.get("copy") ?? "";
  return /^[a-z0-9-]{12,60}$/.test(link) ? link : undefined;
}
