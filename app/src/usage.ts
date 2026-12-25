/**
 * What people do in ParCAD web, for parcad.dev's anonymous daily totals.
 *
 * Only the site's own build counts anything: the desktop app, `parcad serve`
 * and a ParCAD web somebody else hosts name no address, and send nothing. The
 * names are `edge/src/counted.ts`; each is counted once per page load.
 */

import { effect } from "@preact/signals";

import { arrivedFrom, counter, onPhone } from "../../edge/client/counter";
import type { Step } from "../../edge/src/counted";
import { accountDoor } from "./backend";
import { DID_NOT_START } from "./page/start-failure";
import * as S from "./state";

const to: string | undefined = import.meta.env.VITE_PARCAD_PAGE === "1" ? import.meta.env.VITE_PARCAD_COUNTS : undefined;

const signedIn = accountDoor?.signedIn ?? false;

export const count: (step: Step<"web">) => void = to ? counter(signedIn ? "account" : "web", to) : () => {};

/** Long enough for a line to be finished: a part half typed does not build, and that is no failure. */
const FAILURE_STANDS_MS = 10_000;

/** Count a build that failed, once `edits` says nobody has edited past it. */
export function countFailure(e: unknown, edits: () => number) {
  if (e instanceof Error && e.message.includes(DID_NOT_START)) return count("kernel_failed");
  const failedAt = edits();
  setTimeout(() => {
    if (edits() === failedAt) count("build_failed");
  }, FAILURE_STANDS_MS);
}

/** Count this page load and where it came from, and from here on the views that are opened. */
export function watchUsage(): () => void {
  if (!to) return () => {};
  count("opened");
  if (onPhone()) count("opened_on_phone");
  // Signed in, a page load mostly came from the sign-in, and says nothing of where the person did.
  const from = signedIn ? undefined : arrivedFrom(import.meta.env.BASE_URL);
  if (from) count(from);
  return effect(() => {
    if (S.printView.value) count("print_view");
    if (S.photoView.value) count("photo_view");
    if (S.sectionAxis.value) count("section");
  });
}
