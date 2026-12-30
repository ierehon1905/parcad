/**
 * How the viewer was used, counted for the server's anonymous daily totals.
 *
 * Counts only, under names from the closed set `chat_viewer::TALLIED` keeps
 * on the server: never a part, a face or anything typed. They go to
 * `view_part`'s `tally` in one call every few seconds of use and when the card is
 * closed, through the chat's own channel to the server, which is the only
 * way out of the iframe.
 */

export type Tallied =
  | "drawn"
  | "drawn_beside"
  | "not_drawn"
  | "turned"
  | "redrawn_live"
  | "expanded"
  | "back_to_chat"
  | "print_view"
  | "section"
  | "body_hidden"
  | "motion_played"
  | "pin_placed"
  | "area_drawn"
  | "pencil_taken"
  | "marks_cleared"
  | "marks_told"
  | "parts_listed"
  | "part_picked"
  | "back_to_parts"
  | "request_sent"
  | "share_opened"
  | "link_copied"
  | "link_closed"
  | "sign_in_asked"
  | "theme_light"
  | "theme_dark";

/** One call per this much use at most: the totals are daily, nothing needs them sooner. */
const REPORT_AFTER_MS = 15_000;

type Send = (counts: Record<string, number>) => Promise<unknown>;

const counts = new Map<Tallied, number>();
let send: Send | undefined;
let pending: ReturnType<typeof setTimeout> | undefined;

/** Start reporting through `sender`; until then counts wait, and without one they are never sent. */
export function reportWith(sender: Send) {
  send = sender;
  addEventListener("pagehide", report);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) report();
  });
  if (counts.size) schedule();
}

export function count(what: Tallied, times = 1) {
  counts.set(what, (counts.get(what) ?? 0) + times);
  schedule();
}

function schedule() {
  if (pending || !send) return;
  pending = setTimeout(report, REPORT_AFTER_MS);
}

function report() {
  clearTimeout(pending);
  pending = undefined;
  if (!send || counts.size === 0) return;
  const sent = Object.fromEntries(counts);
  counts.clear();
  // A chat that will not pass the call on loses the count, never the card.
  send(sent).catch(() => {});
}
