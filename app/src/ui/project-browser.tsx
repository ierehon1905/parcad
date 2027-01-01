/**
 * Every part, as one list of folders and parts: a press goes into a folder,
 * the line above the list goes back out. The sidebar's first tab
 * (`sidebar.tsx`), and the same way through as the chat's My parts
 * (`viewer/parts-page.tsx`), over the same rules (`listing.ts`).
 *
 * In the sidebar rather than a window over the editor (docs/notes/ui-audit-
 * birman.md, "Окно «Parts»"): a popup covers the work it is about.
 *
 * It replaced a `<select>`, which could say a part's name and nothing else. The
 * project folder is shared with the user's filesystem and with agents over MCP,
 * so it is a place with structure in it — folders, parts an agent wrote a
 * minute ago, parts that are a loose `.js` rather than a `.parcad` folder — and
 * a dropdown could show none of that.
 *
 * Two rules this file follows:
 *
 * - **Every label is measured.** A card's timestamp comes from the file, its
 *   thumbnail is drawn from the script it names, its title from the manifest. Nothing here
 *   displays a value it was asked for rather than one it read.
 * - **The host is the gate.** Names are checked here so a bad one is marked as
 *   it is typed, but `projects.rs` re-checks everything and its refusals are
 *   shown verbatim, because they name the fix.
 */

import type { ComponentChildren } from "preact";
import { signal, useSignal } from "@preact/signals";
import { useEffect, useLayoutEffect, useRef } from "preact/hooks";

import * as assistant from "../assistant";
import * as backend from "../backend";
import * as engine from "../engine";
import { EXAMPLES, expiresSoon, openedFolder, outOf, searchAll, topOf, windowListingOf, writableFolder } from "../listing";
import { day, flatten, freePath, join, leafOf, parentOf, when, type ProjectEntry, type ProjectFolder, type ProjectPart } from "../projects";
import * as S from "../state";
import { pictureKey } from "../thumbnails";
import { count } from "../usage";
import { Button } from "./components/Button";
import { Chip } from "./components/Chip";
import { type Ask, Dialogs, type Failed, type Tell, useDialogs } from "./components/Dialog";
import { Field } from "./components/Field";
import { FolderCover } from "./components/FolderCover";
import { Popup } from "./components/Popup";
import { WayBack } from "./components/WayBack";
import { newFolder, newPart } from "./project-actions";
import { Icon } from "./icons";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";

/**
 * Thumbnails already fetched, so reopening the dialog is not a reload, keyed by
 * path with what each picture is of. Oldest first, and capped, so scrolling a
 * folder of thousands holds a few hundred pictures rather than all of them.
 */
const thumbnails = new Map<string, { key: string; url: string | null }>();
const THUMBNAILS_KEPT = 300;

function forgetThumbnail(path: string) {
  const url = thumbnails.get(path)?.url;
  if (url?.startsWith("blob:")) URL.revokeObjectURL(url);
  thumbnails.delete(path);
}

function keepThumbnail(path: string, entry: { key: string; url: string | null }) {
  forgetThumbnail(path);
  thumbnails.set(path, entry);
  for (const oldest of thumbnails.keys()) {
    if (thumbnails.size <= THUMBNAILS_KEPT) break;
    forgetThumbnail(oldest);
  }
}

/** Pictures on their way: a part is on screen twice when its folder's cover shows it too, and one fetched again would revoke the first. */
const fetching = new Map<string, Promise<string | null>>();

function pictureOf(path: string, key: string): Promise<string | null> {
  const kept = thumbnails.get(path);
  if (kept?.key === key) return Promise.resolve(kept.url);
  const id = `${path}\n${key}`;
  const already = fetching.get(id);
  if (already) return already;
  const picture = backend
    .projectPreview(path)
    .then((url) => {
      keepThumbnail(path, { key, url });
      return url;
    })
    .finally(() => fetching.delete(id));
  fetching.set(id, picture);
  return picture;
}

/** The folder the list is in, kept while the open part's tab is showing; undefined at the top. */
const folder = signal<string | undefined>(undefined);
/** How far down each folder was scrolled, so the way back finds it as it was left. */
const scrolledTo = new Map<string | undefined, number>();

export function ProjectBrowser() {
  const query = useSignal("");
  const menu = useSignal<{ part: ProjectPart; button: HTMLElement } | undefined>(undefined);
  const searchBox = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const { ask, tell, failed, asking, telling } = useDialogs();

  const projects = S.projects.value;
  const listing = windowListingOf(projects?.tree ?? []);
  // A folder deleted in Finder or by an agent leaves the list at the top.
  const opened = folder.value === undefined ? undefined : openedFolder(listing, folder.value);
  const searching = query.value.trim() !== "";
  const shown = searching ? searchAll(listing, query.value) : opened ? opened.children : topOf(listing);

  const refresh = async () => {
    await engine.reloadProjects();
  };

  const go = (path: string | undefined, from: "above" | "below") => {
    if (from === "above") scrolledTo.delete(path);
    folder.value = path;
    query.value = "";
    // The row or the way back that was pressed is gone, and the keys with it.
    list.current?.focus({ preventScroll: true });
  };

  /** Go to the folder a part is in: a copy of an example is made in a folder of one's own. */
  const goToFolderOf = (path: string) => {
    folder.value = outOf(windowListingOf(S.projects.peek()?.tree ?? []), path);
  };

  // Choosing a part is leaving this list for the part: its tree is what comes next.
  const choose = async (path: string, made = false) => {
    try {
      await engine.openProject(path);
      if (!made) count("part_opened");
      goToFolderOf(path);
      engine.leavePartsList();
    } catch (e) {
      await failed(e);
    }
  };

  const move = async (from: string, to: string) => {
    try {
      await backend.renameProject(from, to);
      assistant.partMoved(from, to);
      S.partMoved(from, to);
      await refresh();
    } catch (e) {
      await failed(e);
    }
  };

  // Each time it is shown or asked for again, the list is reread and the search box takes the keys.
  useEffect(() => {
    void refresh();
    searchBox.current?.focus();
  }, [S.browserAsked.value]);

  useLayoutEffect(() => {
    if (list.current) list.current.scrollTop = searching ? 0 : (scrolledTo.get(opened?.path) ?? 0);
  }, [opened?.path, searching]);

  const press = (entry: ProjectEntry) => (entry.kind === "folder" ? go(entry.path, "above") : void choose(entry.path));
  const above = opened && outOf(listing, opened.path);
  const target = writableFolder(opened?.path);
  const amongExamples = !searching && opened?.path.startsWith(EXAMPLES) === true;

  // Mounted only while its tab is showing: every row fetches its own thumbnail.
  return (
    <div id="parts" aria-label="All parts" class="flex flex-col flex-1 min-h-0">
      <header class="flex flex-col gap-2 px-3 pt-3 pb-2.5 border-b border-line">
        <Field
          ref={searchBox}
          type="search"
          placeholder="Search parts, folders, tags"
          value={query.value}
          onInput={(e) => (query.value = e.currentTarget.value)}
          onKeyDown={(e) => {
            // Enter opens the only thing left, which is what a search box is for.
            if (e.key === "Enter" && searching && shown[0]) press(shown[0]);
          }}
        />
        <div class="flex gap-2">
          <Button
            variant="primary"
            layout="flex-1 flex items-center justify-center gap-1.5"
            onClick={() => void newPart(target, ask, failed, refresh, (path) => choose(path, true))}
          >
            <Icon name="plus" class="size-4 shrink-0" />
            <span>New part</span>
          </Button>
          <Button
            layout="flex-1 flex items-center justify-center gap-1.5"
            onClick={() => void newFolder(target, ask, failed, refresh)}
          >
            <Icon name="folder" class="size-4 shrink-0" />
            <span>New folder</span>
          </Button>
        </div>
      </header>

      {opened && !searching && (
        <DropInto folder={above ?? ""} move={move} layout="flex-none px-3.5 pt-1.5 pb-1">
          <WayBack to={above === undefined ? "All parts" : above === EXAMPLES ? "Examples" : leafOf(above)} onClick={() => go(above, "below")} />
          <h2 class="m-0 truncate text-base font-medium text-ink">{opened.name}</h2>
          {amongExamples && <p class="m-0 text-tiny text-ink-dim">Saving one makes a copy of your own.</p>}
        </DropInto>
      )}

      <div
        ref={list}
        tabIndex={-1}
        class="flex-1 min-h-0 overflow-auto px-2 py-2 outline-none"
        onScroll={(e) => {
          if (!searching) scrolledTo.set(opened?.path, e.currentTarget.scrollTop);
        }}
      >
        {shown.map((entry) =>
          entry.kind === "folder" ? (
            <FolderRow key={entry.path} folder={entry} mixed={searching} onOpen={() => press(entry)} move={move} />
          ) : (
            <Card
              key={entry.path}
              part={entry}
              mixed={searching}
              saysExample={!amongExamples}
              onOpen={() => press(entry)}
              onMenu={(button) => (menu.value = { part: entry, button })}
            />
          ),
        )}
        {!shown.length && projects && (
          <p class="mx-1.5 my-4 text-ink-dim">
            {searching
              ? `Nothing matches “${query.value.trim()}”.`
              : opened
                ? "This folder has no parts. New part puts one here."
                : "Nothing here yet."}
          </p>
        )}
      </div>

      <footer class="flex flex-col gap-0.5 px-3 py-2 border-t border-line text-ink-dim text-tiny">
        <span
          class="overflow-hidden text-ellipsis whitespace-nowrap font-mono"
          {...tip({
            title: "Where the parts are",
            text: "The app and parcad serve keep every part as a file in one folder, which you and any agent on MCP read and write too. ParCAD web has no folder and no MCP: its parts stay in that browser, or, signed in, in your account on the server your AI builds through.",
          })}
        >
          {projects?.directory ?? ""}
        </span>
        {backend.accountDoor && !backend.accountDoor.signedIn && (
          <button type="button" class="self-start text-accent cursor-pointer hover:underline" onClick={() => void engine.signInToAccount()}>
            Sign in to open them anywhere
          </button>
        )}
      </footer>

      {menu.value && (
        <PartMenu
          at={menu.value}
          onClose={() => (menu.value = undefined)}
          choose={choose}
          copied={goToFolderOf}
          move={move}
          ask={ask}
          tell={tell}
          failed={failed}
          refresh={refresh}
        />
      )}
      <Dialogs asking={asking} telling={telling} />
    </div>
  );
}

type Move = (from: string, to: string) => Promise<void>;

/** A place a dragged part can be let go to move it into a folder, the one gesture people try before looking for a menu. */
function DropInto({ folder, move, layout, children }: { folder: string; move: Move; layout: string; children: ComponentChildren }) {
  const over = useSignal(false);
  if (folder.startsWith(EXAMPLES)) return <div class={layout}>{children}</div>;
  return (
    <div
      class={`rounded-md outline-1 -outline-offset-1 ${over.value ? "outline-accent" : "outline-transparent"} ${layout}`}
      onDragOver={(e) => {
        e.preventDefault();
        over.value = true;
      }}
      onDragLeave={() => (over.value = false)}
      onDrop={(e) => {
        e.preventDefault();
        over.value = false;
        const from = e.dataTransfer?.getData("text/parcad-part");
        if (from && parentOf(from) !== folder) void move(from, join(folder, leafOf(from)));
      }}
    >
      {children}
    </div>
  );
}

function FolderRow({ folder, mixed, onOpen, move }: { folder: ProjectFolder; mixed: boolean; onOpen: () => void; move: Move }) {
  const parts = flatten(folder.children);
  const held = `${parts.length} part${parts.length === 1 ? "" : "s"}`;
  const holdsOpenPart = parts.some((part) => part.path === S.openPath.value);
  const where = mixed ? parentOf(folder.path).replace(EXAMPLES, "Examples") : "";
  return (
    <DropInto folder={folder.path} move={move} layout="mb-1">
      <button
        type="button"
        aria-label={`Open the folder ${folder.name}, ${held}`}
        class={`flex w-full items-center gap-2.5 rounded-md border border-transparent p-1.5 text-left cursor-pointer hover:bg-panel-2 ${holdsOpenPart ? "bg-panel-2" : ""}`}
        onClick={onOpen}
      >
        <FolderCover folder={folder} size="row" picture={(part) => <Thumbnail key={part.path} part={part} small />} />
        <span class="flex min-w-0 flex-1 flex-col">
          <span class="flex min-w-0 items-center gap-1">
            <Icon name="folder" class="size-4 shrink-0 text-ink-dim" />
            <span class="truncate">{folder.name}</span>
          </span>
          <span class="truncate text-tiny leading-5 text-ink-dim">{[where, held].filter(Boolean).join(" · ")}</span>
        </span>
        <Icon name="chevron" class="size-4 shrink-0 -rotate-90 text-ink-dim" />
      </button>
    </DropInto>
  );
}

/** One part. `mixed` rows come from several folders, and say which; `saysExample` is off where the whole list is examples. */
function Card({
  part,
  mixed,
  saysExample,
  onOpen,
  onMenu,
}: {
  part: ProjectPart;
  mixed: boolean;
  saysExample: boolean;
  onOpen: () => void;
  onMenu: (button: HTMLElement) => void;
}) {
  const open = S.openPath.value === part.path;
  const where = mixed && !part.shipped ? parentOf(part.path) : "";
  const soon = expiresSoon(part);
  // A row that names its folder has no room for both days, and the one to act on is the last.
  const changed = where && soon ? "" : when(part.modified);
  const about = part.shipped ? "" : [where, changed].filter(Boolean).join(" · ");

  return (
    <article
      draggable
      class={[
        // A query hook, not styling: `browser-card` is how the desktop
        // end-to-end suite finds a part in the list, and nothing in CSS matches
        // it. Renaming it is a test change, not a refactor.
        "browser-card group relative mb-1 rounded-md border",
        open ? "border-accent bg-panel-2" : "border-transparent hover:bg-panel-2",
      ].join(" ")}
      onDragStart={(e) => e.dataTransfer?.setData("text/parcad-part", part.path)}
    >
      <button
        type="button"
        aria-label={`Open ${part.title} (${part.path})`}
        class="flex w-full items-center gap-2.5 p-1.5 pr-8 text-left cursor-pointer"
        onClick={onOpen}
      >
        <Thumbnail part={part} />
        <span class="flex min-w-0 flex-1 flex-col">
          <span class="truncate">{part.title}</span>
          {/* One line high and wrapping: a label with no room left goes whole rather than being cut through. */}
          <span class="flex h-5 empty:hidden flex-wrap items-center gap-x-1.5 gap-y-1 overflow-hidden text-ink-dim text-tiny leading-[18px]">
            {about && <span class="max-w-full truncate">{about}</span>}
            {soon && (
              <Chip
                variant="note"
                {...tip({
                  title: `Kept until ${day(part.expires!)}`,
                  text: "The server deletes a part of your account that nothing has opened, built or saved for a while. Using the part moves the day on. Export what you want to keep.",
                })}
              >
                until {day(part.expires!)}
              </Chip>
            )}
            {!part.bundle && !part.shipped && (
              <Chip
                variant="note"
                {...tip({
                  title: "A loose script",
                  text: "A .js file rather than a .parcad folder, so it has no title, description or thumbnail of its own. Convert it from the ··· menu.",
                })}
              >
                .js
              </Chip>
            )}
            {part.shipped && saysExample && (
              <Chip
                {...tip({
                  title: "An example",
                  text: "One of the parts every account starts with. Saving it makes a copy of your own, and the example stays as it is.",
                })}
              >
                example
              </Chip>
            )}
            {part.tags.map((tag) => (
              <Chip key={tag}>{tag}</Chip>
            ))}
          </span>
        </span>
      </button>
      <button
        type="button"
        aria-label={`More actions for ${part.title}`}
        class="absolute top-1/2 -translate-y-1/2 right-1.5 px-[7px] leading-5 rounded-md border border-line
               bg-panel text-ink cursor-pointer
               opacity-0 group-hover:opacity-100 focus:opacity-100"
        onClick={(e) => {
          e.stopPropagation();
          onMenu(e.currentTarget);
        }}
      >
        ···
      </button>
    </article>
  );
}

/**
 * A card's picture, or the part's initials.
 *
 * One request per card, and only once the card is scrolled into view: base64
 * in the listing would make a folder of a thousand parts megabytes of JSON to
 * draw a dozen tiles. A stale picture stays up until its redraw lands.
 */
function Thumbnail({ part, small = false }: { part: ProjectPart; small?: boolean }) {
  const key = pictureKey(part);
  const cached = thumbnails.get(part.path);
  const url = useSignal<string | null | undefined>(cached && cached.key === key ? cached.url : undefined);
  const box = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    if (!key) return;
    const hit = thumbnails.get(part.path);
    if (hit?.key === key) {
      url.value = hit.url;
      return;
    }
    let live = true;
    const seen = new IntersectionObserver(([entry]) => {
      if (!entry?.isIntersecting) return;
      seen.disconnect();
      void pictureOf(part.path, key).then((got) => {
        if (live) url.value = got;
      });
    });
    seen.observe(box.current!);
    return () => {
      live = false;
      seen.disconnect();
    };
  }, [part.path, key]);

  return (
    <span
      ref={box}
      class={`flex items-center justify-center overflow-hidden bg-well ${small ? "aspect-4/3 w-full rounded-xs" : "h-[42px] w-14 flex-none rounded-sm"}`}
    >
      {url.value ? (
        <img src={url.value} alt="" class="w-full h-full object-cover" />
      ) : (
        <span class={`text-ink-dim uppercase opacity-45 ${small ? "text-tiny" : "text-small tracking-[0.06em]"}`}>
          {part.title.slice(0, 2)}
        </span>
      )}
    </span>
  );
}

function PartMenu({
  at,
  onClose,
  choose,
  copied,
  move,
  ask,
  tell,
  failed,
  refresh,
}: {
  at: { part: ProjectPart; button: HTMLElement };
  onClose: () => void;
  choose: (path: string) => Promise<void>;
  copied: (path: string) => void;
  move: (from: string, to: string) => Promise<void>;
  ask: Ask;
  tell: Tell;
  failed: Failed;
  refresh: () => Promise<void>;
}) {
  const part = at.part;

  // Containment, not a one-shot: a pointerdown *inside* the menu must not
  // dismiss it. Removing the pressed button between pointerdown and click makes
  // Safari fire the click at the nearest common ancestor instead — so every item
  // silently did nothing there, while Tauri's older WebKit still delivered it.
  const menu = useRef<HTMLDivElement>(null);
  useDismiss(menu, onClose);

  const item = (text: string, run: () => void | Promise<void>, danger = false) => (
    <button
      type="button"
      class={`rounded-md px-2.5 py-[7px] text-left cursor-pointer hover:bg-panel-2 ${danger ? "text-bad" : "text-ink"}`}
      onClick={async () => {
        onClose();
        await run();
      }}
    >
      {text}
    </button>
  );

  return (
    <div ref={menu}>
      <Popup from={at.button} align="end" layout="flex flex-col min-w-[190px] p-[5px]">
        {item("Open", () => choose(part.path))}
        {item("Rename…", async () => {
          const name = await ask({
            title: "Rename",
            label: "New name — the file on disk is renamed too",
            value: part.name,
            confirm: "Rename",
          });
          if (!name || name.value === part.name) return;
          await move(part.path, join(parentOf(part.path), name.value));
        })}
        {part.bundle &&
          item("Retitle…", async () => {
            const title = await ask({
              title: "Title",
              label: "What the picker shows. The file keeps its name.",
              value: part.title,
              confirm: "Set",
              // A title is prose: it may contain anything, unlike a path.
              free: true,
            });
            if (!title) return;
            try {
              await backend.setProjectTitle(part.path, title.value);
              await refresh();
            } catch (e) {
              await failed(e);
            }
          })}
        {item("Duplicate", async () => {
          const projects = S.projects.peek();
          if (!projects) return;
          const taken = projects.parts.map((p) => p.path);
          const path = freePath(taken, parentOf(part.path), part.name);
          try {
            await backend.createProject(path, await backend.readProject(part.path));
            assistant.partMoved(path, undefined);
            await refresh();
            copied(path);
          } catch (e) {
            await failed(e);
          }
        })}
        {!part.bundle &&
          item("Convert to project folder", async () => {
            try {
              await backend.convertProject(part.path);
              await refresh();
            } catch (e) {
              await failed(e);
            }
          })}
        {item(
          "Move to trash",
          async () => {
            // Says where it goes, because it goes somewhere. `remove` moves a
            // project into the folder's `.trash` rather than unlinking it, and a
            // warning that implies otherwise would be the wrong warning.
            const ok = await tell(
              `Move “${part.title}” to the trash?\n\n` +
                "It goes to the .trash folder inside your project folder, so you can " +
                "get it back by hand.",
              "Move to trash",
            );
            if (!ok) return;
            try {
              await backend.deleteProject(part.path);
              assistant.partMoved(part.path, undefined);
              S.partMoved(part.path, undefined);
              forgetThumbnail(part.path);
              await refresh();
            } catch (e) {
              await failed(e);
            }
          },
          true,
        )}
      </Popup>
    </div>
  );
}
