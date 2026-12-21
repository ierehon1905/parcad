/**
 * How much of a phone's window is left above its keyboard, steady while the
 * person types.
 *
 * iOS lays the keyboard over the page and tells it through the visual
 * viewport, in bursts: the height moves several times while the keyboard
 * slides, and the page is panned and zoomed on the way. Following every one of
 * those rebuilds the window around each keystroke, so a smaller height is
 * taken at once, since the keyboard covers the field otherwise, and a larger
 * one, or the page's own pan, only once it has stood still.
 */

/** A browser's own bars come and go by less than this; a keyboard never does. */
const KEYBOARD_AT_LEAST = 80;
const STEADY_MS = 150;

export interface Seen {
  /** The visual viewport's height, in the page's pixels as zoomed. */
  height: number;
  scale: number;
  /** The page's height with no keyboard: the layout viewport's, since iOS moves `innerHeight` with the keyboard and the pan. */
  page: number;
  /** How far the page stands from its top, scrolled or panned. */
  panned: number;
}

/** The height left above the keyboard, or undefined where nothing covers the page. Zoom is taken out: it covers nothing. */
export function leftAbove({ height, scale, page }: Seen): number | undefined {
  const seen = Math.round(height * scale);
  return page - seen > KEYBOARD_AT_LEAST ? seen : undefined;
}

/** Follow what `look` sees on each call of the returned function; `stop` forgets what was waiting. */
export function steadyHeight(look: () => Seen, take: (height: number | undefined) => void, toTop: () => void) {
  let taken: number | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const settle = () => {
    const seen = look();
    const now = leftAbove(seen);
    if (now !== taken) take((taken = now));
    // Nothing here scrolls the page itself: wherever the keyboard panned it to, it belongs at the top. A zoomed page is the person's to move.
    if (seen.scale === 1 && seen.panned !== 0) toTop();
  };
  const moved = () => {
    const now = leftAbove(look());
    if (now !== undefined && (taken === undefined || now < taken)) take((taken = now));
    clearTimeout(timer);
    timer = setTimeout(settle, STEADY_MS);
  };
  return { moved, stop: () => clearTimeout(timer) };
}
