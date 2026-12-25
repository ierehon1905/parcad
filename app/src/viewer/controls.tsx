/**
 * What a person can do to the part in a chat: hide a body, cut the part
 * open, mark faces for the assistant, and move each moving body along the
 * motion its checks declare. The window's own controls, in the
 * window's places, so a part in a chat looks as it does in ParCAD.
 *
 * Every pose is the exact built body moved by the transform its motion names
 * (`motion.ts`); nothing here draws an approximation of the part.
 */

import { computed, effect, signal, useSignal } from "@preact/signals";
import { render } from "preact";
import { useRef } from "preact/hooks";

import { treeOf, type Grouped, type GroupNode, type TreeRow } from "../body-tree";
import { holdTouches } from "../hold-touches";
import { bodyPoses, drawnDrive, valueAt, type Mechanism, type Move } from "../motion";
import { Icon, type IconName } from "../ui/icons";
import { Slider } from "../ui/components/Slider";
import { Glass } from "../ui/components/Glass";
import { IconButton } from "../ui/components/IconButton";
import { SEGMENT_TROUGH, Toggle } from "../ui/components/Toggle";
import { ViewBar } from "../ui/components/ViewBar";
import { TooltipLayer, tip } from "../ui/tooltip";
import { useDismiss } from "../ui/use-dismiss";
import { ViewToolsPanel, cutAcross, type SectionSignals } from "../ui/view-tools-panel";
import { standAsDrawn, standOnBed, type PrintLayout } from "../print-view";
import type { Bounds, Viewport } from "../viewport";
import { clearMarks, drawing, heard, markCount, pencil, takePencil } from "./marks";
import { count } from "./tally";

import type { McpUiDisplayMode } from "@modelcontextprotocol/ext-apps";

export interface ShownBody extends Grouped {
  reference: boolean;
}

const bodies = signal<ShownBody[]>([]);
const mechanisms = signal<Mechanism[]>([]);
/** Each mechanism's drive, 0 to 1. */
const drives = signal<number[]>([]);
const hidden = signal<ReadonlySet<string>>(new Set());
/** The window's section, kept here: the viewer has no window state. */
const section: SectionSignals = { axis: signal<"" | "x" | "y" | "z">(""), at: signal(0), keep: signal<"below" | "above">("below") };
const partBounds = signal<Bounds | undefined>(undefined);
const viewportRef: { current: Viewport | undefined } = { current: undefined };
/** The pieces on the printer's bed, for a part that has some. */
const layout = signal<PrintLayout | undefined>(undefined);
type View = "model" | "print";
const view = signal<View>("model");
const printing = computed(() => view.value === "print");
const VIEWS: Record<View, { icon: IconName; label: string; text: string }> = {
  model: { icon: "kernel", label: "Model", text: "The part as it is used." },
  print: { icon: "plate", label: "Print", text: "Its pieces on your printer's bed, the way they print. One that does not fit is red." },
};
/** The views this part and this page have, Model always among them. */
const views = computed(() => {
  const offered: Record<View, boolean> = { model: true, print: layout.value !== undefined };
  return (Object.keys(VIEWS) as View[]).filter((name) => offered[name]);
});
/** The mechanism sweeping on its own, if one is. */
const playing = signal<number | undefined>(undefined);
/** Whether a part has arrived: a one-body part names no bodies and still gets its controls. */
const partShown = signal(false);

export const displayMode = signal<McpUiDisplayMode>("inline");
/** Room to float the bodies over the part, as Fusion floats its browser; below it they go under the part. */
const WIDE = matchMedia("(min-width: 40rem)");
const wide = signal(WIDE.matches);
WIDE.addEventListener("change", () => (wide.value = WIDE.matches));
/** As narrow as a phone, or as a chat beside something else. */
const NARROW = matchMedia("(max-width: 26rem)");
const narrow = signal(NARROW.matches);
NARROW.addEventListener("change", () => (narrow.value = NARROW.matches));
export const availableDisplayModes = signal<readonly McpUiDisplayMode[]>([]);
/** A small card that can be expanded is for looking: the work is done where it expands to, so it shows two buttons and whatever tool is in use. */
const small = computed(() => narrow.value && displayMode.value !== "fullscreen" && availableDisplayModes.value.includes("fullscreen"));

/** One sweep across a mechanism's whole drive, in seconds. */
const SWEEP_S = 2.2;

/** Draw the controls: the ones that sit on the view, and the panel under it. */
export function mountControls(
  viewport: Viewport,
  onView: HTMLElement,
  under: HTMLElement,
  marksLine: HTMLElement,
  onRequestDisplayMode?: (mode: McpUiDisplayMode) => void,
) {
  framed = viewport;
  viewportRef.current = viewport;
  effect(() => {
    if (section.axis.value) count("section");
  });
  effect(() => {
    // A part in one body has no name to give, and is drawn under none.
    const names = bodies.value.length ? bodies.value.map((body) => body.name) : [""];
    if (printing.value && layout.value) standOnBed(viewport, layout.value, names, hidden.value);
    else standAsDrawn(viewport, names, hidden.value);
  });
  effect(() => {
    if (printing.value) return;
    // Showing or hiding a body stands every one as drawn again, just above.
    void hidden.value;
    const poses = bodyPoses(mechanisms.value, drives.value);
    for (const { moves } of mechanisms.value) for (const { body } of moves) viewport.setBodyPose(body, poses.get(body));
  });
  const stage = onView.parentElement!;
  const onPart = (target: EventTarget | null) => target instanceof HTMLCanvasElement;
  // Turning and pinching the part, never scrolling the chat; the buttons on it keep their taps.
  holdTouches(stage, onPart);
  render(<OnView viewport={viewport} onRequestDisplayMode={onRequestDisplayMode} />, onView);
  render(<Panel />, under);
  render(<Marks />, marksLine);
}

/** A part to show: every body shown, every mechanism at its drawn pose; `again`, the same part after a save, keeps how it was being looked at. */
export function showPart(partBodies: ShownBody[], partMechanisms: Mechanism[], printLayout: PrintLayout | undefined, bounds: Bounds, again = false) {
  partBounds.value = bounds;
  playing.value = undefined;
  layout.value = printLayout;
  bodies.value = partBodies;
  mechanisms.value = partMechanisms;
  if (again) {
    const names = new Set(partBodies.map((body) => body.name));
    hidden.value = new Set([...hidden.value].filter((name) => names.has(name)));
    if (!views.value.includes(view.value)) view.value = "model";
    if (drives.value.length !== partMechanisms.length) drives.value = partMechanisms.map(drawnDrive);
  } else {
    section.axis.value = "";
    view.value = "model";
    hidden.value = new Set();
    drives.value = partMechanisms.map(drawnDrive);
  }
  partShown.value = true;
}

/** The part left for the list: what was over it goes with it, and the way back is all that is on the view until the next. */
export function hidePart() {
  playing.value = undefined;
  partShown.value = false;
}

/** To the list of parts. A part the assistant opened offers it only expanded: in a card in the chat, the chat is where one goes back to. */
export const wayBack = signal<{ fromList: boolean; go: () => void } | undefined>(undefined);
const listOffered = computed(() => wayBack.value && (wayBack.value.fromList || displayMode.value === "fullscreen"));

let containerHeightFixed = false;
let framed: Viewport | undefined;
/** Update the display-mode controls, and whether the page fills its frame, from the host's reported context. */
export function setDisplayMode(
  current: McpUiDisplayMode | undefined,
  available: readonly McpUiDisplayMode[] | undefined,
  heightFixed?: boolean,
) {
  if (current) displayMode.value = current;
  if (available) availableDisplayModes.value = available;
  if (heightFixed !== undefined) containerHeightFixed = heightFixed;
  document.body.dataset.displayMode = displayMode.value;
  // A pane of a fixed height, like Antigravity's beside the chat, is filled as a fullscreen frame is.
  const fill = String(displayMode.value === "fullscreen" || containerHeightFixed);
  if (document.body.dataset.fill === fill) return;
  document.body.dataset.fill = fill;
  reframeUntil = performance.now() + REFRAME_WINDOW_MS;
  frameResized();
}

// A host animates its frame open after a change of mode: the part is framed again once the size settles, or it is cropped.
const REFRAME_WINDOW_MS = 1500;
const SETTLED_MS = 150;
let reframeUntil = 0;
let reframe: ReturnType<typeof setTimeout> | undefined;
/** Frame the part again when the frame stops changing size, for a while after a change of mode. */
export function frameResized() {
  if (performance.now() > reframeUntil) return;
  clearTimeout(reframe);
  reframe = setTimeout(() => framed?.lookAgain(), SETTLED_MS);
}

// Along the top, as in the window: Model or Print on the left, what changes the view on the right, and the tools under it.
function OnView({
  viewport,
  onRequestDisplayMode,
}: {
  viewport: Viewport;
  onRequestDisplayMode?: (mode: McpUiDisplayMode) => void;
}) {
  // Over the "building" screen too, which has no way out of its own.
  if (!partShown.value) return listOffered.value ? <><div class="absolute top-2 left-2 z-10"><BackToList /></div><TooltipLayer /></> : null;
  const expanded = displayMode.value !== "inline";
  const target: McpUiDisplayMode | undefined = expanded
    ? availableDisplayModes.value.includes("inline")
      ? "inline"
      : undefined
    : availableDisplayModes.value.includes("fullscreen")
      ? "fullscreen"
      : undefined;
  const modeLabel =
    displayMode.value === "fullscreen" ? "Back to chat" : displayMode.value === "pip" ? "Restore" : "Expand";
  return (
    <>
      <div class="pointer-events-none absolute inset-2 flex items-start gap-2">
        <ViewBar
          layout="h-full flex-1"
          shown={
            <>
              <div class="flex items-start gap-2">
                <BackToList />
                {small.value ? <MoreMenu viewport={viewport} /> : <ViewSwitch viewport={viewport} />}
              </div>
              <FloatingBodies />
            </>
          }
          tools={
            // A section cuts the part as drawn; on the bed there is none to place.
            view.value === "model" && (!small.value || section.axis.value !== "") && (
              <div class="pointer-events-auto">
                <ViewToolsPanel section={section} bounds={partBounds} viewport={viewportRef} />
              </div>
            )
          }
        />
        <div class="relative z-40 flex flex-col items-end gap-2">
          {target && onRequestDisplayMode && (
            <Glass variant="hud" layout="pointer-events-auto p-1">
              <IconButton icon={expanded ? "collapse" : "expand"} label={modeLabel} onClick={() => onRequestDisplayMode(target)} {...tip({ title: modeLabel })} />
            </Glass>
          )}
          <Tools />
        </div>
      </div>
      <TooltipLayer />
    </>
  );
}

function BackToList() {
  if (!listOffered.value) return null;
  return (
    <Glass variant="hud" layout="pointer-events-auto p-1">
      <IconButton icon="parts" label="My parts" onClick={() => wayBack.value?.go()} {...tip({ title: "My parts" })} />
    </Glass>
  );
}

function show(name: View, viewport: Viewport) {
  if (name === view.value) return;
  const stood = printing.value;
  playing.value = undefined;
  if (name !== "model") section.axis.value = "";
  if (name === "print") count("print_view");
  view.value = name;
  // The part is framed again only when what it stands on changes.
  if (printing.value !== stood) viewport.lookAgain();
}

/** Model, and Print for a part that has pieces to print. */
function ViewSwitch({ viewport }: { viewport: Viewport }) {
  if (views.value.length < 2) return null;
  return (
    <Glass variant="hud" layout="pointer-events-auto p-1 text-tiny">
      <div class={SEGMENT_TROUGH} role="group" aria-label="Shown as">
        {views.value.map((name) => (
          <Toggle
            key={name}
            size="segment"
            pressed={view.value === name}
            onClick={() => show(name, viewport)}
            {...tip({ title: VIEWS[name].label, text: VIEWS[name].text })}
          >
            <span class="px-1">{VIEWS[name].label}</span>
          </Toggle>
        ))}
      </div>
    </Glass>
  );
}

/** Everything a small card has no room to keep on the part. */
function MoreMenu({ viewport }: { viewport: Viewport }) {
  const open = useSignal(false);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, (event) => {
    if (!open.value) return;
    // Esc closes the menu and leaves the marks, which the next one clears.
    event.stopPropagation();
    open.value = false;
  });
  const cutting = section.axis.value !== "";
  const pick = (act: () => void) => () => {
    open.value = false;
    act();
  };
  return (
    <>
      {/* The press that closes the menu is not one on the part, which would pin a spot. */}
      {open.value && <div class="pointer-events-auto fixed inset-0 z-30" />}
      <div ref={host} class="pointer-events-auto relative z-40">
        <Glass variant="hud" layout="p-1">
          <IconButton icon="more" label="More" pressed={open.value} aria-haspopup="menu" aria-expanded={open.value} onClick={() => (open.value = !open.value)} />
        </Glass>
        {open.value && (
          <Glass variant="menu" layout="absolute top-full left-0 mt-1.5 w-max p-1">
            <div role="menu" aria-label="More">
              {views.value.length > 1 && (
                <>
                  {views.value.map((name) => (
                    <MenuRow key={name} role="menuitemradio" icon={VIEWS[name].icon} label={VIEWS[name].label} on={view.value === name} onClick={pick(() => show(name, viewport))} />
                  ))}
                  <hr class="mx-2 my-1 border-t border-line" />
                </>
              )}
              {/* Where the chat passes no marks on, there is nobody to draw for. */}
              {heard.value && <MenuRow role="menuitemcheckbox" icon="pencil" label="Draw on the part" on={drawing.value} onClick={pick(() => takePencil(!pencil.value))} />}
              <MenuRow
                role="menuitemcheckbox"
                icon="section"
                label="Section"
                on={cutting}
                onClick={pick(() => {
                  show("model", viewport);
                  cutAcross(cutting ? "" : "y", section, partBounds.peek(), viewport);
                })}
              />
            </div>
          </Glass>
        )}
      </div>
    </>
  );
}

function MenuRow({ icon, label, on, ...rest }: { icon: IconName; label: string; on: boolean; role: "menuitemradio" | "menuitemcheckbox"; onClick: () => void }) {
  return (
    <button type="button" aria-checked={on} class={`flex h-9 w-full cursor-pointer items-center gap-2.5 rounded-lg pr-4 pl-2 text-left text-small hover:bg-accent-deep/35 ${on ? "text-accent" : "text-ink"}`} {...rest}>
      <Icon name={icon} class="size-4 shrink-0" />
      {label}
    </button>
  );
}

/** The bodies over the part, where there is room; in a narrow card they are under it (`Panel`). */
function FloatingBodies() {
  if (!wide.value || bodies.value.length < 2 || printing.value) return null;
  return (
    <Glass variant="hud" layout="pointer-events-auto flex min-h-0 w-40 flex-col py-1.5 px-1">
      <h3 class="m-0 px-1.5 pb-0.5 text-[10px] font-medium uppercase tracking-[0.06em] text-ink-dim">Bodies</h3>
      <div class="min-h-0 overflow-y-auto">
        <BodyRows rows={treeOf(bodies.value)} layout="column" />
      </div>
    </Glass>
  );
}

/** What the pointer does to the part, one under the other down the right edge, where there is room for the next one. */
function Tools() {
  // Where the chat passes no marks on, there is nobody to draw for.
  if (!heard.value) return null;
  // A small card keeps the pencil in its menu, and shows it only to be put down.
  if (small.value && !drawing.value) return null;
  return (
    <Glass variant="hud" layout="pointer-events-auto flex flex-col gap-1 p-1">
      <IconButton
        icon="pencil"
        label="Draw on the part"
        pressed={drawing.value}
        onClick={() => takePencil(!pencil.value)}
        {...tip({
          title: "Draw on the part",
          text: "Circle or paint a place, and the assistant reads where it is. Press again to turn the part.",
          key: "Shift",
        })}
      />
    </Glass>
  );
}

/** What a press on the part does now, in as many words as the line has room for. */
function howToMark(): string {
  if (!wide.value) return drawing.value ? "Drag to draw" : "Tap to pin a spot";
  if (drawing.value) return "Drag to circle or paint an area · click to pin a spot";
  return heard.value ? "Click to pin a spot · take the pencil to circle or paint an area" : "Click to pin a spot";
}

/** What is marked for the assistant, on the status line under the part rather than over it. */
function Marks() {
  if (!partShown.value) return null;
  const count = markCount.value;
  if (count === 0) {
    return <span class="truncate text-ink-dim">{howToMark()}</span>;
  }
  const what = !wide.value ? `${count} marked` : count === 1 ? "1 spot marked" : `${count} spots marked`;
  return (
    <span class="flex min-w-0 items-center gap-1.5">
      <span class="size-1.5 shrink-0 rounded-full bg-accent" />
      <span class="truncate text-ink">
        {what}
        {(wide.value || !heard.value) && <span class="text-ink-dim">{heard.value ? " for the assistant" : " · this chat does not pass marks on"}</span>}
      </span>
      <button
        type="button"
        class="shrink-0 rounded px-1 text-ink-dim underline decoration-line underline-offset-2 hover:text-ink cursor-pointer"
        onClick={clearMarks}
        {...tip({ title: "Clear the marks", key: "Esc" })}
      >
        clear
      </button>
    </span>
  );
}

function Panel() {
  // Bodies float over the part where there is room (`OnView`); here only in a narrow card.
  const many = bodies.value.length > 1 && !wide.value;
  // On the bed every printed piece shows, and nothing moves.
  if (printing.value || (!many && mechanisms.value.length === 0)) return null;
  return (
    <div class="flex flex-col gap-1 border-t border-line bg-panel px-2 py-1.5">
      {many && <BodyRows rows={treeOf(bodies.value)} layout="strip" />}
      {mechanisms.value.map((mechanism, i) => (
        <MotionRow key={i} mechanism={mechanism} index={i} />
      ))}
    </div>
  );
}

const CHIP = "flex min-w-0 max-w-40 items-center gap-1.5 px-1.5 py-1 rounded cursor-pointer text-tiny hover:bg-panel-2";

const CHIP_COLOURS = {
  shown: "text-ink",
  /** The thing the part holds, in the colour it is drawn in. */
  reference: "text-reference",
  hidden: "text-ink-dim line-through decoration-ink-dim/60",
};

/** Show these bodies, or hide them. */
function setShown(names: string[], shown: boolean) {
  const next = new Set(hidden.value);
  for (const name of names) {
    if (shown) next.delete(name);
    else next.add(name);
  }
  if (!shown) count("body_hidden");
  hidden.value = next;
}

/** Down the side of the part, or across the strip under it. */
type Layout = "column" | "strip";

const hasGroup = (rows: TreeRow<ShownBody>[]) => rows.some((row) => "group" in row);

/** Groups under the part stand in columns: wrapped as bodies are, their chevrons read as a path of links. */
function rowsLayout(rows: TreeRow<ShownBody>[], layout: Layout): string {
  if (layout === "column") return "flex flex-col";
  return hasGroup(rows) ? "grid grid-cols-[repeat(auto-fill,minmax(6.75rem,1fr))]" : "flex flex-wrap gap-x-1";
}

function BodyRows({ rows, layout, nested = false }: { rows: TreeRow<ShownBody>[]; layout: Layout; nested?: boolean }) {
  const beside = hasGroup(rows);
  return (
    <div class={`${rowsLayout(rows, layout)} ${nested ? "col-span-full pl-9" : ""}`}>
      {rows.map((row) =>
        "group" in row ? (
          <GroupChip key={row.group.path} group={row.group} layout={layout} />
        ) : (
          <BodyChip key={row.body.name} body={row.body} place={beside ? "ml-5" : ""} />
        ),
      )}
    </div>
  );
}

/** A group's name, which shows or hides every body in it, and a chevron for the bodies themselves. */
function GroupChip({ group, layout }: { group: GroupNode<ShownBody>; layout: Layout }) {
  const open = useSignal(false);
  const names = group.bodies.map((body) => body.name);
  const shown = names.filter((name) => !hidden.value.has(name)).length;
  const tone = !shown ? "hidden" : group.bodies.every((body) => body.reference) ? "reference" : "shown";
  return (
    <>
      <div class="flex min-w-0 items-center">
        <button
          type="button"
          aria-expanded={open.value}
          aria-label={open.value ? `Fold ${group.name}` : `Unfold ${group.name}`}
          class="flex h-6 w-5 shrink-0 cursor-pointer items-center justify-center rounded text-ink-dim hover:bg-panel-2 hover:text-ink"
          onClick={() => (open.value = !open.value)}
        >
          <Icon name="chevron" class={`size-3.5 transition-transform ${open.value ? "" : "-rotate-90"}`} />
        </button>
        <button type="button" aria-pressed={shown > 0} class={`${CHIP} flex-1 ${CHIP_COLOURS[tone]}`} onClick={() => setShown(names, !shown)}>
          <Icon name={shown ? "eye" : "hidden"} class="size-3.5 shrink-0" />
          <span class="truncate font-medium">{group.name}</span>
          <span class="shrink-0 font-mono tabular-nums text-ink-dim">{shown && shown < names.length ? `${shown}/${names.length}` : names.length}</span>
        </button>
      </div>
      {open.value && <BodyRows rows={group.rows} layout={layout} nested />}
    </>
  );
}

/** A body's name, which shows or hides it. */
function BodyChip({ body, place }: { body: ShownBody; place: string }) {
  const shown = !hidden.value.has(body.name);
  const tone = !shown ? "hidden" : body.reference ? "reference" : "shown";
  return (
    <button
      type="button"
      aria-pressed={shown}
      class={`${CHIP} ${place} ${CHIP_COLOURS[tone]}`}
      onClick={() => setShown([body.name], !shown)}
    >
      <Icon name={shown ? "eye" : "hidden"} class="size-3.5 shrink-0" />
      <span class="truncate">{body.name}</span>
    </button>
  );
}

function MotionRow({ mechanism, index }: { mechanism: Mechanism; index: number }) {
  const [low, high] = mechanism.drive;
  const drive = drives.value[index] ?? low;
  const along = (d: number) => (d - low) / (high - low);
  const { label } = mechanism;
  // The slider reads in the first moving body's own unit: a lever's degrees, a drawer's mm.
  const lead = mechanism.moves.find((move) => move.kind !== "rides") ?? mechanism.moves[0];
  const value = format(lead, valueAt(lead, drive));
  return (
    <div class="flex items-center gap-2.5">
      <Toggle
        size="segment"
        pressed={playing.value === index}
        aria-label={playing.value === index ? `Stop ${label}` : `Move ${label}`}
        onClick={() => play(index)}
      >
        <Icon name={playing.value === index ? "pause" : "play"} class="size-3.5" />
      </Toggle>
      {/* The value beside its name, where the eye goes after the label, not past the end of the track. */}
      <span class="flex shrink-0 flex-col leading-tight">
        <span class="max-w-20 truncate text-small text-ink-dim">{label}</span>
        <span class="min-w-[6.5ch] font-mono text-small text-ink">{value}</span>
      </span>
      <Slider
        at={along(drive)}
        marks={mechanism.failsAt.map(along)}
        label={label}
        text={value}
        onMove={(at) => {
          playing.value = undefined;
          setDrive(index, low + at * (high - low));
        }}
      />
    </div>
  );
}

function format(move: Move, value: number): string {
  const text = move.kind === "turn" ? `${Math.round(value)}°` : `${value.toFixed(1)} mm`;
  return text.replace("-", "−").replace(/^−(0(\.0)?)(°| mm)$/, "$1$3");
}

function setDrive(index: number, drive: number) {
  const next = [...drives.value];
  next[index] = drive;
  drives.value = next;
}

/** Sweep a mechanism end to end and back until stopped, from wherever it is now. */
function play(index: number) {
  if (playing.value === index) {
    playing.value = undefined;
    return;
  }
  playing.value = index;
  count("motion_played");
  const [low, high] = mechanisms.value[index].drive;
  let heading = drives.value[index] >= high ? -1 : 1;
  let last = performance.now();
  const step = (now: number) => {
    if (playing.value !== index) return;
    const seconds = (now - last) / 1000;
    last = now;
    let at = (drives.value[index] - low) / (high - low) + (heading * seconds) / SWEEP_S;
    if (at >= 1) {
      at = 1;
      heading = -1;
    } else if (at <= 0) {
      at = 0;
      heading = 1;
    }
    setDrive(index, low + at * (high - low));
    requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}
