/**
 * Keep every touch that starts on `element` from reaching whatever scrolls
 * around the page. `touch-action: none` is only advice to a native scroll view
 * that holds the page; a cancelled touch is not. Pointer events still arrive.
 */
export function holdTouches(element: HTMLElement, only: (target: EventTarget | null) => boolean = () => true) {
  const cancel = (event: Event) => {
    if (only(event.target)) event.preventDefault();
  };
  for (const kind of ["touchstart", "touchmove"]) element.addEventListener(kind, cancel, { passive: false });
  return () => {
    for (const kind of ["touchstart", "touchmove"]) element.removeEventListener(kind, cancel);
  };
}

/** Whether something between `target` and the page scrolls the way the content is dragged. */
export function scrollsInside(target: Element | null, dx: number, dy: number): boolean {
  const down = Math.abs(dy) >= Math.abs(dx);
  const by = down ? dy : dx;
  for (let element = target; element && element !== document.body; element = element.parentElement) {
    const style = getComputedStyle(element);
    if (!/auto|scroll/.test(down ? style.overflowY : style.overflowX)) continue;
    const at = down ? element.scrollTop : element.scrollLeft;
    const most = down ? element.scrollHeight - element.clientHeight : element.scrollWidth - element.clientWidth;
    // A finger moving down shows what is above.
    if (by > 0 ? at > 0 : at < most - 1) return true;
  }
  return false;
}

/**
 * Keep one finger from dragging the page itself, while what scrolls inside it
 * still does. iOS lets the page be dragged up under its keyboard with nothing
 * there to see, whatever `overflow` says. `free` lets a touch through: a page
 * zoomed with two fingers has to be moved with one.
 */
export function holdPage(free: () => boolean): () => void {
  let from: { x: number; y: number } | undefined;
  let held = false;
  const start = (event: TouchEvent) => {
    from = event.touches.length === 1 ? { x: event.touches[0].clientX, y: event.touches[0].clientY } : undefined;
    held = false;
  };
  const move = (event: TouchEvent) => {
    if (event.touches.length > 1) return;
    if (from) {
      const dx = event.touches[0].clientX - from.x;
      const dy = event.touches[0].clientY - from.y;
      if (dx === 0 && dy === 0) return;
      // Decided by its first move: a browser scrolls the same thing for the whole of a touch.
      held = !free() && !scrollsInside(event.target as Element | null, dx, dy);
      from = undefined;
    }
    if (held && event.cancelable) event.preventDefault();
  };
  document.addEventListener("touchstart", start, { passive: true });
  document.addEventListener("touchmove", move, { passive: false });
  return () => {
    document.removeEventListener("touchstart", start);
    document.removeEventListener("touchmove", move);
  };
}
