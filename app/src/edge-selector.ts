/** An edge's direction, and the shortest selector that names it, for the inspector. */

import { shortestUniqueSelector } from "./shortest-selector";
import type { EdgeCurve } from "./state";

export function directionLabel(direction: [number, number, number]): string {
  const components = direction.map(Math.abs);
  const index = components.indexOf(Math.max(...components));
  return `|${["X", "Y", "Z"][index]}`;
}

/**
 * Derive the shortest `>X`, `<Y`, `|Z` conjunction that identifies this
 * currently visible edge.
 */
export function suggestEdgeSelector(edge: EdgeCurve, all: EdgeCurve[]): string | undefined {
  return shortestUniqueSelector(edge, all, (e) => e.center, 1e-4, {
    of: (e) => (e.direction ? alignedAxis(e.direction) : undefined),
    matches: (candidate, axis) =>
      candidate.direction !== null && Math.abs(candidate.direction[axis]) >= ALIGNED,
  });
}

/** How square to an axis a direction must be before it is called that axis. */
const ALIGNED = 0.999;

function alignedAxis(direction: [number, number, number]): string | undefined {
  const components = direction.map(Math.abs);
  const axis = components.indexOf(Math.max(...components));
  return components[axis] >= ALIGNED ? `|${["X", "Y", "Z"][axis]}` : undefined;
}
