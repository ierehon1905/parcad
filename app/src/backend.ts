/**
 * The one way the editor reaches the host.
 *
 * There are four transports and deliberately no second behaviour. Inside the
 * desktop webview a call goes over Tauri IPC; in a browser it goes to the API
 * the desktop process hosts on a local port, which lands in the same Rust
 * functions; in ParCAD web the host is in the tab — `parcad-host` compiled
 * to WebAssembly in a Web Worker (`page/host.ts`), answering the same routes,
 * with the kernel in a worker of its own and parts kept in the browser's
 * storage; and ParCAD web signed in calls the same routes on a hosted ParCAD,
 * as the account an agent builds in (`account.ts`).
 * Nothing above this module may branch on which one it got — the
 * browser build used to serve a frozen geometry fixture, and every feature the
 * editor gated on `inTauri` was a difference the user had to learn.
 *
 * The one honest difference is where an export goes, and it is about the host,
 * not the model: the desktop writes a file, the browser downloads one. Both are
 * the same bytes from the same kernel, so `export*` reports what happened
 * rather than exposing the distinction as a capability.
 */

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { browser, eachEvent, signIn, signedIn, type Carried } from "./account";
import type { Said } from "./assistant-log";
import type { FontTable } from "./dsl";
import { asArrays, evaluatedFrom, evaluatedIn } from "./meshed";
import type { Eye } from "./viewport-helpers";
import { flatten, freePath, leafOf, parentOf, partsToBring, sourceOf } from "./projects";

/**
 * Is the Tauri bridge present, or are we a browser talking to the host?
 *
 * Deliberately not exported. It selects a transport and must never become a
 * condition anywhere else: the moment it is importable, it is a capability
 * check, and the two hosts start to differ again.
 */
const inTauri = "__TAURI_INTERNALS__" in window || "__TAURI__" in window;

/**
 * ParCAD web: a static site with its host in the page. Fixed when the site is
 * built (`vite build --mode web`), so the desktop bundle carries none of
 * it, and not exported for the same reason `inTauri` is not.
 */
const inPage = import.meta.env.VITE_PARCAD_PAGE === "1";

// The condition is repeated rather than read from `inPage` so the bundler can see
// it is constant and leave the page's modules out of every other build.
const page = (): Promise<typeof import("./page")> =>
  import.meta.env.VITE_PARCAD_PAGE === "1"
    ? import("./page")
    : Promise.reject(new Error("the page host exists only in the ParCAD web build"));

/**
 * The hosted ParCAD this site signs in to, e.g. `https://mcp.parcad.dev`: set
 * when the site is built, and read by no other build.
 */
const accountServer: string | undefined =
  import.meta.env.VITE_PARCAD_PAGE === "1" ? import.meta.env.VITE_PARCAD_ACCOUNT?.replace(/\/+$/, "") || undefined : undefined;

const thisBrowser = () => browser(new URL(import.meta.env.BASE_URL, location.origin).href);

/**
 * The account this page loaded signed in to. Fixed for the page's life:
 * signing in returns by a navigation and signing out reloads, so no part is
 * half in the tab and half on the server.
 */
const account = accountServer ? signedIn(accountServer, thisBrowser()) : null;

/** The host is in this tab: ParCAD web, signed out. */
const inTab = inPage && !account;

const NOT_ANSWERING =
  "the parcad desktop process is not answering.\n" +
  "It hosts this page and its geometry kernel; start it with:\n" +
  "  cd app && bun run tauri dev";

const sending = (method: string, body: unknown, accept?: string): RequestInit => ({
  method,
  headers: { "content-type": "application/json", ...(accept && { accept }) },
  body: JSON.stringify(body),
});

/** Nothing answered: the host is away or the network is, and asking again later may do. */
export class NotAnswering extends Error {}

/**
 * Ask the host over HTTP.
 *
 * Same-origin: the page was served by the host it is calling, so there is no
 * port to configure and no cross-origin request to permit. Under `vite dev` the
 * dev server proxies `/api` to the desktop port, which keeps that true.
 */
async function request(route: string, init: RequestInit, refused: string): Promise<Response> {
  let response: Response;
  if (inTab) {
    response = await (await page()).host.request(route, init);
  } else if (account) {
    try {
      response = await account.request(route, init);
    } catch (failed) {
      // `fetch` rejects with a TypeError when nothing answered; anything else already names its fix.
      if (!(failed instanceof TypeError)) throw failed;
      throw new NotAnswering(`${account.host} is not answering. Your parts there are as you left them: try again in a moment.`);
    }
  } else {
    try {
      response = await fetch(`/api/${route}`, init);
    } catch {
      throw new NotAnswering(NOT_ANSWERING);
    }
  }
  if (!response.ok) {
    // The service layer writes messages that name the fix. Show them whole
    // rather than replacing them with a status code.
    const detail = await response
      .json()
      .then((body) => (body as { error?: string }).error)
      .catch(() => undefined);
    throw new Error(detail ?? `${refused} (${response.status})`);
  }
  return response;
}

const send = async <T>(route: string, init: RequestInit): Promise<T> =>
  (await request(route, init, "the host refused the request")).json() as Promise<T>;

const post = <T>(route: string, body: unknown) => send<T>(route, sending("POST", body));
const get = <T>(route: string) => send<T>(route, { method: "GET" });
const put = <T>(route: string, body: unknown) => send<T>(route, sending("PUT", body));

const download = async (route: string, body: unknown): Promise<Blob> =>
  (await request(route, sending("POST", body), "the export failed")).blob();

function save(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  URL.revokeObjectURL(url);
}

/** One part, as much as the host can say without evaluating it. */
export interface ProjectPart {
  kind: "part";
  /** The leaf, for a label. */
  name: string;
  /** Slash-separated from the project root. This is the id everything takes. */
  path: string;
  /** The manifest's title, or the file stem made readable. Never empty. */
  title: string;
  /** False for a loose `.js`, which cannot carry a title or a thumbnail. */
  bundle: boolean;
  /** The script's digest: what a thumbnail must have been drawn from to be current. */
  source: string;
  /** The `preview.png` there is to ask for, and what it was drawn from; null when there is none. */
  thumbnail: Drawn | null;
  tags: string[];
  /** Bodies the window hides when it opens the part, kept in its folder; absent when none are. */
  hidden?: string[];
  /** Seconds since the epoch, from the file itself. */
  modified: number | null;
  /** One of the parts a hosted server gives every account: saving it makes a copy of the account's own. */
  shipped?: boolean;
  /** In an account on a hosted server, the day (`YYYY-MM-DD`) this part is deleted unless it is opened, built or saved first. */
  expires?: string;
}

/** Both null for a picture from before thumbnails carried them. */
export interface Drawn {
  source: string | null;
  look: number | null;
}

export interface ProjectFolder {
  kind: "folder";
  name: string;
  path: string;
  children: ProjectEntry[];
}

export type ProjectEntry = ProjectFolder | ProjectPart;

export interface ProjectList {
  /** Every part, flattened — the same paths MCP lists. */
  projects: string[];
  /** The same parts with their folders, which is what the picker draws. */
  tree: ProjectEntry[];
  /** The folder on disk, so the UI can tell the user where their parts are. */
  directory: string;
  /** The part to open on a first visit, when this transport has an opinion. */
  preferred?: string;
}

export async function listProjects(): Promise<ProjectList> {
  if (inTauri) return invoke<ProjectList>("list_projects");
  const listed = await get<ProjectList>("projects");
  // A hosted server keeps its own layout to itself and answers `.`; where the parts are is the account.
  if (account) return { ...listed, directory: `your account on ${account.host}` };
  // The tab's host names a folder of a filesystem nobody can open; where the parts are is the browser.
  return inTab ? { ...listed, directory: "this browser" } : listed;
}

/**
 * A project path in a URL.
 *
 * `encodeURIComponent` would escape the separators, and the host's route is a
 * wildcard that expects real ones — a part in a folder would 404. Each segment
 * is escaped instead. The host re-validates whatever arrives; this is about
 * addressing, not safety.
 */
const route = (name: string) => name.split("/").map(encodeURIComponent).join("/");

export async function readProject(name: string): Promise<string> {
  return (await readProjectFiles(name)).script;
}

/** A project's part.js and every other file of it, by path. */
export interface ProjectFiles {
  script: string;
  files: Record<string, string>;
}

export async function readProjectFiles(name: string): Promise<ProjectFiles> {
  const project = inTauri
    ? await invoke<Partial<ProjectFiles>>("read_project", { name })
    : await get<Partial<ProjectFiles>>(`projects/${route(name)}`);
  return { script: project.script ?? "", files: project.files ?? {} };
}

/**
 * The glyph table of a font file in a part's folder, for the characters asked:
 * read and measured by the host in Rust, the same table the sandbox's
 * `readFont` hands the DSL. Refused, naming the fix, when the file is not there
 * or is not a font.
 */
export async function readFont(part: string, file: string, characters: string): Promise<FontTable> {
  return inTauri
    ? invoke<FontTable>("read_font", { name: part, file, characters })
    : post<FontTable>(`font/${route(part)}`, { file, characters });
}

/**
 * The script, and the README that lives beside it.
 *
 * They travel in one call because a README describing a shape the script no
 * longer builds is worse than no README. It is dropped silently for a loose
 * `.js`, which has nowhere to keep one.
 */
export interface Derived {
  readme?: string;
  /** The project's other files to write, by path. */
  files?: Record<string, string>;
  /** Files of the project to take out of it. */
  removed?: string[];
}

export async function saveProject(
  name: string,
  script: string,
  derived: Derived = {},
): Promise<string> {
  const body = { script, readme: derived.readme, files: derived.files ?? {}, removed: derived.removed ?? [] };
  const saved = inTauri
    ? await invoke<{ path: string }>("save_project", { name, ...body })
    : await put<{ path: string }>(`projects/${route(name)}`, body);
  return saved.path;
}

/** Refuses to overwrite. "New part" and "save" must not be the same call. */
export async function createProject(name: string, script: string): Promise<string> {
  const made = inTauri
    ? await invoke<{ path: string }>("create_project", { name, script })
    : await post<{ path: string }>(`projects/${route(name)}`, { op: "create", script });
  return made.path;
}

export async function createFolder(name: string): Promise<string> {
  const made = inTauri
    ? await invoke<{ path: string }>("create_folder", { name })
    : await post<{ path: string }>(`projects/${route(name)}`, { op: "folder" });
  return made.path;
}

/** Renames or moves; the two are one operation on disk and one here. */
export async function renameProject(name: string, to: string): Promise<string> {
  const moved = inTauri
    ? await invoke<{ path: string }>("rename_project", { name, to })
    : await post<{ path: string }>(`projects/${route(name)}`, { op: "rename", to });
  return moved.path;
}

/** The readable name, which is not the path. */
export async function setProjectTitle(name: string, title: string): Promise<void> {
  if (inTauri) {
    await invoke("set_project_title", { name, title });
    return;
  }
  await post(`projects/${route(name)}`, { op: "title", title });
}

/** Which bodies the window hides when it opens this part; a `.parcad` folder only. */
export async function setHiddenBodies(name: string, bodies: string[]): Promise<void> {
  if (inTauri) {
    await invoke("set_hidden_bodies", { name, bodies });
    return;
  }
  await post(`projects/${route(name)}`, { op: "hidden", bodies });
}

/** Moves to the project folder's `.trash`. Not an unlink — say so in the UI. */
export async function deleteProject(name: string): Promise<string> {
  const gone = inTauri
    ? await invoke<{ trashed: string }>("delete_project", { name })
    : await send<{ trashed: string }>(`projects/${route(name)}`, { method: "DELETE" });
  return gone.trashed;
}

/** Loose `.js` to `.parcad` folder, keeping the script byte for byte. */
export async function convertProject(name: string): Promise<string> {
  const made = inTauri
    ? await invoke<{ path: string }>("convert_project", { name })
    : await post<{ path: string }>(`projects/${route(name)}`, { op: "convert" });
  return made.path;
}

/**
 * Hand this part's source to the user's own editor: which file, and what took
 * it.
 *
 * The file is `part.js` itself — the authoritative one — and never a derived
 * file beside it. `opened_with` is the command the host actually ran, measured
 * rather than requested: `PARCAD_EDITOR` when it is set, and otherwise the
 * editor it found. See `service::open_in_editor` for why it is not simply
 * whatever the system opens a `.js` with.
 */
export interface Opened {
  path: string;
  opened_with: string;
}

export async function openProjectSource(name: string): Promise<Opened> {
  return inTauri
    ? await invoke<Opened>("open_project_source", { name })
    : await post<Opened>(`projects/${route(name)}`, { op: "open" });
}

/** The editor `openProjectSource` would hand the file to, as the titlebar shows it. */
export interface Editor {
  /** The app's name where there is an app, and otherwise the command. */
  name: string;
  /** The app's own icon as a PNG data URL, where the host could read one. */
  icon: string | null;
}

export function editor(): Promise<Editor | null> {
  return inTauri ? invoke<Editor | null>("editor") : get<Editor | null>("editor");
}

/**
 * Write a thumbnail of the script whose digest is `source`, without touching
 * the script. Refused when `part.js` has changed since.
 */
export async function saveProjectPreview(name: string, preview: string, source: string, look: number): Promise<void> {
  if (inTauri) {
    await invoke("save_project_preview", { name, preview, source, look });
    return;
  }
  await put(`preview/${route(name)}`, { preview, source, look });
}

/** A saved part built by the host, its script run in the host's sandbox rather than this page. */
export async function buildProject<T>(name: string): Promise<T> {
  if (inTab) return (await (await page()).host.buildProject(name)) as T;
  if (inTauri) return evaluatedIn<T>(await invoke<ArrayBuffer>("build_project", { name }));
  const response = await request(`built/${route(name)}`, { method: "GET", headers: { accept: asArrays } }, "could not build");
  return evaluatedFrom<T>(response);
}

/**
 * A part's thumbnail as something an `<img>` can take, or null when there is
 * none. Asked for one card at a time: the listing stays small, and a folder of
 * a hundred parts does not become a megabyte of base64 to draw a dozen tiles.
 */
export async function projectPreview(name: string): Promise<string | null> {
  try {
    if (inTauri) return await invoke<string>("project_preview", { name });
    const response = await request(`preview/${route(name)}`, { method: "GET" }, "no thumbnail");
    const blob = await response.blob();
    return URL.createObjectURL(blob);
  } catch {
    // A missing thumbnail is not an error worth showing anyone; the card falls
    // back to drawing the part's name.
    return null;
  }
}

/** What a sign-in brought into the account, for the page that returns from it. */
export interface Brought {
  /** The part to open: the one that was on screen, where it is now. */
  path?: string;
  /** What the editor held of it, when that was not saved. */
  typed?: string;
  /** How many of the browser's parts are now the account's. */
  count: number;
  /** Why some did not come, when some did not. */
  left?: string;
}

/**
 * What the sign-in that loaded this page brought, now in the account.
 *
 * The browser's own parts become parts of the account, each once: what the
 * visitor made or changed, under the names they had or the next free ones. An
 * example nobody touched is not the visitor's, and the account has its own. A
 * part of the account whose sign-in ended comes back as itself, with what was
 * typed. Undefined on every load that no sign-in carried anything into.
 */
export async function broughtParts(): Promise<Brought | undefined> {
  const carried = account?.carried();
  if (!account || !carried) return undefined;
  try {
    if (carried.as === "edits") return carried.open && { path: carried.open.name, typed: carried.open.script, count: 0 };
    return await bring(account, carried.open);
  } finally {
    // Once, whatever came of it: what cannot be brought must not be tried again on every load.
    account.settle();
  }
}

async function bring(to: NonNullable<typeof account>, open: Carried["open"]): Promise<Brought> {
  const listed = await get<ProjectList>("projects");
  const taken = new Set(listed.projects);
  /** Where each script is in the account, by digest: what was there, and what this puts there. */
  const there = new Map(flatten(listed.tree).map((part) => [part.source, part.path]));
  const place = async (name: string, script: string, source: string) => {
    const path = freePath(taken, parentOf(name), leafOf(name));
    await createProject(path, script);
    taken.add(path);
    there.set(source, path);
    return path;
  };

  let count = 0;
  let left: string | undefined;
  const mine: string[] = [];
  try {
    const tab = await page();
    const examples = new Set(await Promise.all(tab.host.seedScripts().map(sourceOf)));
    const kept = await tab.host.request("projects", { method: "GET" });
    // Each script is read and its digest taken here: a tab that has kept an older host lists none.
    const scripts = new Map<string, string>();
    const browser = await Promise.all(
      flatten(((await kept.json()) as ProjectList).tree).map(async (part) => {
        const read = await tab.host.request(`projects/${route(part.path)}`, { method: "GET" });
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

/** What the host has seen an agent do on the MCP endpoint it also serves. */
export interface McpStatus {
  /** Sessions that handshook and have not hung up or gone silent. */
  clients: number;
  /** The most recent client's own name and version. */
  client: string | null;
  tool_calls: number;
  last_tool: string | null;
  /** Seconds since the last request; null if there has never been one. */
  idle_secs: number | null;
  url: string;
}

/**
 * Whether agents reach this window's host through a relay link it has to be
 * given, rather than an endpoint a client can already find: ParCAD web with
 * its host in the tab. Signed in, the host is the hosted server agents connect to.
 */
export const mcpThroughRelay = inTab;

/**
 * Whether each build is counted against a budget: an account on a hosted
 * server has so many build-seconds a day, which its agent draws on too. The
 * window then builds what the user opens or edits and nothing on its own.
 */
export const buildsAreCounted = account !== null;

/** Whether the kernel runs in this page, one worker for every build. */
export const kernelInPage = inTab;

/** Whether this window is a page of the site, which leads on to the installed app. */
export const onTheWeb = inPage;

/** The way in to an account on a hosted ParCAD, and out of it. */
export interface AccountDoor {
  /** The hosted server's name. */
  host: string;
  /** Whether this page shows the account's parts; false, it shows this browser's own. */
  signedIn: boolean;
  /** The address the user signed in with; null when signed out, or when the sign-in carries none. */
  who(): Promise<string | null>;
  /** Leave for the server's sign-in page; the page it returns to is signed in, and opens `carrying`. */
  signIn(carrying?: Carried): Promise<void>;
  signOut(): Promise<void>;
  /** Call `listener` once a signed-in page's sign-in has ended and only signing in again opens the account. */
  onEnded(listener: () => void): void;
}

/**
 * Null wherever there is no account to sign in to: the desktop, a browser on
 * a local host, and a site built without `VITE_PARCAD_ACCOUNT`.
 */
export const accountDoor: AccountDoor | null = accountServer
  ? {
      host: new URL(accountServer).host,
      signedIn: account !== null,
      who: () => account?.who() ?? Promise.resolve(null),
      signIn: (carrying) => signIn(accountServer, thisBrowser(), carrying),
      signOut: () => account?.signOut() ?? Promise.resolve(),
      onEnded: (listener) => account?.onEnded(listener),
    }
  : null;

/**
 * Whether a part is a file on the machine the user is sitting at, so something
 * else can be pointed at it.
 *
 * True of both local transports, which share one project folder with the user's
 * filesystem and with agents. ParCAD web keeps its parts in the browser's
 * storage or in an account on a server, where there is no path to give an
 * editor — so `openProjectSource`
 * is not a thing that fails there, it is a thing that does not exist, and the
 * button for it is not drawn. See CLAUDE.md, "A control that cannot do
 * anything is deleted, not dimmed".
 */
export const partsAreFiles = !inPage;

export function mcpStatus(): Promise<McpStatus> {
  return inTauri ? invoke<McpStatus>("mcp_status") : get<McpStatus>("mcp");
}

/**
 * What the host's own assistant has for this person right now. `parts_left` is
 * what remains of the free allowance, counted in parts and never in what a
 * model charges by.
 */
export type AssistantState =
  | { state: "ready"; parts_left: number; resets_at: string; job?: string }
  | { state: "spent"; message: string; resets_at: string }
  | { state: "unavailable"; message: string }
  /** The page is signed out, and the server its account would be on has one for whoever signs in. */
  | { state: "offered" };

/** One thing the assistant did or said while building, in the order it happened. */
/** What the assistant wants to know about the part it left, and the answers to press: each is the next request. */
export interface Question {
  text: string;
  options: string[];
}

export type AssistantEvent =
  | { type: "status"; text: string }
  | { type: "thinking"; delta: string }
  | { type: "text"; delta: string }
  | { type: "writing"; name: string; label: string; chars: number }
  | { type: "tool"; id: string; name: string; label: string }
  /** `project` names the part the call wrote, when it wrote one. */
  | { type: "tool_done"; id: string; ok: boolean; summary: string; project?: string }
  | { type: "done"; result: { project: string | null; summary: string; check_first: string[]; question?: Question; seconds: number } }
  | { type: "stopped" }
  | { type: "error"; message: string };

const ENDS = new Set<AssistantEvent["type"]>(["done", "stopped", "error"]);

/**
 * The assistant the host has of its own, or null where it has none.
 *
 * Asked of the host like every other capability, so the window draws the
 * assistant wherever a host answers and nowhere else: a hosted ParCAD with
 * the service behind it does, and the desktop host and a tab's own host have
 * no such route. The desktop's IPC has no command to ask by.
 */
export async function assistant(): Promise<AssistantState | null> {
  if (inTauri) return null;
  // Signed out, the host is this tab and has none: the server an account would be on says whether it does.
  if (accountServer && !account) return (await offersAssistant(accountServer)) ? { state: "offered" } : null;
  try {
    const said = await get<AssistantState>("assistant");
    // A local host answers a route it does not have with its front page: only one of the three states is an assistant.
    return ["ready", "spent", "unavailable"].includes(said?.state) ? said : null;
  } catch {
    return null;
  }
}

/** Whether `server` has an assistant for its accounts, as it tells anyone who asks. */
async function offersAssistant(server: string): Promise<boolean> {
  try {
    const said = (await (await fetch(`${server}/assistant`)).json()) as { assistant?: unknown };
    return said?.assistant === true;
  } catch {
    return false;
  }
}

/**
 * What was typed for the assistant before the sign-in that loaded this page,
 * to build now that there is an account to build in. Read as the page loads,
 * ahead of the start that settles what the sign-in carried.
 */
export const askedBeforeSignIn: string | undefined = account?.carried()?.ask;

/** Hand the assistant a request in words; `open` is the part on screen. Resolves to the job to follow. */
export async function askAssistant(prompt: string, open: string | undefined, earlier: readonly Said[] = []): Promise<string> {
  return (await post<{ id: string }>("assistant/jobs", { prompt, open, earlier })).id;
}

/** How many times running a job's events are asked for with nothing heard, about a minute in all: a phone's network takes a while to wake. */
const ASKED_AGAIN = 10;

/**
 * Every event of a job, from its first, until it ends. A connection that
 * drops is opened again where it stopped; `signal` gives up on it.
 */
export async function followAssistant(job: string, onEvent: (event: AssistantEvent) => void, signal: AbortSignal): Promise<void> {
  let seen = 0;
  let ended = false;
  for (let dropped = 0; !ended && !signal.aborted; ) {
    try {
      const response = await request(
        `assistant/jobs/${encodeURIComponent(job)}/events?after=${seen}`,
        { method: "GET", headers: { accept: "text/event-stream" }, signal },
        "the assistant stopped answering",
      );
      if (!response.body) throw new TypeError("no stream");
      await eachEvent(response.body, (data) => {
        const event = JSON.parse(data) as AssistantEvent;
        seen += 1;
        dropped = 0;
        ended ||= ENDS.has(event.type);
        onEvent(event);
      });
    } catch (failed) {
      // A refusal names its fix; only a connection that went away is worth opening again.
      const away = failed instanceof TypeError || failed instanceof NotAnswering;
      if (signal.aborted || !away || ++dropped > ASKED_AGAIN) throw failed;
    }
    if (!ended) await new Promise((resolve) => setTimeout(resolve, Math.min(1000 * 2 ** Math.max(0, dropped - 1), 8000)));
  }
}

/** Stop a job. What it saved before stays saved. */
export async function stopAssistant(job: string): Promise<void> {
  await send(`assistant/jobs/${encodeURIComponent(job)}`, { method: "DELETE" });
}

/** A release newer than the running app. */
export interface AvailableUpdate {
  version: string;
  /** The version running now. */
  current: string;
  notes: string | null;
}

/**
 * Whether the app hosting this window has a newer release. Only the desktop
 * app can replace itself: a browser tab, `parcad serve` (updated by its
 * package manager) and ParCAD web answer that there is nothing to install.
 */
export function checkForUpdate(): Promise<AvailableUpdate | null> {
  return inTauri ? invoke<AvailableUpdate | null>("check_for_update") : Promise.resolve(null);
}

/** Install the update `checkForUpdate` announced and relaunch; resolves only on failure paths. */
export function installUpdate(): Promise<void> {
  return inTauri
    ? invoke<void>("install_update")
    : Promise.reject(new Error("only the desktop app can update itself"));
}

/**
 * The live session: which part is on screen and what its script says, shared
 * by every window and by an agent over MCP. The state and the event are the
 * same shape on purpose — a viewer that missed a broadcast asks for the state
 * and treats the answer identically.
 */
export interface Session {
  /** The open project's path, or null before anything is opened. */
  name: string | null;
  /** The document being typed — not necessarily the file on disk. */
  script: string;
  /** The project's other files as the window holds them, by path. */
  files?: Record<string, string>;
  /** Increases with every real change. */
  revision: number;
  /** The viewer that made the change: a window's id, or "agent" over MCP. */
  origin: string;
  /** Set when this is the project as the disk holds it, right after an open. */
  from_disk?: boolean;
}

/**
 * Tell the host what this window is showing. Called on the evaluation
 * debounce, so `get_session` answers with what the user actually typed rather
 * than the last thing an agent wrote. An unchanged document is a no-op on the
 * host — no revision bump, no broadcast — which is what stops a viewer's push
 * of an applied remote change from echoing back out.
 */
export function pushSession(
  name: string | null,
  script: string,
  origin: string,
  base: number | null,
  files: Record<string, string> = {},
): Promise<Session> {
  return inTauri
    ? invoke<Session>("push_session", { name, script, files, origin, base })
    : post<Session>("session", { name, script, files, origin, base });
}

/** The session as the host holds it, for a window that has just loaded. */
export function getSession(): Promise<Session> {
  return inTauri ? invoke<Session>("get_session") : get<Session>("session");
}

/** What this window put on screen, so an agent can tell shown from sent. */
export interface Shown {
  id: string;
  revision: number;
  built: boolean;
  error?: string;
  volume_mm3?: number;
  /** Which of the part's variants is on screen, for a part that declares them. */
  variant?: string;
}

export function reportShown(shown: Shown): Promise<unknown> {
  const report = { ...shown, kind: inTauri ? "desktop" : "browser" };
  return inTauri
    ? invoke("report_shown", { shown: report })
    : post("session/shown", report);
}

/**
 * Session changes as they happen — one broadcast, two transports. In a browser
 * this is SSE from the host (`EventSource` reconnects on its own); in the
 * webview it is the Tauri event the host forwards, because the webview's
 * origin cannot open an EventSource against `/api`. Callers never learn which:
 * that is this module's whole job.
 */
export function subscribeSession(viewer: string, onEvent: (session: Session) => void): void {
  if (inTab) {
    void page().then((p) => p.host.onSession(onEvent));
    return;
  }
  if (account) {
    // `EventSource` cannot carry a bearer, so the account reads the same stream by `fetch`.
    account.events(`session/events?viewer=${encodeURIComponent(viewer)}`, (data) => onEvent(JSON.parse(data) as Session));
    return;
  }
  if (inTauri) {
    void listen<Session>("session-changed", (event) => onEvent(event.payload));
    return;
  }
  const events = new EventSource(`/api/session/events?viewer=${encodeURIComponent(viewer)}`);
  events.onmessage = (event) => onEvent(JSON.parse(event.data) as Session);
}

/**
 * What the shipped first build is replaced with, once this tab has built it.
 *
 * Only ParCAD web ever calls back: every other transport builds the part it
 * shows. See `page/prebuilt.ts` for why one evaluation travels with the site.
 */
let onRebuilt: ((evaluated: unknown) => void) | undefined;

export function watchFirstRebuild(listener: (evaluated: unknown) => void): () => void {
  onRebuilt = listener;
  return () => (onRebuilt = undefined);
}

/**
 * The part, as soon as it is meshed: what the snapshot does not say yet is
 * named in `measuring`, for {@link measure} to fill in while it is on screen.
 */
export async function evaluate<T>(graph: unknown, showing?: { part?: string; source: string; first?: boolean }): Promise<T> {
  if (inTab) {
    const host = await page();
    const shipped = showing && (await host.prebuilt.take(showing.part, showing.source));
    if (shipped) {
      void host.prebuilt
        .rebuild(graph)
        .then((evaluated) => onRebuilt?.(evaluated))
        .catch(() => {});
      return shipped as T;
    }
    const already = showing && host.prebuilt.inFlight(showing.part, showing.source);
    if (already) return (await already) as T;
    return (await host.host.evaluate(graph, true)) as T;
  }
  if (inTauri) {
    return evaluatedIn<T>(await invoke<ArrayBuffer>("evaluate", { graph, measureLater: true, firstDraw: showing?.first }));
  }
  const body = sending("POST", { graph, measure_later: true, first_draw: showing?.first }, asArrays);
  const response = await request("evaluate", body, "the host refused the request");
  return evaluatedFrom<T>(response);
}

/** The next of what an evaluation left in `measuring`, and the snapshot as far as it goes. */
export function measure<T>(graph: unknown): Promise<T> {
  return inTauri ? invoke<T>("measure", { graph }) : post<T>("measure", { graph });
}

/** {@link measure} for a variant that is not on screen, built too the first time, on a worker of its own. */
export function measureAside<T>(graph: unknown): Promise<T> {
  return inTauri ? invoke<T>("measure_aside", { graph }) : post<T>("measure-aside", { graph });
}

/** A part's variants held to each other, the one it opens as first, a sentence each. */
export interface BesideEachOther {
  /** Where a body they state is the same in every one is not. */
  unequal: string[];
  /** Which of them differ from the first only by where their bodies stand. */
  positions: string[];
}

export function besideEachOther(variants: { name: string; graph: unknown; same_in_every?: unknown }[]): Promise<BesideEachOther> {
  return inTauri ? invoke<BesideEachOther>("beside_each_other", { variants }) : post<BesideEachOther>("beside-each-other", variants);
}

export async function inspectEdgeTarget<T>(graph: unknown, node: number): Promise<T> {
  return inTauri
    ? invoke<T>("inspect_edge_target", { graph, node })
    : post<T>("inspect-edge-target", { graph, node });
}

/**
 * Where an export ended up, phrased for the status line.
 *
 * The two transports genuinely differ here and the difference is not worth
 * hiding. The desktop writes the file beside the part and asks the system to
 * reveal it, so it returns an absolute path there is a point in showing. A
 * browser cannot write anywhere and cannot open Finder; it hands the bytes to
 * the download machinery, which puts them wherever that browser puts downloads,
 * and the most this can honestly return is the file name.
 *
 * `variant` is the one on screen when it is not the part as it opens, and goes
 * into the file's name. `project` is the open part's path, because the host resolves the destination
 * from the project folder. It has to: this window knows which part is open and
 * not where that folder lives.
 */
/** What a host offers of photos: `offered` in crates/parcad-host/src/photo.rs. */
export interface PhotoOffer {
  available: boolean;
  /** The photo follows the window's camera; only a host on the person's own machine. */
  live: boolean;
  scenes: string[];
  materials: string[];
  /** The materials that show the lines a printer leaves. */
  printed_in_lines: string[];
  processors: Processor[];
  trace_on: Processor;
}

export type Processor = "gpu" | "cpu";

export async function photosOffered(): Promise<PhotoOffer | undefined> {
  if (inTab) return undefined;
  try {
    const offer = inTauri ? await invoke<PhotoOffer>("photo_offered") : await get<PhotoOffer>("photo");
    return offer.available === true ? offer : undefined;
  } catch {
    return undefined;
  }
}

export const tracePhotosOn = (on: Processor): Promise<PhotoOffer> =>
  inTauri ? invoke<PhotoOffer>("trace_photos_on", { on }) : put<PhotoOffer>("photo/trace-on", { trace_on: on });

export interface PhotoStage {
  /** This window's own renderer, whatever another one is looking at. */
  window: string;
  trace_on: Processor;
  scene: string;
  /** Every body in this, over what the script gives each. */
  material?: string;
  /** Bodies left out. */
  without: string[];
  /** The lines a printer leaves, on the bodies it makes. */
  layer_lines: boolean;
}

export interface Staged {
  stage: number;
  on: Processor;
  card: string;
  fell_back?: string;
}

/** Puts the part in front of the live photo's camera. */
export const stagePhoto = (graph: unknown, how: PhotoStage): Promise<Staged> =>
  inTauri ? invoke<Staged>("stage_photo", { asked: { graph, ...how } }) : post<Staged>("photo/live", { graph, ...how });

export interface PhotoLook {
  window: string;
  stage: number;
  eye: Eye;
  width: number;
  height: number;
  moving: boolean;
}

export interface PhotoFrame {
  samples: number;
  settled: boolean;
  /** Absent where the last one still stands. */
  image?: ImageData;
}

const LOOK_HEADER_WORDS = 4;

export async function lookAtPhoto(look: PhotoLook): Promise<PhotoFrame> {
  const bytes = inTauri
    ? await invoke<ArrayBuffer>("look_at_photo", { at: look })
    : await (await request("photo/live", sending("PUT", look), "the photo stopped")).arrayBuffer();
  const [samples, settled, width, height] = new Uint32Array(bytes, 0, LOOK_HEADER_WORDS);
  const rgba = new Uint8ClampedArray(bytes, LOOK_HEADER_WORDS * 4);
  return { samples, settled: settled === 1, image: rgba.length > 0 ? new ImageData(rgba, width, height) : undefined };
}

/** Frees the graphics card; a host that has gone has freed it already. */
export const letGoOfPhoto = (window: string): void =>
  void (inTauri ? invoke("let_go_of_photo", { window }) : send("photo/live", sending("DELETE", { window }))).catch(() => undefined);

/** Keeps a finished photo: beside the part on the desktop, a download in a browser. */
export async function keepPhoto(png: Blob, project: string | undefined, name: string): Promise<string> {
  if (inTauri && project) {
    return invoke<string>("keep_photo", new Uint8Array(await png.arrayBuffer()), { headers: { project: encodeURIComponent(project) } });
  }
  const filename = `${name}.png`;
  save(png, filename);
  return filename;
}

/** A studio photo of the part on screen, from where the camera looks, as a download: for a host with no live one. */
export async function photograph(graph: unknown, view: { azimuthDeg: number; elevationDeg: number }, name: string): Promise<string> {
  const filename = `${name}.png`;
  save(await download("photo", { graph, azimuth_deg: view.azimuthDeg, elevation_deg: view.elevationDeg }), filename);
  return filename;
}

export async function exportStl(graph: unknown, project: string | undefined, variant?: string): Promise<string> {
  if (inTauri && project) {
    return invoke<string>("export_stl", { graph, project, variant });
  }
  const name = `part${variant === undefined ? "" : `-${variant}`}.stl`;
  save(await download("export/stl", { graph }), name);
  return name;
}

export async function export3mf(graph: unknown, project: string | undefined, variant?: string): Promise<string> {
  if (inTauri && project) {
    return invoke<string>("export_3mf", { graph, project, variant });
  }
  const name = `part${variant === undefined ? "" : `-${variant}`}.3mf`;
  save(await download("export/3mf", { graph }), name);
  return name;
}

export async function exportStep(graph: unknown, project: string | undefined, variant?: string): Promise<string> {
  if (inTauri && project) {
    return invoke<string>("export_step", { graph, project, variant });
  }
  const name = `part${variant === undefined ? "" : `-${variant}`}.step`;
  save(await download("export/step", { graph }), name);
  return name;
}

/**
 * How far the kernel has got to arriving, for a page that has to download it.
 * Every other transport has its kernel before the window opens, so this
 * never calls back for them.
 */
export interface KernelLoad {
  phase: "downloading" | "compiling" | "ready" | "failed";
  received: number;
  total: number;
  error?: string;
}

export function watchKernelLoad(listener: (load: KernelLoad) => void): () => void {
  if (!inTab) return () => {};
  let stop = () => {};
  let stopped = false;
  void page().then((p) => {
    if (stopped) return;
    stop = p.kernel.watchLoad(listener);
    p.kernel.preload();
    p.host.preload();
  });
  return () => {
    stopped = true;
    stop();
  };
}

/** Whether this tab is open to agents, and by which link. */
export type AgentLink =
  | { kind: "off" }
  | { kind: "connecting" }
  | { kind: "ready"; link: string }
  | { kind: "elsewhere" }
  | { kind: "failed"; error: string };

export function watchAgentLink(listener: (link: AgentLink) => void): () => void {
  if (!inTab) return () => {};
  let stop = () => {};
  let stopped = false;
  void page().then((p) => {
    if (!stopped) stop = p.host.watchRelay(listener);
  });
  return () => {
    stopped = true;
    stop();
  };
}

/** Open this tab to agents through `relay` under `key`, or close it with null. */
export async function openToAgents(relay: string | null, key: string): Promise<void> {
  if (!inTab) throw new Error("only a ParCAD web tab that hosts itself is reached through a relay link");
  await (await page()).host.useRelay(relay, key);
}

/** Call `listener` whenever an agent's request reaches this tab. */
export function watchAgentRequests(listener: () => void): () => void {
  if (!inTab) return () => {};
  let stop = () => {};
  void page().then((p) => {
    stop = p.host.onMcp(listener);
  });
  return () => stop();
}
