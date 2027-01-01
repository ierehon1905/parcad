/**
 * The photo traced by this page, on the graphics card of whoever looks: for a
 * window whose host has no renderer of its own to follow the camera with, as
 * ParCAD web's has not, signed in or out. The host sends the part on its stage
 * and `photo-tracer.ts` does the rest, as it does in a chat.
 */

import { computed, effect, signal } from "@preact/signals";

import * as backend from "./backend";
import { card, follow, PHOTO_FORMAT, whyNoCard, type Following } from "./photo-tracer";
import { dress, failed, offer, settled } from "./photo-view";
import * as S from "./state";
import type { DressOffer } from "./ui/photo-dress";
import type { Viewport } from "./viewport";

/** Whether this page may draw on a graphics card, once it has been asked for. */
const hasCard = signal<boolean | undefined>(undefined);
/** The host's own renderer comes first where it has one. */
const leftToPage = computed(() => offer.value?.live !== true && offer.value?.in_page === true);
/** Whether the photo here is this page's to trace. */
export const tracedHere = computed(() => leftToPage.value && hasCard.value === true);
/** Why this browser gets no photo, where another would. */
export const missingHere = computed(() => {
  if (!leftToPage.value || hasCard.value !== false) return undefined;
  return whyNoCard(navigator) + (offer.value?.available ? " Export has a still photo of this view." : "");
});
/** What there is to pick from, with the first photo. */
export const offers = signal<DressOffer | undefined>(undefined);
/** Until the first picture of the part as it is now asked for. */
export const preparing = signal(false);
/** Counts the photos asked for: each is a wait of its own. */
export const photosAsked = signal(0);

let following: Following | undefined;

/** Asks for the card once a host says it leaves the tracing to the page. */
export function lookForCard() {
  if (offer.peek()?.in_page && !offer.peek()?.live) void card().then((found) => (hasCard.value = found !== undefined));
}

const inSight = () =>
  new Promise<void>((seen) => {
    if (!document.hidden) return seen();
    document.addEventListener("visibilitychange", () => seen(), { once: true });
  });

/** Draws the photo into `canvas` until the returned stop. */
export function followHere(viewport: Viewport, canvas: HTMLCanvasElement): () => void {
  let asked = 0;
  let taken = "";
  const say = (err: unknown) => {
    failed.value = err instanceof Error ? err.message : String(err);
  };
  async function take(graph: unknown, how: ReturnType<typeof dress>) {
    const mine = ++asked;
    preparing.value = true;
    photosAsked.value++;
    settled.value = false;
    try {
      const [gpu, photo] = await Promise.all([card(), backend.photoScene(graph, how)]);
      if (mine !== asked) return;
      if (!gpu) throw new Error("this browser took its graphics card back; reload the page");
      if (photo.format !== PHOTO_FORMAT) throw new Error("the page and its server are of different versions; reload the page");
      offers.value = photo.offers;
      failed.value = undefined;
      // The photo before stays on screen until this one's first picture.
      if (following) following.wear(photo);
      else
        following = follow(gpu, photo, viewport, canvas, {
          inSight,
          failed(why) {
            following = undefined;
            say(why);
          },
          settled: (yes) => (settled.value = yes),
        });
    } catch (err) {
      if (mine !== asked) return;
      taken = "";
      say(err);
    } finally {
      if (mine === asked) preparing.value = false;
    }
  }
  const unwatch = effect(() => {
    const graph = S.lastGraph.value;
    const how = dress();
    if (!graph) return;
    // A part being opened is run and dressed more than once, to the same: each photo is a build on a hosted account.
    const now = JSON.stringify([graph, how]);
    if (now === taken) return;
    taken = now;
    void take(graph, how);
  });
  return () => {
    asked++;
    unwatch();
    following?.stop();
    following = undefined;
    preparing.value = false;
    failed.value = undefined;
    settled.value = false;
  };
}

export const pictureHere = (): Promise<Blob | null> => following?.png() ?? Promise.resolve(null);
