/**
 * The open part's last picture, for the viewport to show until the part itself is drawn.
 *
 * `ui/part-arriving.tsx` draws it. A part drawn sooner than `SHOWN_AFTER_MS`
 * never shows one: most parts build faster than a picture can fade in and out.
 */

import { computed, effect, signal } from "@preact/signals";
import * as backend from "./backend";
import * as S from "./state";

export const SHOWN_AFTER_MS = 300;
/** How long the picture takes to fade off the part; `part-arriving.tsx` fades it over the same. */
export const FADE_MS = 400;

/** The open part's picture; no `url` until it is fetched and the wait is long enough to show it. */
export const picture = signal<{ path: string; url?: string } | undefined>(undefined);

/** The open part has yet to be drawn, and its build has not failed. */
export const waiting = computed(
  () => S.openPath.value !== undefined && S.drawnPath.value !== S.openPath.value && S.status.value.tone !== "failed",
);

/** The wait has gone on for `SHOWN_AFTER_MS`. */
export const late = signal(false);

const release = (url: string | undefined | null) => void (url?.startsWith("blob:") && URL.revokeObjectURL(url));

function takeDown() {
  release(picture.peek()?.url);
  picture.value = undefined;
}

/** Follow the open part: its picture up while it is waited for, and down once it has faded. */
export function watch(): () => void {
  return effect(() => {
    const path = S.openPath.value;
    if (!waiting.value || path === undefined) {
      const fading = setTimeout(takeDown, FADE_MS);
      return () => clearTimeout(fading);
    }
    let left = false;
    const longEnough = new Promise<void>((resolve) => {
      setTimeout(() => {
        if (!left) late.value = true;
        resolve();
      }, SHOWN_AFTER_MS);
    });
    if (picture.peek()?.path !== path) takeDown();
    const pictured = S.projects.peek()?.parts.find((part) => part.path === path)?.thumbnail;
    // One still up is of a build that failed just now.
    if (pictured && !picture.peek()?.url) {
      picture.value = { path };
      void Promise.all([backend.projectPreview(path), longEnough]).then(([url]) => {
        if (left) return release(url);
        if (url) picture.value = { path, url };
        else takeDown();
      });
    }
    return () => {
      left = true;
      late.value = false;
    };
  });
}
