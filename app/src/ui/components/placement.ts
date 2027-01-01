/**
 * Where a panel that opens over the page goes: beside what opened it, and
 * always whole inside the window.
 *
 * It opens on the side asked for, on the other where it fits only there, and
 * where it fits on neither on the side with more room, which it then scrolls
 * in. Across, it lines up with what opened it and slides in from the edge.
 */

export type Side = "down" | "up";
export type Align = "start" | "center" | "end";

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface Placement {
  left: number;
  top: number;
  /** The height there is on that side; a taller panel scrolls in it. */
  room: number;
}

/** Kept between a panel and the window's edge. */
export const MARGIN = 8;

export function placed(
  size: { width: number; height: number },
  anchor: Box,
  seen: Box,
  { side, align, gap }: { side: Side; align: Align; gap: number },
): Placement {
  const top = seen.top + MARGIN;
  const bottom = seen.top + seen.height - MARGIN;
  // What opened it may be scrolled out of the window; the panel stays at the edge it left by.
  const inside = (y: number) => Math.max(top, Math.min(y, bottom));
  const below = inside(anchor.top + anchor.height + gap);
  const above = inside(anchor.top - gap);
  const room = { down: bottom - below, up: above - top };

  const other: Side = side === "down" ? "up" : "down";
  const roomier: Side = room[other] > room[side] ? other : side;
  const opens = size.height <= room[side] ? side : size.height <= room[other] ? other : roomier;
  const height = Math.min(size.height, room[opens]);

  const spare = anchor.width - size.width;
  const lined = anchor.left + (align === "start" ? 0 : align === "end" ? spare : spare / 2);
  const furthest = seen.left + seen.width - MARGIN - size.width;
  return {
    left: Math.max(seen.left + MARGIN, Math.min(lined, furthest)),
    top: opens === "down" ? below : above - height,
    room: room[opens],
  };
}
