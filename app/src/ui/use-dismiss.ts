/**
 * Close this when the pointer goes down outside it, or Escape is pressed.
 *
 * Capture phase, and containment: a press on another group's button must close
 * the open one before that button's own handler runs, and a press *inside* must
 * not close it at all — doing so removes the pressed element before the click,
 * which Safari then fires at an ancestor.
 */

import { useEffect } from "preact/hooks";
import type { RefObject } from "preact";

export function useDismiss(inside: RefObject<HTMLElement>, close: (event: Event) => void) {
  useEffect(() => {
    const down = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (target && !inside.current?.contains(target)) close(event);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") close(event);
    };
    document.addEventListener("pointerdown", down, true);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", down, true);
      document.removeEventListener("keydown", escape);
    };
  }, []);
}
