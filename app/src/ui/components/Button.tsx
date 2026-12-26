/**
 * The button the dialogs and forms are built from. Shape and colour stay in
 * separate strings — app/CLAUDE.md, "A variant cannot be the base plus a different colour".
 */

import type { JSX } from "preact";
import { forwardRef } from "preact/compat";

type Variant = "default" | "primary" | "quiet" | "danger";

/** Taller in a window as narrow as a phone, where a finger presses it. */
const SHAPE =
  "px-3 py-1.5 border rounded-md cursor-pointer hover:border-accent max-md:px-4 max-md:py-2.5 " +
  "disabled:opacity-45 disabled:cursor-default";

const COLOURS: Record<Variant, string> = {
  default: "bg-panel-2 text-ink border-line",
  primary: "bg-accent-deep text-ink border-accent-edge",
  /** For a button that must not compete with what it sits beside. */
  quiet: "bg-panel-2 text-ink-dim border-line",
  /** Removal. The only red button in the app. */
  danger: "bg-panel-2 text-bad border-line",
};

export interface ButtonProps extends Omit<JSX.IntrinsicElements["button"], "class" | "ref"> {
  variant?: Variant;
  /** Layout only — where this one sits. A colour here would land in the hazard
   *  above, since which of two backgrounds wins is not decided here. */
  layout?: string;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(({ variant = "default", layout, ...rest }, ref) => (
  <button ref={ref} type="button" class={`${SHAPE} ${COLOURS[variant]} ${layout ?? ""}`} {...rest} />
));
Button.displayName = "Button";
