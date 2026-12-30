/**
 * The page's one long wait on the server, which keeps the part on screen live:
 * it is answered the moment the part is saved again, its link changes or the
 * person signs in, so the page knows of each before a press asks for it.
 *
 * The wait is let go while the page is out of sight, so the server can tell
 * the model nobody is looking, and asked again on coming back, which catches up
 * at once on what happened meanwhile. One wait at a time, and none once another
 * part is shown.
 */

import type { Told } from "./share";
import type { Sight } from "./sight";

/** A failed wait is asked again after this long, each time longer up to the most: a server restarting or a laptop waking comes back. */
const RETRY_MS = 2_000;
const RETRY_MOST_MS = 30_000;
/** Given up after this many in a row where none was ever answered: a chat that refuses the call refuses it every time. */
const GIVE_UP = 4;
/** A wait answered "unchanged" sooner than this came from a host with no clock to wait on: ask again only after it. */
const FLOOR_MS = 1_500;

/** What the server answers a wait with (`watch_part`). */
export interface Waited {
  changed: boolean;
  version: string;
  /** None from a server older than the page. */
  sharing?: Told;
}

/** The page and the server, as the wait uses them. */
export interface Around {
  /** Undefined when nobody answered, or the chat refused the call. */
  ask(project: string, version: string, signal: AbortSignal): Promise<Waited | undefined>;
  heard(project: string, sharing: Told | undefined): void;
  /** Draw the part as it is now saved. Drawn, it is watched by a wait of its own. */
  redraw(project: string, version: string): Promise<"drawn" | "refused" | "lost">;
}

export class Wait {
  private run = 0;
  /** Whether this chat has ever passed a wait on and brought its answer back. */
  private answered = false;
  private letGo = () => {};
  private first: Promise<unknown> = Promise.resolve();

  constructor(
    private readonly sight: Sight,
    private readonly around: Around,
    private readonly rest: (ms: number) => Promise<unknown> = pause,
  ) {}

  /**
   * Make a call without queueing behind the wait: a chat that relays a page's
   * calls one at a time would hold it until the wait ends. The wait is let go,
   * and asked again once this call has answered.
   */
  ahead<T>(call: () => Promise<T>): Promise<T> {
    this.letGo();
    const answer = call();
    this.first = answer.catch(() => undefined);
    return answer;
  }

  stop() {
    this.run += 1;
    this.letGo();
  }

  async on(project: string, version: string) {
    const run = ++this.run;
    let failed = 0;
    const restAfterFailure = () => {
      failed += 1;
      return this.rest(Math.min(RETRY_MS * 2 ** (failed - 1), RETRY_MOST_MS));
    };
    while (run === this.run && (this.answered || failed < GIVE_UP)) {
      await this.sight.inSight();
      await this.first;
      if (run !== this.run) return;
      const leave = new AbortController();
      this.letGo = () => leave.abort();
      const gone = () => {
        if (!this.sight.seen) leave.abort();
      };
      this.sight.addEventListener("change", gone);
      const asked = Date.now();
      const reply = await this.around.ask(project, version, leave.signal);
      this.sight.removeEventListener("change", gone);
      if (run !== this.run) return;
      if (leave.signal.aborted) continue;
      if (!reply) {
        await restAfterFailure();
        continue;
      }
      this.answered = true;
      this.around.heard(project, reply.sharing);
      if (reply.changed) {
        const outcome = await this.around.redraw(project, reply.version);
        // A save that does not build is waited past: the next one may.
        if (run !== this.run) return;
        if (outcome === "refused") version = reply.version;
        if (outcome === "lost") await restAfterFailure();
        continue;
      }
      failed = 0;
      const quick = Date.now() - asked;
      if (quick < FLOOR_MS) await this.rest(FLOOR_MS - quick);
    }
  }
}

export function pause(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
