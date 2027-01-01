/**
 * My parts: the person's saved parts as a page of the chat, opened from its
 * sidebar or by the model's `my_parts`. A press opens the part in this same
 * page (`main.ts`), and the way back finds the list as it was left.
 *
 * It wears the app's own list (`ui/project-browser.tsx`): its words, its
 * search and its initials for a part with no picture.
 */

import { computed, effect, signal, useSignal } from "@preact/signals";
import { render } from "preact";
import { useEffect, useLayoutEffect, useRef } from "preact/hooks";

import type { McpUiDisplayMode } from "@modelcontextprotocol/ext-apps";
import { EXAMPLES, expiresSoon, listingOf, openedFolder, outOf } from "../listing";
import { day, flatten, leafOf, parentOf, when, type ProjectEntry, type ProjectFolder, type ProjectPart } from "../projects";
import { Chip } from "../ui/components/Chip";
import { Field } from "../ui/components/Field";
import { FolderCover } from "../ui/components/FolderCover";
import { IconButton } from "../ui/components/IconButton";
import { WayBack } from "../ui/components/WayBack";
import { Icon } from "../ui/icons";
import { words } from "../words";
import { type Asking, type Card, CardDrawing } from "./card-drawing";
import { availableDisplayModes, displayMode } from "./controls";
import { FIRST_REQUESTS } from "./first-requests";
import { found, frontPage, hasParts, recentIn } from "./parts-list";
import { guest, SignInToKeep, useAsk } from "./sign-in";
import { count } from "./tally";

/** What the page needs of the chat around it. */
export interface Chat {
  open: (part: ProjectPart) => void;
  /** Pictures of these parts by path, as data URLs; one without a picture is left out. Rejects when no answer came. */
  pictures: (paths: string[]) => Promise<Record<string, string>>;
  /** Have the server draw parts that have no picture. */
  draw: Asking["ask"];
  inSight: Asking["inSight"];
  /** Put a request in the chat; undefined where the chat takes none from a page. */
  send: () => ((text: string) => Promise<boolean>) | undefined;
  resize: (mode: McpUiDisplayMode) => void;
}

const tree = signal<ProjectEntry[] | undefined>(undefined);
const listing = computed(() => listingOf(tree.value ?? []));
const query = signal("");
/** The folder shown; undefined on the front page. */
const folder = signal<string | undefined>(undefined);
/** Pixels the chat's own message field covers at the bottom of the page. */
const covered = signal(0);
let chat: Chat;

export function mountParts(root: HTMLElement, around: Chat) {
  chat = around;
  render(<PartsPage />, root);
}

/** Show this listing; read again, it keeps the folder, the search and the place in the list. */
export function showListing(entries: ProjectEntry[], notSignedIn = false) {
  tree.value = entries;
  guest.value = notSignedIn;
  if (folder.peek() && !openedFolder(listing.peek(), folder.peek()!)) folder.value = undefined;
}

export const hasListing = () => tree.peek() !== undefined;

export function coverBottom(pixels: number) {
  covered.value = pixels;
}

function PartsPage() {
  const scroller = useRef<HTMLDivElement>(null);
  if (!tree.value) return null;
  const opened = folder.value === undefined ? undefined : openedFolder(listing.value, folder.value);
  const matches = query.value.trim() ? found(listing.value, query.value, opened?.path) : undefined;

  const go = (path: string | undefined) => {
    folder.value = path;
    query.value = "";
    scroller.current?.scrollTo(0, 0);
  };
  const out = opened && outOf(listing.value, opened.path);

  return (
    <div ref={scroller} class="min-h-0 flex-1 overflow-y-auto">
      {/* Inside what scrolls, so a scrollbar narrows it with the tiles under it. */}
      <header class="sticky top-0 z-10 bg-panel">
        <div class="mx-auto flex w-full max-w-[64rem] items-center gap-2 px-4 pt-3 pb-2">
          <Field
            type="search"
            layout="min-w-0 flex-1"
            aria-label={words.value.search}
            placeholder={words.value.searchHint}
            value={query.value}
            onInput={(event) => (query.value = event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && matches?.length) pick(matches[0]!);
              if (event.key === "Escape") query.value = "";
            }}
          />
          <Resize />
        </div>
      </header>
      <div class="mx-auto flex w-full max-w-[64rem] flex-col gap-6 px-4 pt-1" style={{ paddingBottom: `${covered.value + 24}px` }}>
        {opened && !matches && (
          <div class="-mb-3 flex flex-col items-start gap-1">
            <WayBack to={out === undefined ? words.value.myParts : out === EXAMPLES ? words.value.examples : leafOf(out)} onClick={() => go(out)} />
            <h2 class="m-0 text-base font-medium text-ink">{folderName(opened)}</h2>
          </div>
        )}
        {matches ? (
          <Tiles entries={matches} mixed empty={words.value.noMatch(query.value.trim())} onFolder={go} />
        ) : opened ? (
          <Tiles entries={opened.children} empty={words.value.emptyFolder} onFolder={go} />
        ) : (
          <>
            {guest.value && (hasParts(listing.value) ? <KeepIt /> : <SignIn />)}
            {!hasParts(listing.value) && <FirstRequests />}
            {frontPage(listing.value).map((section, i) => (
              <section key={section.title ?? i} class="flex flex-col gap-2">
                {section.title && <Heading>{words.value[section.title]}</Heading>}
                <Tiles entries={section.entries} mixed={section.title !== "allParts"} recent={section.title === "recent"} onFolder={go} />
              </section>
            ))}
          </>
        )}
      </div>
    </div>
  );
}

function pick(part: ProjectPart) {
  count("part_picked");
  chat.open(part);
}

const folderName = (folder: ProjectFolder) => (folder.path === EXAMPLES ? words.value.examples : folder.name);

const Heading = ({ children }: { children: string }) => <h2 class="m-0 text-body font-medium text-ink">{children}</h2>;

/** Whole page or back into the chat, where the chat offers it. */
function Resize() {
  const expanded = displayMode.value !== "inline";
  const target: McpUiDisplayMode = expanded ? "inline" : "fullscreen";
  if (!availableDisplayModes.value.includes(target)) return null;
  return <IconButton icon={expanded ? "collapse" : "expand"} label={expanded ? words.value.backToChat : words.value.expand} onClick={() => chat.resize(target)} />;
}

interface TilesProps {
  entries: ProjectEntry[];
  /** The parts come from several folders and say which. */
  mixed?: boolean;
  /** Only as many as fill whole rows. */
  recent?: boolean;
  empty?: string;
  onFolder: (path: string) => void;
}

/** Folders and parts in one grid. */
function Tiles({ entries, mixed = false, recent = false, empty, onFolder }: TilesProps) {
  const grid = useRef<HTMLDivElement>(null);
  const columns = useColumns(grid);
  if (!entries.length) return <p class="m-0 text-body text-ink-dim">{empty}</p>;
  const shown = recent ? entries.slice(0, recentIn(columns)) : entries;
  return (
    <div ref={grid} class="-mx-1.5 grid grid-cols-[repeat(auto-fill,minmax(8.5rem,1fr))] gap-x-1 gap-y-4 sm:grid-cols-[repeat(auto-fill,minmax(11rem,1fr))]">
      {shown.map((entry) =>
        entry.kind === "folder" ? (
          <FolderTile key={entry.path} folder={entry} onOpen={() => onFolder(entry.path)} />
        ) : (
          <PartTile key={entry.path} part={entry} mixed={mixed} />
        ),
      )}
    </div>
  );
}

/** How many columns the browser gave this grid, before it is first painted and as its width changes. */
function useColumns(grid: { current: HTMLElement | null }) {
  const columns = useSignal(1);
  useLayoutEffect(() => {
    const element = grid.current;
    if (!element) return;
    const read = () => {
      // With a part open the list is not drawn, and a grid not drawn has no columns to count.
      if (element.offsetWidth) columns.value = getComputedStyle(element).gridTemplateColumns.split(" ").length;
    };
    read();
    const watch = new ResizeObserver(read);
    watch.observe(element);
    return () => watch.disconnect();
  }, []);
  return columns.value;
}

const TILE = "flex min-w-0 cursor-pointer flex-col gap-1 rounded-md p-1.5 text-left hover:bg-panel-2";
const FRAME = "flex aspect-4/3 w-full items-center justify-center overflow-hidden rounded-sm";

function FolderTile({ folder, onOpen }: { folder: ProjectFolder; onOpen: () => void }) {
  const parts = flatten(folder.children).length;
  return (
    <button type="button" class={TILE} onClick={onOpen}>
      <FolderCover folder={folder} size="tile" picture={(part) => <Picture key={part.path} part={part} small />} />
      <Named icon name={folderName(folder)} under={words.value.parts(parts)} />
    </button>
  );
}

function PartTile({ part, mixed }: { part: ProjectPart; mixed: boolean }) {
  const where = mixed && !part.shipped ? parentOf(part.path) : "";
  return (
    <button type="button" class={TILE} onClick={() => pick(part)}>
      <Picture part={part} />
      <Named
        name={part.title}
        under={
          expiresSoon(part) ? (
            <Chip variant="note">{words.value.until(day(part.expires!, words.value))}</Chip>
          ) : part.shipped ? undefined : (
            [where, when(part.modified, undefined, words.value)].filter(Boolean).join(" · ")
          )
        }
      />
    </button>
  );
}

function Named({ name, under, icon = false }: { name: string; icon?: boolean; under?: preact.ComponentChildren }) {
  return (
    <span class="flex min-w-0 flex-col">
      <span class="flex min-w-0 items-center gap-1 text-body text-ink">
        {icon && <Icon name="folder" class="size-4 shrink-0 text-ink-dim" />}
        <span class="truncate">{name}</span>
      </span>
      {under && <span class="truncate text-tiny text-ink-dim">{under}</span>}
    </span>
  );
}

// ------------------------------------------------------------- pictures

const pictures = signal<ReadonlyMap<string, string>>(new Map());
/** Pictures by the part and what of it they show, so a part changed since asks for its new one. */
const pictureKey = (part: ProjectPart) => (part.thumbnail ? `${part.path}@${part.thumbnail.source}/${part.thumbnail.look}` : undefined);
const wanted = new Map<string, string>();
const askedFor = new Set<string>();
/** As many as `parts_page` answers at once (`PICTURES_AT_ONCE`). */
const AT_ONCE = 12;
/** Asked for this far before they are scrolled to. */
const AHEAD = "600px";
let asking = false;

/** A picture the server drew for this page, until a listing says the part has it. */
const drawnKey = (part: ProjectPart) => `${part.path}@${part.source}`;
/** No picture, or one of the part before it changed. A loose script has nowhere to keep one, and the examples have theirs drawn before they are shipped. */
const lacksPicture = (part: ProjectPart, gone: ReadonlySet<string>) =>
  (part.thumbnail?.source !== part.source || gone.has(pictureKey(part)!)) && part.bundle && !part.shipped;
/** Pictures the listing names and the server has not: a chat keeps the listing it was given, and shows it for as long as it is there. */
const gonePictures = signal<ReadonlySet<string>>(new Set());

/** The picture already here for a part, for the wait while it is built. */
export function pictureOf(part: ProjectPart): string | undefined {
  return urlOf(part, pictures.peek());
}

function urlOf(part: ProjectPart, here: ReadonlyMap<string, string>): string | undefined {
  const key = pictureKey(part);
  return here.get(drawnKey(part)) ?? (key && here.get(key));
}

/** The parts no picture is coming for, by `drawnKey`; undefined once none is coming for any. */
const without = signal<ReadonlySet<string> | undefined>(new Set());

export const drawing = new CardDrawing({
  ask: (paths, signal) => chat.draw(paths, signal),
  inSight: () => chat.inSight(),
  pause: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  drew: (drawn, none) => {
    if (drawn.size) pictures.value = new Map([...pictures.peek(), ...drawn]);
    if (none.length) without.value = new Set([...(without.peek() ?? []), ...none]);
  },
  ended: () => (without.value = undefined),
});

function want(key: string, path: string) {
  if (askedFor.has(key)) return;
  askedFor.add(key);
  wanted.set(key, path);
  // The tiles of one screen are seen in one frame, each by an observer of its own, and go in one call.
  setTimeout(() => void askForPictures());
}

async function askForPictures() {
  if (asking) return;
  asking = true;
  while (wanted.size) {
    const batch = [...wanted].slice(0, AT_ONCE);
    for (const [key] of batch) wanted.delete(key);
    const got = await chat.pictures(batch.map(([, path]) => path)).catch(() => undefined);
    if (!got) continue;
    const next = new Map(pictures.peek());
    const gone = new Set(gonePictures.peek());
    for (const [key, path] of batch) {
      const picture = got[path];
      if (!picture) {
        gone.add(key);
        continue;
      }
      next.set(key, picture);
      gone.delete(key);
    }
    pictures.value = next;
    gonePictures.value = gone;
  }
  asking = false;
}

/** Have the server draw the part while its card is on the screen and it has no picture. */
function useDrawing(part: ProjectPart, box: { current: HTMLSpanElement | null }): boolean {
  const lacking = lacksPicture(part, gonePictures.value);
  const key = drawnKey(part);
  useEffect(() => {
    if (!lacking) return;
    const card: Card = {
      key,
      path: part.path,
      place: () => {
        const { top, left } = box.current?.getBoundingClientRect() ?? { top: Infinity, left: 0 };
        return top * 10_000 + left;
      },
    };
    const seen = new IntersectionObserver((entries) => (entries.at(-1)?.isIntersecting ? drawing.appear(card) : drawing.leave(card)));
    seen.observe(box.current!);
    return () => {
      seen.disconnect();
      drawing.leave(card);
    };
  }, [lacking, key, part.path]);
  return lacking && without.value !== undefined && !without.value.has(key);
}

/** A part's picture, or its initials: the frame is there from the start, so nothing moves when one arrives. */
function Picture({ part, small = false }: { part: ProjectPart; small?: boolean }) {
  const key = pictureKey(part);
  const box = useRef<HTMLSpanElement>(null);
  const coming = useDrawing(part, box);
  useEffect(() => {
    if (!key) return;
    const seen = new IntersectionObserver(
      ([entry]) => {
        if (!entry?.isIntersecting) return;
        seen.disconnect();
        want(key, part.path);
      },
      { rootMargin: AHEAD },
    );
    seen.observe(box.current!);
    return () => seen.disconnect();
  }, [key, part.path]);
  const url = urlOf(part, pictures.value);
  return (
    <span ref={box} class={`${FRAME} bg-well ${coming && !url ? "animate-pulse motion-reduce:animate-none" : ""}`}>
      {url ? (
        <img src={url} alt="" class="h-full w-full object-cover" />
      ) : (
        <span class={`${small ? "text-tiny" : "text-lg"} uppercase tracking-[0.06em] text-ink-dim opacity-45`}>{part.title.slice(0, 2)}</span>
      )}
    </span>
  );
}

// ------------------------------------------------------- with no parts yet

/** Over the part of a person who has not signed in. */
function KeepIt() {
  return (
    <div class="flex flex-wrap items-center gap-x-4 gap-y-2 text-body text-ink-dim">
      <SignInToKeep why={words.value.signInToKeep} />
    </div>
  );
}

function SignIn() {
  const { said, press } = useAsk(() => words.value.showMine);
  return (
    <p class="m-0 text-body text-ink-dim" aria-live="polite">
      {said.value === "asked" ? words.value.signInInChat : said.value === "refused" ? words.value.notTaken : (
        <>
          {words.value.haveParts}{" "}
          <button type="button" class="cursor-pointer text-accent" onClick={press}>
            {words.value.signIn}
          </button>
        </>
      )}
    </p>
  );
}

function FirstRequests() {
  const send = chat.send();
  return (
    <section class="flex flex-col gap-2">
      <Heading>{words.value.whatFirst}</Heading>
      <div class="-mx-1.5 grid gap-1 sm:grid-cols-3">
        {FIRST_REQUESTS.map((example) => (
          <Request key={example} example={example} send={send} />
        ))}
      </div>
    </section>
  );
}

function Request({ example, send }: { example: (typeof FIRST_REQUESTS)[number]; send: ReturnType<Chat["send"]> }) {
  const state = useSignal<"ready" | "sending" | "refused">("ready");
  const shown = flatten(listing.value.examples.children).find((entry) => entry.path === example);
  const part = words.value.requests[example];
  const inside = (
    <>
      {shown && (
        <span class="w-20 shrink-0 sm:w-full">
          <Picture part={shown} />
        </span>
      )}
      <span class="flex min-w-0 flex-col gap-1">
        <span class="text-body text-ink">{part[0]!.toUpperCase() + part.slice(1)}</span>
        {state.value === "refused" ? (
          <span class="text-tiny text-ink-dim">{words.value.notTaken}</span>
        ) : (
          send && <span class="text-tiny text-accent">{state.value === "sending" ? words.value.sending : words.value.ask}</span>
        )}
      </span>
    </>
  );
  const layout = "flex min-w-0 items-start gap-2.5 rounded-md p-1.5 text-left sm:flex-col";
  // Where the chat takes nothing from a page there is nothing to press: the words are there to be typed.
  if (!send) return <div class={layout}>{inside}</div>;
  return (
    <button
      type="button"
      class={`${layout} cursor-pointer hover:bg-panel-2`}
      disabled={state.value === "sending"}
      onClick={async () => {
        state.value = "sending";
        const taken = await send(words.value.request(part)).catch(() => false);
        if (taken) count("request_sent");
        state.value = taken ? "ready" : "refused";
      }}
    >
      {inside}
    </button>
  );
}

effect(() => {
  // A call lost before is made again for the parts of a new listing: their tiles stay up meanwhile, and ask only once.
  for (const part of flatten([...listing.value.own, listing.value.examples])) {
    const key = pictureKey(part);
    if (!key || !askedFor.has(key) || pictures.peek().has(key) || wanted.has(key)) continue;
    askedFor.delete(key);
    want(key, part.path);
  }
});
