/**
 * Whatever opens over the page: a menu, a panel under its button, a tooltip.
 *
 * It is drawn in the browser's top layer, where no scrolling or blurred parent
 * can trim it, and placed from a measurement of what opened it and of the
 * window (`placement.ts`). So the caller says what it hangs from and how wide
 * it is, never where it goes. It stays a child of what opened it, which is how
 * `useDismiss` knows a press inside it.
 */

import type { ComponentChildren, RefObject } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { MARGIN, placed, type Align, type Box, type Side } from "./placement";

const SURFACE = {
  /** A panel of choices, floating clear of everything. */
  menu: "rounded-xl border border-line bg-glass/95 backdrop-blur-lg shadow-[0_18px_44px_rgb(0_0_0/0.55)]",
  /** A tooltip: the same glass, a lighter shadow, never interactive. */
  tip: "rounded-lg border border-line bg-glass/95 backdrop-blur-lg shadow-[0_10px_28px_rgb(0_0_0/0.5)] pointer-events-none",
};

/** `--most` is a limit of the caller's own; `--room` is what the window has. The z-index is for a WebKit with no top layer. */
const PLACE = "fixed right-auto bottom-auto z-50 overflow-auto max-h-[min(var(--most,100vh),var(--room,100vh))]";

export interface PopupProps {
  /** What it hangs from: an element, or the point that was pressed. */
  from: RefObject<HTMLElement> | HTMLElement | { x: number; y: number };
  variant?: keyof typeof SURFACE;
  /** The side it opens on where there is room for it. */
  side?: Side;
  align?: Align;
  /** Its width and what is inside, never its place. `--anchor-width` is the width of what it hangs from. */
  layout?: string;
  /** Scrolled to as it opens. */
  reveals?: RefObject<HTMLElement>;
  role?: "menu";
  label?: string;
  children?: ComponentChildren;
}

const GAP = { menu: 6, tip: 8 };

export function Popup({ from, variant = "menu", side = "down", align = "start", layout = "", reveals, role, label, children }: PopupProps) {
  const popup = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const panel = popup.current!;
    const anchor = from instanceof Element ? from : "current" in from ? from.current! : from;
    const pressed = !(anchor instanceof Element);
    const place = () => {
      const at = pressed ? new DOMRect(anchor.x, anchor.y, 0, 0) : anchor.getBoundingClientRect();
      // What opened it is gone from the page or hidden: it stays where it was.
      if (!pressed && !at.width && !at.height) return;
      const seen = windowSeen();
      const scrolled = panel.scrollTop;
      panel.style.setProperty("--anchor-width", `${at.width}px`);
      panel.style.maxWidth = "";
      panel.style.removeProperty("--room");
      const widest = seen.width - 2 * MARGIN;
      if (panel.offsetWidth > widest) panel.style.maxWidth = `${widest}px`;
      const size = { width: panel.offsetWidth, height: panel.offsetHeight };
      const { left, top, room } = placed(size, at, seen, { side, align, gap: pressed ? 0 : GAP[variant] });
      panel.style.setProperty("--room", `${room}px`);
      panel.style.left = `${Math.round(left)}px`;
      panel.style.top = `${Math.round(top)}px`;
      panel.scrollTop = scrolled;
    };
    const scroll = (event: Event) => {
      if (!panel.contains(event.target as Node)) place();
    };

    panel.showPopover?.();
    place();
    reveals?.current?.scrollIntoView({ block: "nearest" });

    const sizes = new ResizeObserver(place);
    sizes.observe(panel);
    if (!pressed) sizes.observe(anchor);
    window.addEventListener("resize", place);
    window.visualViewport?.addEventListener("resize", place);
    document.addEventListener("scroll", scroll, true);
    return () => {
      sizes.disconnect();
      window.removeEventListener("resize", place);
      window.visualViewport?.removeEventListener("resize", place);
      document.removeEventListener("scroll", scroll, true);
    };
  }, [from, side, align, variant]);

  return (
    <div ref={popup} popover="manual" role={role} aria-label={label} class={`${SURFACE[variant]} ${PLACE} ${layout}`}>
      {children}
    </div>
  );
}

/** The part of the page in view: less than the window while a phone's keyboard is up. A zoomed page is the person's to move. */
function windowSeen(): Box {
  const { clientWidth: width, clientHeight: height } = document.documentElement;
  const visual = window.visualViewport;
  if (!visual || visual.scale !== 1) return { left: 0, top: 0, width, height };
  return { left: 0, top: visual.offsetTop, width, height: Math.min(height, visual.height) };
}
