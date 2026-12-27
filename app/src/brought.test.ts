import { expect, test } from "bun:test";

import { SignInEnded, type Account, type Carried } from "./account";
import { broughtInto, type Hosts } from "./brought";

const LINK = "twisted-vase-7hq2mk9xw4dn";

/** An account with nothing in it, a browser with nothing in it, and what the page did to them. */
function stand(carried: Carried | null, copyShared: Hosts["copyShared"] = async () => "Twisted vase") {
  const did: string[] = [];
  const account = {
    host: "mcp.example.test",
    carried: () => carried,
    settle: () => void did.push("settled"),
    brought: () => [],
    bring: () => {},
  } as unknown as Account;
  const hosts: Hosts = {
    list: async () => ({ projects: [], tree: [], directory: "." }),
    create: async (name) => (did.push(`created ${name}`), name),
    copyShared: async (link) => (did.push(`copied ${link}`), copyShared(link)),
    tab: async () => ({ seedScripts: () => [], request: async () => Response.json({ projects: [], tree: [], directory: "." }) }),
  };
  return { did, bring: (copy?: string) => broughtInto(account, copy, hosts) };
}

test("a load nothing was carried into brings nothing", async () => {
  const { did, bring } = stand(null);
  expect(await bring()).toBeUndefined();
  expect(did).toEqual([]);
});

test("a page of a shared part leads to its copy, signed in already", async () => {
  const { did, bring } = stand(null);
  expect(await bring(LINK)).toEqual({ count: 0, path: "Twisted vase", typed: undefined, copied: true });
  expect(did).toEqual([`copied ${LINK}`]);
});

test("and through a sign-in, which is settled once", async () => {
  const { did, bring } = stand({ as: "copy", copy: LINK });
  expect((await bring(LINK))?.path).toBe("Twisted vase");
  expect(did).toEqual([`copied ${LINK}`, "settled"]);
});

test("a part that is no longer shared says so, and the rest still came", async () => {
  const stopped = async () => {
    throw new Error("this part is no longer shared");
  };
  const { did, bring } = stand({ as: "copy", copy: LINK, open: { name: "clip", script: "return box(1, 1, 1);" } }, stopped);
  expect(await bring(LINK)).toEqual({ count: 0, path: "clip", left: "the shared part was not copied: this part is no longer shared" });
  expect(did).toEqual(["created clip", `copied ${LINK}`, "settled"]);
});

test("a sign-in that had ended takes the copy through the next one", async () => {
  const ended = async () => {
    throw new SignInEnded("sign in again");
  };
  await expect(stand(null, ended).bring(LINK)).rejects.toBeInstanceOf(SignInEnded);
  const { did, bring } = stand({ as: "edits", copy: LINK });
  expect((await bring(LINK))?.path).toBe("Twisted vase");
  expect(did).toEqual([`copied ${LINK}`, "settled"]);
});
