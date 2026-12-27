/**
 * What a load of ParCAD web carries into the account: the browser's own parts
 * and the open one through a sign-in, and a copy of a shared part from its page.
 */

import { SignInEnded, type Account, type Carried } from "./account";
import type { ProjectList } from "./project-list";
import { flatten, freePath, leafOf, parentOf, partsToBring, route, sourceOf } from "./projects";

/** What a sign-in brought into the account, for the page that returns from it. */
export interface Brought {
  /** The part to open: the one that was on screen, where it is now. */
  path?: string;
  /** What the editor held of it, when that was not saved. */
  typed?: string;
  /** How many of the browser's parts are now the account's. */
  count: number;
  /** Whether `path` is a copy of a shared part. */
  copied?: boolean;
  /** Why some did not come, when some did not. */
  left?: string;
}

/** The two hosts parts go between. */
export interface Hosts {
  /** The account's parts. */
  list(): Promise<ProjectList>;
  create(name: string, script: string): Promise<string>;
  /** Copy a shared part into the account, and say what the copy is called. */
  copyShared(link: string): Promise<string>;
  /** The host in this browser, which keeps the parts of a visitor signed out. */
  tab(): Promise<{ seedScripts(): string[]; request(route: string, init: RequestInit): Promise<Response> }>;
}

/**
 * What the sign-in that loaded this page brought, now in the account.
 *
 * The browser's own parts become parts of the account, each once: what the
 * visitor made or changed, under the names they had or the next free ones. An
 * example nobody touched is not the visitor's, and the account has its own. A
 * part of the account whose sign-in ended comes back as itself, with what was
 * typed. `copy` is the link of a shared part whose page led here, and its copy
 * is the part to open then. Undefined on every load that nothing was carried
 * into.
 */
export async function broughtInto(account: Account, copy: string | undefined, hosts: Hosts): Promise<Brought | undefined> {
  const carried = account.carried();
  if (!carried) return copy ? withCopy(copy, { count: 0 }, hosts) : undefined;
  try {
    if (carried.as === "edits" && carried.open) return { path: carried.open.name, typed: carried.open.script, count: 0 };
    if (carried.as === "edits") return copy ? await withCopy(copy, { count: 0 }, hosts) : undefined;
    const brought = await bring(account, carried.open, hosts);
    return copy ? await withCopy(copy, brought, hosts) : brought;
  } finally {
    // Once, whatever came of it: what cannot be brought must not be tried again on every load.
    account.settle();
  }
}

async function withCopy(link: string, brought: Brought, hosts: Hosts): Promise<Brought> {
  try {
    return { ...brought, path: await hosts.copyShared(link), typed: undefined, copied: true };
  } catch (failed) {
    // The next sign-in takes it along.
    if (failed instanceof SignInEnded) throw failed;
    const left = `the shared part was not copied: ${(failed as Error).message}`;
    return { ...brought, left: brought.left ? `${left}\n${brought.left}` : left };
  }
}

async function bring(to: Account, open: Carried["open"], hosts: Hosts): Promise<Brought> {
  const listed = await hosts.list();
  const taken = new Set(listed.projects);
  /** Where each script is in the account, by digest: what was there, and what this puts there. */
  const there = new Map(flatten(listed.tree).map((part) => [part.source, part.path]));
  const place = async (name: string, script: string, source: string) => {
    const path = freePath(taken, parentOf(name), leafOf(name));
    await hosts.create(path, script);
    taken.add(path);
    there.set(source, path);
    return path;
  };

  let count = 0;
  let left: string | undefined;
  const mine: string[] = [];
  try {
    const tab = await hosts.tab();
    const examples = new Set(await Promise.all(tab.seedScripts().map(sourceOf)));
    const kept = await tab.request("projects", { method: "GET" });
    // Each script is read and its digest taken here: a tab that has kept an older host lists none.
    const scripts = new Map<string, string>();
    const browser = await Promise.all(
      flatten(((await kept.json()) as ProjectList).tree).map(async (part) => {
        const read = await tab.request(`projects/${route(part.path)}`, { method: "GET" });
        const script = ((await read.json()) as { script: string }).script;
        scripts.set(part.path, script);
        return { ...part, source: await sourceOf(script) };
      }),
    );
    for (const part of partsToBring(browser, { examples, there: new Set(there.keys()), before: new Set(to.brought()) })) {
      await place(part.path, scripts.get(part.path)!, part.source);
      mine.push(part.source);
      count += 1;
    }
  } catch (failed) {
    left = `not every part of this browser reached your account on ${to.host}: ${(failed as Error).message}\nThe rest are still in this browser: sign out to open them.`;
  }
  to.bring(mine);

  if (!open) return { count, left };
  const source = await sourceOf(open.script);
  // The very script, wherever it is now; an example by its name; and only then a new part.
  const path = there.get(source) ?? (taken.has(open.name) ? open.name : await place(open.name, open.script, source).catch(() => undefined));
  return { path, count, left };
}
