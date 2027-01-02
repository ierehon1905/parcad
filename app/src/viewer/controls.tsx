/**
 * What a person can do to the part in a chat: hide a body, cut the part
 * open, mark faces for the assistant, and move each moving body along the
 * motion its checks declare. The window's own controls, in the
 * window's places, so a part in a chat looks as it does in ParCAD.
 *
 * Every pose is the exact built body moved by the transform its motion names
 * (`motion.ts`); nothing here draws an approximation of the part.
 */

import { batch, computed, effect, signal, useSignal } from "@preact/signals";
import { render, type ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { treeOf, type Grouped, type GroupNode, type TreeRow } from "../body-tree";
import { holdTouches } from "../hold-touches";
import type { Mechanism } from "../motion";
import { Movements } from "../movements";
import { Icon, type IconName } from "../ui/icons";
import { Glass } from "../ui/components/Glass";
import { IconButton } from "../ui/components/IconButton";
import { Popup } from "../ui/components/Popup";
import { SEGMENT_TROUGH, Toggle } from "../ui/components/Toggle";
import { ViewBar } from "../ui/components/ViewBar";
import { MovementList, MovementRows } from "../ui/movement-rows";
import { TooltipLayer, tip } from "../ui/tooltip";
import { PhotoWait } from "../ui/timed-wait";
import { PhotoDress, type DressOffer, type DressSignals } from "../ui/photo-dress";
import { useDismiss } from "../ui/use-dismiss";
import { said, words, type Said } from "../words";
import { ViewToolsPanel, cutAcross, type SectionSignals } from "../ui/view-tools-panel";
import { standAsDrawn, standOnBed, type PrintLayout } from "../print-view";
import type { Bounds, Viewport } from "../viewport";
import { card, type Photographer } from "../photo-tracer";
import { leftAs, noLonger, photographing } from "./left-as";
import { clearMarks, drawing, heard, markable, markCount, pencil, takePencil } from "./marks";
import { ShareButton } from "./share";
import { count } from "./tally";

import type { McpUiDisplayMode } from "@modelcontextprotocol/ext-apps";

export interface ShownBody extends Grouped {
  reference: boolean;
}

const bodies = signal<ShownBody[]>([]);
const movements = new Movements(() => count("motion_played"));
const hidden = signal<ReadonlySet<string>>(new Set());
/** The window's section, kept here: the viewer has no window state. */
const section: SectionSignals = { axis: signal<"" | "x" | "y" | "z">(""), at: signal(0), keep: signal<"below" | "above">("below") };
const partBounds = signal<Bounds | undefined>(undefined);
const viewportRef: { current: Viewport | undefined } = { current: undefined };
/** The pieces on the printer's bed, for a part that has some. */
const layout = signal<PrintLayout | undefined>(undefined);
type View = "model" | "print" | "photo";
const view = signal<View>("model");
const printing = computed(() => view.value === "print");
const VIEWS: Record<View, { icon: IconName; text: "modelText" | "printText" | "photoText" }> = {
  model: { icon: "kernel", text: "modelText" },
  print: { icon: "plate", text: "printText" },
  photo: { icon: "photo", text: "photoText" },
};
/** Whether this page has a graphics card to trace a photo on. */
const photographed = signal(false);
/** How the part is photographed: by a window, as it comes off the printer, until the person picks otherwise. */
const dress: DressSignals = { scene: signal("window"), material: signal(""), layerLines: signal(true) };
/** What there is to pick from: the server's word, with the first photo. */
const dresses = signal<DressOffer | undefined>(undefined);
/** A photo being set up: which one, and what the part's build took. */
export interface PhotoWaits {
  photo: number;
  buildMs?: number;
}
/** What the photo is waiting for, or why there is none. */
const photoSays = signal<Said | PhotoWaits | undefined>(undefined);
/** The views this part and this page have, Model always among them. */
const views = computed(() => {
  const offered: Record<View, boolean> = { model: true, print: layout.value !== undefined, photo: photographed.value };
  return (Object.keys(VIEWS) as View[]).filter((name) => offered[name]);
});
/** Counts the parts drawn, so that a save is photographed again. */
const partDrawn = signal(0);
/** Whether a part has arrived: a one-body part names no bodies and still gets its controls. */
const partShown = signal(false);

export const displayMode = signal<McpUiDisplayMode>("inline");
/** Room to float the bodies over the part, as Fusion floats its browser; below it they go under the part. */
const WIDE = matchMedia("(min-width: 40rem)");
const wide = signal(WIDE.matches);
WIDE.addEventListener("change", () => (wide.value = WIDE.matches));
/** As narrow as a phone, or as a chat beside something else. */
const NARROW = matchMedia("(max-width: 26rem)");
export const narrow = signal(NARROW.matches);
NARROW.addEventListener("change", () => (narrow.value = NARROW.matches));
export const availableDisplayModes = signal<readonly McpUiDisplayMode[]>([]);
/** A small card that can be expanded is for looking: the work is done where it expands to, so the views and the tools wait in a menu until one is in use. */
const small = computed(() => narrow.value && displayMode.value !== "fullscreen" && availableDisplayModes.value.includes("fullscreen"));

/** Draw the controls: the ones that sit on the view, and the panel under it. */
export function mountControls(
  viewport: Viewport,
  onView: HTMLElement,
  under: HTMLElement,
  marksLine: HTMLElement,
  onRequestDisplayMode: ((mode: McpUiDisplayMode) => void) | undefined,
  /** Traces photos of the part into `canvas`. */
  photograph: (canvas: HTMLCanvasElement, says: (what: Said | PhotoWaits | undefined) => void, offers: (what: DressOffer) => void) => Photographer,
) {
  framed = viewport;
  viewportRef.current = viewport;
  void card().then((found) => (photographed.value = found !== undefined));
  const photo = document.createElement("canvas");
  photo.className = "absolute inset-0 size-full pointer-events-none opacity-0";
  onView.before(photo);
  effect(() => {
    markable.value = view.value !== "photo";
    if (view.value !== "photo") return;
    viewport.setPicking(false);
    const photographer = photograph(
      photo,
      (what) => (photoSays.value = what),
      (what) => (dresses.value = what),
    );
    const undress = effect(() => {
      void partDrawn.value;
      const look = { scene: dress.scene.value, material: dress.material.value || undefined, layer_lines: dress.layerLines.value };
      photographing(shownAs, look);
      photographer.take({ ...look, without: [...hidden.value] });
    });
    return () => {
      undress();
      photographer.stop();
      noLonger();
      photoSays.value = undefined;
      viewport.setPicking(true);
    };
  });
  effect(() => {
    if (section.axis.value) count("section");
  });
  effect(() => {
    void view.value;
    // A part in one body has no name to give, and is drawn under none.
    const names = bodies.value.length ? bodies.value.map((body) => body.name) : [""];
    if (printing.value && layout.value) standOnBed(viewport, layout.value, names, hidden.value);
    else standAsDrawn(viewport, names, hidden.value);
  });
  effect(() => {
    if (printing.value) return;
    // The photo is of the part as it was drawn.
    if (view.value === "photo") return;
    // Showing or hiding a body stands every one as drawn again, just above.
    void hidden.value;
    movements.pose(viewport);
  });
  const stage = onView.parentElement!;
  const onPart = (target: EventTarget | null) => target instanceof HTMLCanvasElement;
  // Turning and pinching the part, never scrolling the chat; the buttons on it keep their taps.
  holdTouches(stage, onPart);
  render(<OnView viewport={viewport} onRequestDisplayMode={onRequestDisplayMode} />, onView);
  render(<Panel />, under);
  render(<Marks />, marksLine);
}

/** The name of the part on screen. */
let shownAs = "";

/** A part to show: every body shown, every mechanism at its drawn pose; `again`, the same part after a save, keeps how it was being looked at. */
export function showPart(name: string, partBodies: ShownBody[], partMechanisms: Mechanism[], printLayout: PrintLayout | undefined, bounds: Bounds, again = false) {
  const left = again ? undefined : leftAs(name);
  if (!again) viewPicked = false;
  shownAs = name;
  partBounds.value = bounds;
  layout.value = printLayout;
  bodies.value = partBodies;
  movements.show(partMechanisms, again);
  if (again) {
    const names = new Set(partBodies.map((body) => body.name));
    hidden.value = new Set([...hidden.value].filter((name) => names.has(name)));
    if (!views.value.includes(view.value)) view.value = "model";
  } else {
    section.axis.value = "";
    view.value = "model";
    hidden.value = new Set();
  }
  partShown.value = true;
  partDrawn.value += 1;
  if (left) void backToPhoto(left);
}

/** A part left in Photo is a photo again, unless the person has gone on to something else since. */
async function backToPhoto(left: NonNullable<ReturnType<typeof leftAs>>) {
  const part = shownAs;
  if (!(await card()) || shownAs !== part || view.peek() !== "model") return;
  batch(() => {
    dress.scene.value = left.scene;
    dress.material.value = left.material ?? "";
    dress.layerLines.value = left.layer_lines;
    view.value = "photo";
  });
}

/** The part left for the list: what was over it goes with it, and the way back is all that is on the view until the next. */
export function hidePart() {
  movements.stop();
  partShown.value = false;
}

/** To the list of parts, at every size of the view: a button that comes and goes with the size is looked for where it was last seen. */
export const toList = signal<(() => void) | undefined>(undefined);

/** Whether the page fills its frame: the part then runs to every edge, and what stood under it floats over it. */
export const filled = signal(false);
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
  filled.value = fill === "true";
  reframeSoon();
}

// A host animates its frame open after a change of mode: the part is framed again once the size settles, or it is cropped.
const REFRAME_WINDOW_MS = 1500;
const SETTLED_MS = 150;
let reframeUntil = 0;
let reframe: ReturnType<typeof setTimeout> | undefined;
/** The room for the part has changed: frame it again once that settles. */
export function reframeSoon() {
  reframeUntil = performance.now() + REFRAME_WINDOW_MS;
  frameResized();
}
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
  if (!partShown.value) return toList.value ? <><div class="absolute top-2 left-2 z-10"><ToList /></div><TooltipLayer /></> : null;
  const expanded = displayMode.value !== "inline";
  const target: McpUiDisplayMode | undefined = expanded
    ? availableDisplayModes.value.includes("inline")
      ? "inline"
      : undefined
    : availableDisplayModes.value.includes("fullscreen")
      ? "fullscreen"
      : undefined;
  const modeLabel =
    displayMode.value === "fullscreen" ? words.value.backToChat : displayMode.value === "pip" ? words.value.restore : words.value.expand;
  return (
    <>
      {/* Ends above what floats over the foot of a filled frame, or the last row of a long list would lie under it. */}
      <div class="pointer-events-none absolute inset-x-2 top-2 bottom-[calc(var(--floor,0px)+8px)] flex items-start gap-2">
        <ViewBar
          layout="h-full flex-1"
          shown={
            <>
              {/* A row with nothing in it takes no gap, or what is under it stands lower than the controls beside it. */}
              <div class="flex items-start gap-2 empty:hidden">
                <ToList />
                {small.value ? <MoreMenu viewport={viewport} /> : <ViewSwitch viewport={viewport} />}
              </div>
              <PhotoTools />
              <FloatingBodies />
              <FloatingMovements />
            </>
          }
          tools={
            // A section cuts the part as drawn; on the bed and in a photo there is none to place.
            view.value === "model" && (!small.value || section.axis.value !== "") && (
              <div class="pointer-events-auto">
                <ViewToolsPanel section={section} bounds={partBounds} viewport={viewportRef} />
              </div>
            )
          }
        />
        <div class="relative z-40 flex flex-col items-end gap-2">
          <div class="relative z-50 flex gap-2 empty:hidden">
            <ShareButton />
            {target && onRequestDisplayMode && (
              <Glass variant="hud" layout="pointer-events-auto p-1">
                <IconButton icon={expanded ? "collapse" : "expand"} label={modeLabel} onClick={() => onRequestDisplayMode(target)} {...tip({ title: modeLabel })} />
              </Glass>
            )}
          </div>
          {view.value !== "photo" && <Tools />}
        </div>
      </div>
      <TooltipLayer />
    </>
  );
}

function ToList() {
  const open = toList.value;
  if (!open) return null;
  return (
    <Glass variant="hud" layout="pointer-events-auto p-1">
      <IconButton icon="parts" label={words.value.myParts} onClick={open} {...tip({ title: words.value.myParts })} />
    </Glass>
  );
}

/** Whether Model, Print or Photo was pressed since the part was opened. */
export let viewPicked = false;

function show(name: View, viewport: Viewport) {
  // Pressed again where there is none, Photo is taken again.
  if (name === "photo" && name === view.value && photoSays.value) partDrawn.value += 1;
  if (name === view.value) return;
  viewPicked = true;
  const stood = printing.value;
  movements.stop();
  if (name !== "model") section.axis.value = "";
  if (name === "print") count("print_view");
  view.value = name;
  // The part is framed again only when what it stands on changes.
  if (printing.value !== stood) viewport.lookAgain();
}

/** Model, Print for a part that has pieces to print, and Photo where there is a graphics card for it. */
function ViewSwitch({ viewport }: { viewport: Viewport }) {
  if (views.value.length < 2) return null;
  return (
    <Glass variant="hud" layout="pointer-events-auto p-1 text-tiny">
      <div class={SEGMENT_TROUGH} role="group" aria-label={words.value.shownAs}>
        {views.value.map((name) => (
          <Toggle
            key={name}
            size="segment"
            pressed={view.value === name}
            onClick={() => show(name, viewport)}
            {...tip({ title: words.value[name], text: words.value[VIEWS[name].text] })}
          >
            <span class="px-1">{words.value[name]}</span>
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
          <IconButton icon="more" label={words.value.more} pressed={open.value} aria-haspopup="menu" aria-expanded={open.value} onClick={() => (open.value = !open.value)} />
        </Glass>
        {open.value && (
          <Popup from={host} role="menu" label={words.value.more} layout="w-max p-1">
            {views.value.length > 1 && (
              <>
                {views.value.map((name) => (
                  <MenuRow key={name} role="menuitemradio" icon={VIEWS[name].icon} label={words.value[name]} on={view.value === name} onClick={pick(() => show(name, viewport))} />
                ))}
                <hr class="mx-2 my-1 border-t border-line" />
              </>
            )}
            {/* Where the chat passes no marks on, there is nobody to draw for. */}
            {heard.value && <MenuRow role="menuitemcheckbox" icon="pencil" label={words.value.draw} on={drawing.value} onClick={pick(() => {
              show("model", viewport);
              takePencil(!pencil.value);
            })} />}
            <MenuRow
              role="menuitemcheckbox"
              icon="section"
              label={words.value.section}
              on={cutting}
              onClick={pick(() => {
                show("model", viewport);
                cutAcross(cutting ? "" : "y", section, partBounds.peek(), viewport);
              })}
            />
          </Popup>
        )}
      </div>
    </>
  );
}

/** What the photo is taken of the part in, where there is room (in a narrow pane it is under it, `Panel`; in a small card, nowhere), and what it waits for. */
function PhotoTools() {
  if (view.value !== "photo") return null;
  return (
    <>
      {wide.value && dresses.value && (
        <Glass variant="hud" layout="pointer-events-auto flex max-w-full flex-col gap-1 p-1 text-ink-dim text-tiny">
          <PhotoDress dress={dress} offer={dresses.value} />
        </Glass>
      )}
      {photoSays.value && (
        <Glass variant="hud" layout="max-w-60 px-2.5 py-1.5 text-tiny text-ink-dim">
          {typeof photoSays.value === "object" ? <PhotoWait key={photoSays.value.photo} buildMs={photoSays.value.buildMs} /> : said(photoSays.value, words.value)}
        </Glass>
      )}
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
    <SideList title={words.value.bodies} layout="min-h-24">
      <BodyRows rows={treeOf(bodies.value)} layout="column" />
    </SideList>
  );
}

/** What moves, under the bodies it moves; in a narrow frame it is at the foot of the part (`Panel`). */
function FloatingMovements() {
  if (!wide.value || view.value !== "model" || movements.all.value.length === 0) return null;
  return (
    <SideList title={words.value.movement} layout="min-h-20">
      <MovementList movements={movements} />
    </SideList>
  );
}

/** A named list down the side of the part, which scrolls in itself where the side is too short for it. */
function SideList({ title, layout, children }: { title: string; layout: string; children: ComponentChildren }) {
  return (
    <Glass variant="hud" layout={`pointer-events-auto flex w-44 flex-col py-1.5 px-1 ${layout}`}>
      <h3 class="m-0 px-1.5 pb-0.5 text-[10px] font-medium uppercase tracking-[0.06em] text-ink-dim">{title}</h3>
      <div class="min-h-0 overflow-y-auto">{children}</div>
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
        label={words.value.draw}
        pressed={drawing.value}
        onClick={() => takePencil(!pencil.value)}
        {...tip({
          title: words.value.draw,
          text: words.value.drawText,
          key: "Shift",
        })}
      />
    </Glass>
  );
}

/** What a press on the part does now, in as many words as the line has room for. */
function howToMark(): string {
  const { dragToDraw, tapToPin, dragOrClick, clickOrPencil, clickToPin } = words.value;
  if (!wide.value) return drawing.value ? dragToDraw : tapToPin;
  if (drawing.value) return dragOrClick;
  return heard.value ? clickOrPencil : clickToPin;
}

/** What is marked for the assistant, on the status line under the part rather than over it. */
function Marks() {
  if (!partShown.value || view.value === "photo") return null;
  const count = markCount.value;
  if (count === 0) {
    if (filled.value) return null;
    return <span class="truncate text-ink-dim">{howToMark()}</span>;
  }
  const what = wide.value ? words.value.spotsMarked(count) : words.value.marked(count);
  return (
    <span class="flex min-w-0 items-center gap-1.5">
      <span class="size-1.5 shrink-0 rounded-full bg-accent" />
      <span class="truncate text-ink">
        {what}
        {(wide.value || !heard.value) && <span class="text-ink-dim">{heard.value ? words.value.forAssistant : words.value.marksNotPassed}</span>}
      </span>
      <button
        type="button"
        class="shrink-0 rounded px-1 text-ink-dim underline decoration-line underline-offset-2 hover:text-ink cursor-pointer"
        onClick={clearMarks}
        {...tip({ title: words.value.clearMarks, key: "Esc" })}
      >
        {words.value.clear}
      </button>
    </span>
  );
}

function Panel() {
  // Bodies float over the part where there is room (`OnView`); here only in a narrow card.
  const many = bodies.value.length > 1 && !wide.value;
  // On the bed every printed piece shows, and nothing moves.
  // A small card shows the photo; what it is taken in is picked where the card expands to.
  const dressing = view.value === "photo" && !wide.value && !small.value ? dresses.value : undefined;
  const moving = view.value === "model" && !wide.value && movements.all.value.length > 0;
  if (!partShown.value || printing.value || (!many && !moving && !dressing)) return null;
  const rows = treeOf(bodies.value);
  if (filled.value) {
    // Each floats by itself, in the row `#floor` lays them in: the slider on a line of its own.
    return (
      <>
        {dressing && (
          <Glass variant="hud" layout="pointer-events-auto order-1 flex max-w-full flex-col gap-1 p-1 text-ink-dim text-tiny">
            <PhotoDress dress={dress} offer={dressing} />
          </Glass>
        )}
        {many && (
          <Glass variant="hud" layout="pointer-events-auto order-1 ml-auto">
            <FoldedBodies rows={rows} />
          </Glass>
        )}
        {moving && (
          <div class="order-3 flex w-full justify-center">
            <div class="pointer-events-auto w-[26rem] max-w-full">
              <Glass variant="controls" layout="px-2">
                <MovementRows movements={movements} />
              </Glass>
            </div>
          </div>
        )}
      </>
    );
  }
  return (
    <div class="flex flex-col gap-1 border-t border-line bg-panel px-2 py-1.5">
      {dressing && (
        <div class="flex flex-col gap-1 text-ink-dim text-tiny">
          <PhotoDress dress={dress} offer={dressing} />
        </div>
      )}
      {many && rows.length > MOST_CHIPS && <FoldedBodies rows={rows} />}
      {many && rows.length <= MOST_CHIPS && (
        // Its own scroll, where the page has a height to keep to: an unfolded group can hold any number of bodies.
        <div class="overflow-y-auto group-data-[fill=true]/root:max-h-[30vh]">
          <BodyRows rows={rows} layout="strip" />
        </div>
      )}
      {moving && <MovementRows movements={movements} />}
    </div>
  );
}

/** The most names shown under the part at once; past it they are behind their number, and the part keeps its room. */
const MOST_CHIPS = 8;

function FoldedBodies({ rows }: { rows: TreeRow<ShownBody>[] }) {
  const open = useSignal(false);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, (event) => {
    if (!open.value) return;
    event.stopPropagation();
    open.value = false;
  });
  const all = bodies.value.length;
  const shown = all - hidden.value.size;
  return (
    <div ref={host} class="relative">
      <button type="button" aria-expanded={open.value} class={`${CHIP} ${CHIP_COLOURS.shown} ${filled.value ? "h-7" : "h-8"}`} onClick={() => (open.value = !open.value)}>
        <Icon name="eye" class="size-3.5 shrink-0" />
        <span>{shown < all ? words.value.someBodies(shown, all) : words.value.allBodies(all)}</span>
        <Icon name="chevron" class="size-3.5 shrink-0 text-ink-dim" />
      </button>
      {open.value && (
        <Popup from={host} side="up" layout="w-(--anchor-width) [--most:50vh] p-1.5">
          <BodyRows rows={rows} layout="strip" />
        </Popup>
      )}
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
          aria-label={open.value ? words.value.fold(group.name) : words.value.unfold(group.name)}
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
