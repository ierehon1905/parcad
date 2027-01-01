/**
 * Pictures of parts that have none yet, which the server draws for the cards a
 * person can see: a few at a time from the top of the screen down, and those that
 * take long after all that do not. A card scrolled away is not waited for, and a
 * part being opened goes before them all.
 */

/** What `view_part` answers to `draw` (`parts_page::draw`). A part it names nowhere was not reached. */
export interface Drawn {
  pictures?: Record<string, string>;
  /** Parts that take longer than one of several is given; asked for alone, a part is given more. */
  slow?: string[];
  /** Parts there is no picture to be had of. */
  undrawable?: string[];
  /** The account's build time is half spent, and the rest is left for the person. */
  enough?: boolean;
}

/** Few at first, so that the first pictures are soon there; then as many as the server takes, since each call is one of the builds an account has in a minute. */
const FIRST = 4;
const AT_ONCE = 12;
/** A call lost is made again after this long, each time longer, and given up after so many in a row. */
const RETRY_MS = 5_000;
const GIVE_UP = 3;

export interface Asking {
  ask: (paths: string[], signal: AbortSignal) => Promise<Drawn>;
  /** Settles once the page is where a person sees it. */
  inSight: () => Promise<void>;
  pause: (ms: number) => Promise<void>;
  /** Pictures by card key, and the keys that will have none. */
  drew: (pictures: Map<string, string>, without: string[]) => void;
  /** No more will be drawn. */
  ended: () => void;
}

/** A card on the screen: one part can have two, among the recent and in its folder. */
export interface Card {
  key: string;
  path: string;
  /** How far down the page it is, for the order. */
  place: () => number;
}

export class CardDrawing {
  private readonly cards = new Set<Card>();
  private readonly settled = new Set<string>();
  private readonly slow = new Set<string>();
  private running = false;
  private held = false;
  private over = false;
  private atOnce = FIRST;
  private call = new AbortController();

  constructor(private readonly around: Asking) {}

  appear(card: Card) {
    this.cards.add(card);
    // The cards of one screen are seen one after another in one frame, and are put in order together.
    setTimeout(() => void this.run());
  }

  leave(card: Card) {
    this.cards.delete(card);
  }

  /** Let the server go at once: the person opened a part. */
  hold() {
    this.held = true;
    this.call.abort();
  }

  resume() {
    this.held = false;
    void this.run();
  }

  private next(): Card[] {
    const waiting = new Map<string, Card>();
    const inOrder = [...this.cards].map((card) => ({ card, place: card.place() })).sort((a, b) => a.place - b.place);
    for (const { card } of inOrder) if (!this.settled.has(card.key) && !waiting.has(card.key)) waiting.set(card.key, card);
    const quick = [...waiting.values()].filter((card) => !this.slow.has(card.key));
    return quick.length ? quick.slice(0, this.atOnce) : [...waiting.values()].slice(0, 1);
  }

  private async run() {
    if (this.running || this.over) return;
    this.running = true;
    let lost = 0;
    while (!this.held) {
      await this.around.inSight();
      const batch = this.next();
      if (this.held || !batch.length) break;
      this.call = new AbortController();
      const { signal } = this.call;
      const reply = await this.around.ask(batch.map((card) => card.path), signal).catch(() => undefined);
      if (signal.aborted && !reply) continue;
      if (!reply) {
        lost += 1;
        if (lost === GIVE_UP) return this.end();
        await this.around.pause(RETRY_MS * lost);
        continue;
      }
      lost = 0;
      this.atOnce = AT_ONCE;
      if (!this.take(batch, reply) || reply.enough) return this.end();
    }
    this.running = false;
  }

  /** Hand on what came; false when it says nothing of any card asked for. */
  private take(batch: Card[], reply: Drawn): boolean {
    const pictures = new Map<string, string>();
    const without: string[] = [];
    let later = 0;
    for (const { key, path } of batch) {
      const picture = reply.pictures?.[path];
      if (picture) pictures.set(key, picture);
      else if (reply.undrawable?.includes(path)) without.push(key);
      else if (reply.slow?.includes(path) && !this.slow.has(key)) {
        this.slow.add(key);
        later += 1;
      }
    }
    for (const key of [...pictures.keys(), ...without]) this.settled.add(key);
    this.around.drew(pictures, without);
    return pictures.size + without.length + later > 0;
  }

  private end() {
    this.over = true;
    this.running = false;
    this.around.ended();
  }
}
