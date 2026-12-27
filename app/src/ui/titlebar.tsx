/**
 * The document, and who is authoring it.
 *
 * This row used to also carry the kernel, the mesh detail and the section
 * plane, which pushed the agent's status chip to the far edge of the window.
 * Those three moved onto the viewport (see `view-tools.tsx`) and what is left
 * is one coherent claim: **which part is open, whether it is written down, and
 * who else is editing it.**
 *
 * The agent chip is here rather than in a corner because that is the honest
 * place for it. A model on the MCP endpoint reaches the same `service.rs` this
 * window does and writes to the same project folder; the part you are looking
 * at can be replaced under you by a caller you cannot see. That is a fact about
 * the document, so it sits beside the document's name.
 *
 * Everything the chip says is measured; `watchMcp` in engine.ts is where that
 * is decided and why.
 */

import { useSignal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import { accountDoor, editor as findEditor, mcpThroughRelay, onTheWeb, partsAreFiles, photosOffered, type Editor, type McpStatus } from "../backend";
import * as engine from "../engine";
import * as S from "../state";
import { tracedHere } from "../photo-here";
import { count } from "../usage";
import { Account } from "./account";
import { AgentLink } from "./agent-link";
import { Glass } from "./components/Glass";
import { Toggle } from "./components/Toggle";
import { Icon, type IconName } from "./icons";
import { Share } from "./share";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";
import { VariantSwitch } from "./variant-switch";

/** The hairline between two groups of the row. */
const RULE = "w-px h-[18px] bg-line";

export function Titlebar() {
  return (
    // Hidden, never unmounted, while a phone's keyboard is up: the row is not what is being typed into, and it comes back as it was.
    <header
      hidden={S.keyboardUp.value}
      class="flex flex-none items-center gap-2.5 h-11 px-3 bg-panel border-b border-line [&[hidden]]:hidden
             max-md:gap-2 max-md:h-12 max-md:px-2"
    >
      <span class="font-semibold tracking-[0.02em] pr-0.5 max-md:hidden">ParCAD</span>
      <span class={`${RULE} max-md:hidden`} />
      <OpenPart />
      <VariantSwitch />
      <Save />
      <Export />
      <Share />
      {/* A narrow window keeps the part, its file and the account: the code is a
          tab under the part there, and an agent is connected from a desk. */}
      <div class="contents max-md:hidden">
        <span class={RULE} />
        <ShowCode />
        {partsAreFiles && <EditElsewhere />}
        <span class={RULE} />
        {mcpThroughRelay ? <AgentLink /> : <Agent />}
      </div>
      <span class="flex-1" />
      {onTheWeb && <WebLinks />}
      {accountDoor && <Account door={accountDoor} />}
      {/* Transient only: saving, exported, copied, and how long the last
          evaluation took. Everything durable about the part is measured, and
          is under Problems, beside Code. */}
      <Status />
    </header>
  );
}

/** The part on screen, and the way to every other one. */
function OpenPart() {
  const path = S.openPath.value;
  return (
    <button
      id="project"
      type="button"
      class="flex items-center gap-2 min-w-0 max-w-[260px] px-2.5 py-1 bg-panel-2 text-ink
             border border-line rounded-md cursor-pointer hover:border-accent max-md:py-2"
      {...tip({
        title: "All parts",
        key: "⌘O",
        code: path,
        text: "Shows every part in the sidebar, to open another. Where they are kept, and who else reads them, is the line at the foot of that list.",
      })}
      onClick={() => engine.showParts()}
    >
      <Icon name="folder" class="size-4 shrink-0 text-ink-dim" />
      <span class="overflow-hidden text-ellipsis whitespace-nowrap">
        {path ? engine.titleFor(path) : "no part"}
      </span>
    </button>
  );
}

/** Unsaved is the state worth marking; disabled means there is nothing to write. */
function Save() {
  const changed = S.isDirty.value;
  return (
    <button
      type="button"
      disabled={!changed}
      class="flex items-center gap-1.5 px-2 py-1 bg-panel-2 border border-line rounded-md
             text-small cursor-pointer max-md:px-2.5 max-md:py-2.5
             disabled:opacity-55 disabled:cursor-default
             enabled:text-accent enabled:border-accent-deep enabled:hover:border-accent"
      {...tip({
        title: "Save this part",
        key: "⌘S",
        text: "Writes part.js, and rewrites the README beside it from what was last measured. The picker's thumbnail is redrawn from it on its own.",
      })}
      onClick={() => void engine.saveOpenPart()}
    >
      <Icon name="save" class="size-4 shrink-0" />
      <span class="max-md:hidden">{changed ? "save •" : "saved"}</span>
    </button>
  );
}

/**
 * The files this app can produce, and the difference between them.
 *
 * They were reachable only as ⌘E and ⇧⌘E, which is to say reachable only by
 * someone who had read the source. The modifier key also had to carry the whole
 * distinction between a mesh and an exact solid — the one thing about exporting
 * here that genuinely needs a sentence, because "the viewport is showing a mesh
 * preview" and "the STEP file will be exact anyway" are both true at once and
 * look like a contradiction.
 */
const EXPORTS: { format: "3mf" | "stl" | "step"; icon: IconName; label: string; key?: string; detail: string }[] =
  [
    {
      format: "3mf",
      icon: "plate",
      label: "3MF for a slicer",
      detail:
        "The same triangles as STL, in millimetres, with every body its own named object — a lid and its box arrive as two parts to place, not one. Bambu Studio, OrcaSlicer, PrusaSlicer and Cura open it, and orient and arrange it for the bed.",
    },
    {
      format: "stl",
      icon: "mesh",
      label: "STL mesh",
      key: "⌘E",
      detail:
        "The triangles the viewport shows, welded, with every body merged into one mesh. For any tool that reads a mesh, and for a quick look somewhere else.",
    },
    {
      format: "step",
      icon: "kernel",
      label: "STEP solid",
      key: "⇧⌘E",
      detail:
        "Exact surfaces from the B-rep kernel — a mesh cannot be turned back into surfaces after the fact. For a machine shop, and for another CAD program.",
    },
  ];

/** One thing the export menu writes: its drawing, its name and key, and what it is for. */
function ExportEntry(props: { icon: IconName; label: string; keys?: string; detail: string; onPress: () => void }) {
  return (
    <button
      type="button"
      // Nothing has evaluated cleanly, so there is no graph to write
      // out. Say so by being unpressable rather than by failing after
      // the press.
      disabled={!S.lastGraph.value}
      class="flex w-full items-start gap-2.5 px-2 py-1.5 text-left rounded-lg cursor-pointer
             border border-transparent text-ink-dim
             hover:border-accent-edge hover:bg-accent-deep/35
             disabled:opacity-45 disabled:cursor-default
             disabled:hover:border-transparent disabled:hover:bg-transparent"
      onClick={props.onPress}
    >
      <Icon name={props.icon} class="size-6 shrink-0 text-ink" />
      <span class="min-w-0 flex-1">
        <span class="flex items-baseline gap-2 text-ink text-small">
          <span>{props.label}</span>
          <span class="ml-auto font-mono text-ink-dim text-[10.5px]">{props.keys}</span>
        </span>
        <span class="block text-tiny leading-[1.45] mt-0.5">{props.detail}</span>
      </span>
    </button>
  );
}

/** The fourth entry, where the host has a renderer: a picture, not the part. */
const PHOTO = {
  label: "Photo of this view",
  detail:
    "Path traced in a white studio from where you are looking, each body in the material its script gives it. A PNG to keep or share, in about a second.",
};

function Export() {
  const open = useSignal(false);
  const stills = useSignal(false);
  const host = useRef<HTMLDivElement>(null);

  useDismiss(host, () => (open.value = false));
  useEffect(() => {
    void photosOffered().then((offer) => (stills.value = offer?.available === true && !offer.live));
  }, []);

  return (
    <div ref={host} class="relative">
      <button
        type="button"
        class="flex items-center gap-1.5 px-2 py-1 bg-panel-2 text-ink border border-line
               rounded-md text-small cursor-pointer hover:border-accent max-md:px-2.5 max-md:py-2"
        {...tip({
          title: "Export",
          key: "⌘E",
          text: "Written beside the part, in its own project folder, and revealed in Finder. In a browser it goes to your downloads instead — a page cannot choose where, or open a file manager.",
        })}
        onClick={() => (open.value = !open.value)}
      >
        <Icon name="export" class="size-4 shrink-0" />
        <span>export</span>
      </button>

      {open.value && (
        <Glass
          variant="menu"
          layout="absolute top-full left-0 z-40 mt-1.5 w-[min(380px,86vw)] p-1.5
                  max-md:fixed max-md:top-12 max-md:inset-x-2 max-md:w-auto"
        >
          {EXPORTS.map((entry) => (
            <ExportEntry
              key={entry.format}
              icon={entry.icon}
              label={entry.label}
              keys={entry.key}
              detail={entry.detail}
              onPress={() => {
                open.value = false;
                void engine.runExport(entry.format);
              }}
            />
          ))}
          {/* A photo on the view is kept from there, with the camera it is taken from. */}
          {stills.value && !tracedHere.value && (
            <ExportEntry
              icon="photo"
              label={PHOTO.label}
              detail={PHOTO.detail}
              onPress={() => {
                open.value = false;
                void engine.runPhoto();
              }}
            />
          )}
        </Glass>
      )}
    </div>
  );
}

/**
 * Whether the source is on screen.
 *
 * In the titlebar rather than on the viewport, where the section controls live,
 * because it is not about the part: it decides what this window is *for* at the
 * moment — an editor with a preview, or a preview of a part somebody else is
 * authoring. Hiding it leaves the editor mounted and running; see
 * `state.codeVisible`.
 */
function ShowCode() {
  const showing = S.codeVisible.value;
  return (
    <Toggle
      pressed={showing}
      {...tip({
        title: showing ? "Hide the code" : "Show the code",
        key: "⌘\\",
        text: "The part keeps building either way — an agent's edits and your own both land in the same source, whether or not it is on screen.",
      })}
      onClick={() => engine.showCode(!showing)}
    >
      <Icon name="code" class="size-4 shrink-0" />
      <span class="text-small">code</span>
    </Toggle>
  );
}

/**
 * The same file, in whatever the user writes JavaScript in.
 *
 * `part.js` is the authoritative file and the folder is shared, so editing it
 * elsewhere was always allowed; this is only the shortcut to it. Which editor
 * is `PARCAD_EDITOR`, or the first one the host finds installed — never the
 * system's handler for `.js`, which is usually a browser. The status line says
 * which one took it.
 */
function EditElsewhere() {
  const path = S.openPath.value;
  const editor = useSignal<Editor | null>(null);
  useEffect(() => {
    void findEditor().then(
      (found) => (editor.value = found),
      () => {},
    );
  }, []);
  const name = editor.value?.name;
  const icon = editor.value?.icon;
  return (
    <button
      type="button"
      disabled={!path}
      class="flex items-center gap-1.5 px-2 py-1 rounded-md border border-transparent text-ink cursor-pointer
             hover:border-line
             disabled:opacity-45 disabled:cursor-default disabled:hover:border-transparent"
      {...tip({
        title: name ? `Open part.js in ${name}` : "Open part.js in your editor",
        text: "Cursor, VS Code, Zed — whichever is installed, or the one PARCAD_EDITOR names. It opens the part itself, and this window follows what you save there.",
      })}
      onClick={() => void engine.openSourceInEditor()}
    >
      {icon ? (
        // A macOS icon is drawn inset in its canvas; the margin gives the pencil's box back.
        <img src={icon} alt="" class="size-6 max-w-none -m-1 shrink-0" draggable={false} />
      ) : (
        <Icon name="pencil" class="size-4 shrink-0" />
      )}
      <span class="text-small">{name ?? "editor"}</span>
    </button>
  );
}

const REPO = "https://github.com/ierehon1905/parcad";
const LINK = "text-small text-ink-dim hover:text-ink whitespace-nowrap";

/** Where ParCAD web leads: the app it is a tab of, its source, and what it is built on. */
function WebLinks() {
  return (
    <nav class="flex items-center gap-3 pr-1 max-md:hidden">
      <a
        class={LINK}
        href={`${REPO}#install-it`}
        target="_blank"
        rel="noopener"
        onClick={() => count("to_download")}
        {...tip({ title: "Get the app", text: "The same ParCAD on your machine: parts as files, and an agent needs no link." })}
      >
        Get the app
      </a>
      <a class={`${LINK} max-lg:hidden`} href={REPO} target="_blank" rel="noopener">
        Source
      </a>
      <a
        class={`${LINK} max-lg:hidden`}
        href="licenses/NOTICE.md"
        target="_blank"
        rel="noopener"
        {...tip({ title: "Licenses", text: "Built on Open CASCADE Technology, under the LGPL 2.1 with its exception." })}
      >
        Licenses
      </a>
      {accountDoor && (
        <a class={`${LINK} max-xl:hidden`} href={`https://${accountDoor.host}/privacy`} target="_blank" rel="noopener">
          Privacy
        </a>
      )}
      <span class="w-px h-[18px] bg-line" />
    </nav>
  );
}

/** Below this, the last call is recent enough to call the agent active. */
const MCP_ACTIVE_SECS = 20;
/** The spark's colour is the whole of the state. */
const TONE = { live: "text-good", busy: "text-accent", idle: "text-ink-dim" } as const;

function Agent() {
  const mcp = S.mcp.value;
  if (!mcp) return null;

  const chip = describe(mcp);
  return (
    <span
      class={`flex items-center gap-1.5 text-small cursor-default ${chip.tone}`}
      {...tip({ title: "Agent connection", text: chip.detail })}
    >
      <Icon name="agent" class="size-3.5 shrink-0" />
      <span>{chip.text}</span>
    </span>
  );
}

/** One status, as the three things the chip shows. */
function describe(mcp: McpStatus): { text: string; tone: string; detail: string } {
  const idle = mcp.idle_secs;
  const working = idle !== null && idle < MCP_ACTIVE_SECS;

  // The chip says connected or not; the session count stays in the tooltip,
  // where there is room to say what it means. A client that reconnects opens a
  // second session and the endpoint cannot tell that from a second client, so
  // "3 sessions" on the chip would read as three agents.
  let text = "no agent";
  let tone: string = TONE.idle;
  if (mcp.clients > 0) {
    text = working ? "agent working" : `agent idle ${age(idle!)}`;
    tone = working ? TONE.busy : TONE.live;
  } else if (idle !== null) {
    text = `agent's last call ${age(idle)} ago`;
  }

  const lines = [
    mcp.clients > 0
      ? `${mcp.clients} open session${mcp.clients === 1 ? "" : "s"} — a client that reconnects opens another`
      : "no agent connected",
    `endpoint ${mcp.url}`,
  ];
  if (mcp.client) lines.push(`client ${mcp.client}`);
  if (mcp.tool_calls === 0) {
    lines.push("no tool calls yet");
  } else {
    const calls = `${mcp.tool_calls} tool call${mcp.tool_calls === 1 ? "" : "s"}`;
    lines.push(mcp.last_tool ? `${calls}, last ${mcp.last_tool}` : calls);
  }
  lines.push("An agent writes to the same project folder this window reads.");

  return { text, tone, detail: lines.join("\n") };
}

function age(seconds: number): string {
  if (seconds < 60) return `${Math.round(seconds)}s`;
  if (seconds < 3600) return `${Math.round(seconds / 60)}m`;
  return `${Math.round(seconds / 3600)}h`;
}

/** The three things the status line can be, as colour. */
const STATUS_TONE = { "": "text-ink-dim", busy: "text-accent", failed: "text-bad" } as const;

function Status() {
  const { text, tone } = S.status.value;
  // A narrow window has no room for it; a failure is still said in full under the editor.
  return <span id="status" class={`text-small max-md:hidden ${STATUS_TONE[tone]}`}>{text}</span>;
}

