import { beforeEach, expect, test } from "bun:test";
import * as updates from "./updates";

const found = { version: "0.0.2", current: "0.0.1", notes: null };
const available = { kind: "available", version: "0.0.2", current: "0.0.1" } as const;

const host = (over: Partial<updates.Host> = {}): updates.Host => ({
  checkForUpdate: async () => found,
  installUpdate: async () => {},
  onUpdateDownload: () => () => {},
  ...over,
});

beforeEach(() => {
  updates.offer.value = undefined;
});

test("says nothing when there is nothing newer or the check failed", async () => {
  await updates.check(host({ checkForUpdate: async () => null }));
  await updates.check(host({ checkForUpdate: () => Promise.reject("no network") }));
  expect(updates.offer.value).toBeUndefined();
});

test("offers a newer version once, until the user puts it off", async () => {
  await updates.check(host());
  expect(updates.offer.value).toEqual(available);
  updates.dismiss();
  await updates.check(host());
  expect(updates.offer.value).toBeUndefined();
});

test("a version that did not install stays on offer with the reason", async () => {
  updates.offer.value = available;
  const refusing = host({
    installUpdate: async () => {
      updates.followDownload(null);
      throw "bad signature";
    },
  });
  await updates.install(refusing);
  expect(updates.offer.value).toEqual({ ...available, failure: "bad signature" });
});

test("follows a download the menu started, which no check interrupts, and goes when it stops", async () => {
  const download = { version: "0.0.3", current: "0.0.1", percent: 40 };
  updates.followDownload(download);
  await updates.check(host());
  expect(updates.offer.value).toEqual({ kind: "downloading", ...download });
  updates.followDownload(null);
  expect(updates.offer.value).toBeUndefined();
});
