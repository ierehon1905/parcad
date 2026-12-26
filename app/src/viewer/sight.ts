/**
 * Whether the page is where a person can see it: a side pane slid shut or a
 * chat tab in the background leaves the page alive but out of sight, and a
 * view out of sight must not be the one a change is left to.
 */

/** How often a page that thinks itself out of sight looks again. */
export const LOOK_AGAIN_MS = 1_000;

export class Sight extends EventTarget {
  private onScreen = true;
  seen = true;

  /** `shows` is what the page knows of itself; `ask` has the browser say anew, through `heard`, whether it is on the screen. */
  constructor(
    private readonly shows: () => boolean,
    private readonly ask: () => void,
    private readonly later: (then: () => void, ms: number) => unknown = (then, ms) => setTimeout(then, ms),
  ) {
    super();
  }

  heard(onScreen: boolean) {
    this.onScreen = onScreen;
    this.look();
  }

  /** A hand on the page has it before their eyes, whatever the browser said. */
  touched = () => this.heard(true);

  /** A page hidden as it loads can be told it is off the screen and never that it is back, so each change asks anew. */
  again = () => {
    this.ask();
    this.look();
  };

  /** Settles once the page is in sight, at once if it is. */
  inSight(): Promise<void> {
    if (this.seen) return Promise.resolve();
    return new Promise((resolve) => {
      const back = () => {
        if (!this.seen) return;
        this.removeEventListener("change", back);
        resolve();
      };
      this.addEventListener("change", back);
    });
  }

  private look() {
    const now = this.onScreen && this.shows();
    if (now === this.seen) return;
    this.seen = now;
    this.dispatchEvent(new Event("change"));
    if (!now) this.keepLooking();
  }

  private keepLooking() {
    this.later(() => {
      if (this.seen) return;
      this.again();
      if (!this.seen) this.keepLooking();
    }, LOOK_AGAIN_MS);
  }
}

/** The page's own sight. */
export function ofThisPage(): Sight {
  const crossing = new IntersectionObserver((entries) => sight.heard(entries.at(-1)?.isIntersecting ?? false));
  const ask = () => {
    crossing.unobserve(document.body);
    crossing.observe(document.body);
  };
  // The frame's own width too: a page loaded with none is told of no crossing once it is given some.
  const sight = new Sight(() => innerWidth > 0 && document.visibilityState === "visible", ask);
  crossing.observe(document.body);
  addEventListener("resize", sight.again);
  document.addEventListener("visibilitychange", sight.again);
  addEventListener("pointerdown", sight.touched, true);
  return sight;
}
