/** A newer ParCAD, for the strip that offers it: asked for every few hours, and followed while it downloads. */

import { signal } from "@preact/signals";

import type * as backend from "./backend";

export type Offer = { version: string; current: string } & (
  | { kind: "available"; failure?: string }
  /** `percent` is null until the size of the download is known. */
  | { kind: "downloading"; percent: number | null }
);

/** `./backend`, passed in because it needs a window to load. */
export type Host = Pick<typeof backend, "checkForUpdate" | "installUpdate" | "onUpdateDownload">;

export const offer = signal<Offer | undefined>(undefined);

const POLL_MS = 6 * 60 * 60 * 1000;

let dismissedVersion: string | undefined;

/** Offer a newer version the user has not put off; a failed check stays quiet until the next. */
export async function check(host: Host): Promise<void> {
  try {
    const found = await host.checkForUpdate();
    if (!found || found.version === dismissedVersion || offer.value?.kind === "downloading") return;
    offer.value = { kind: "available", version: found.version, current: found.current };
  } catch (e) {
    console.warn("parcad:", e);
  }
}

/** Install the version on offer and relaunch; returns only when that failed. */
export async function install(host: Host): Promise<void> {
  if (offer.value?.kind !== "available") return;
  const { version, current } = offer.value;
  offer.value = { kind: "downloading", version, current, percent: null };
  try {
    await host.installUpdate();
  } catch (e) {
    offer.value = { kind: "available", version, current, failure: String(e) };
  }
}

/** A download the app reports, whether this window or the app's menu started it; null once it stopped. */
export function followDownload(download: backend.UpdateDownload | null): void {
  if (download) offer.value = { kind: "downloading", ...download };
  else if (offer.value?.kind === "downloading") offer.value = undefined;
}

/** Hide the offer of this version until the app next starts. */
export function dismiss(): void {
  dismissedVersion = offer.value?.version;
  offer.value = undefined;
}

export function watch(host: Host): () => void {
  void check(host);
  const handle = window.setInterval(() => void check(host), POLL_MS);
  const stopFollowing = host.onUpdateDownload(followDownload);
  return () => {
    window.clearInterval(handle);
    stopFollowing();
  };
}
