/**
 * The blurred surface everything that rests on the viewport is drawn on,
 * translucent enough to read the part through. What opens over the page is a
 * `Popup`, which has a surface of its own.
 */

import type { ComponentChildren } from "preact";
import { forwardRef } from "preact/compat";

type Variant = "hud" | "controls" | "target";

const SURFACE: Record<Variant, string> = {
  /** A chip resting on the viewport: measurements, tools, the report. */
  hud: "rounded-lg border border-white/10 bg-glass/65 backdrop-blur-xl backdrop-saturate-150 [--color-ink-dim:var(--color-ink-on-glass)]",
  /** The same under controls with surfaces of their own, each a lighter pane of it: the panel's near-black is a hole in glass. */
  controls:
    "rounded-lg border border-white/10 bg-glass/65 backdrop-blur-xl backdrop-saturate-150 [--color-ink-dim:var(--color-ink-on-glass)] [--color-panel-2:var(--color-pane-on-glass)] [--color-line:var(--color-line-on-glass)]",
  /** The same, marked as the thing the cursor is pointing at. */
  target: "rounded-lg border border-gold-edge bg-glass/65 backdrop-blur-xl backdrop-saturate-150 [--color-ink-dim:var(--color-ink-on-glass)]",
};

export interface GlassProps {
  variant: Variant;
  /** Where it sits and how big it is. Not what colour it is. */
  layout?: string;
  children?: ComponentChildren;
  id?: string;
}

// Preact never hands `ref` to a function component as a prop: without
// forwardRef it binds to the component instance, not the div.
export const Glass = forwardRef<HTMLDivElement, GlassProps>(({ variant, layout, children, ...rest }, ref) => (
  <div ref={ref} class={`${SURFACE[variant]} ${layout ?? ""}`} {...rest}>
    {children}
  </div>
));
Glass.displayName = "Glass";
