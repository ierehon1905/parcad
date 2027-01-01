/**
 * What is under the pointer, and the selector that would name it in a script.
 *
 * The suggested selector is the useful half. A viewport `edge@7` is valid for
 * exactly one evaluation and is never a durable script reference; a directional
 * conjunction is re-resolved after every edit, which is what lets a fillet
 * survive a change that renumbers the topology. So the panel offers the second
 * and copies the second, and says plainly when no conjunction picks the entity
 * out — refusing beats handing over an ambiguous one.
 */

import { computed } from "@preact/signals";

import { directionLabel, suggestEdgeSelector } from "../edge-selector";
import { fmt, treatmentForEdge } from "../engine";
import { suggestVertexSelector } from "../entities";
import { suggestFaceSelector } from "../face-selector";
import * as S from "../state";
import { Glass } from "./components/Glass";
import { Icon } from "./icons";
import { tip } from "./tooltip";

/**
 * Hover wins over selection, and which of the two it is gets said out loud.
 *
 * A click pins the entity and the panel then stays after the pointer leaves;
 * without the label a pinned panel is indistinguishable from a hover that has
 * not caught up yet.
 */
const shown = computed(() => {
  const vertex = S.hoveredVertex.value ?? S.selectedVertex.value;
  if (vertex) return { kind: "vertex" as const, vertex, hovering: !!S.hoveredVertex.value };
  const edge = S.hoveredEdge.value ?? S.selectedEdge.value;
  if (edge) return { kind: "edge" as const, edge, hovering: !!S.hoveredEdge.value };
  const face = S.hoveredFace.value ?? S.selectedFace.value;
  if (face) return { kind: "face" as const, face, hovering: !!S.hoveredFace.value };
  return undefined;
});

export function EntityInspector() {
  const target = shown.value;
  if (!target) return null;

  if (target.kind === "face") return <FacePanel face={target.face} hovering={target.hovering} />;

  const vertex = target.kind === "vertex" ? target.vertex : undefined;
  const edge = target.kind === "edge" ? target.edge : undefined;

  const selector = vertex
    ? suggestVertexSelector(vertex, S.visibleVertices.value)
    : suggestEdgeSelector(edge!, S.visibleEdges.value);
  const treatment = edge && treatmentForEdge(edge);
  const call = vertex ? ".vertices" : ".edges";

  return (
    <Glass
      variant="hud"
      id="edge-inspector"
      layout="min-w-[184px] px-2.5 py-2 text-ink-dim font-mono text-tiny"
    >
      <div class="flex items-center gap-1.5">
        <Icon name={vertex ? "vertices" : "edges"} class="size-4 shrink-0 text-ink-dim" />
        <span class="font-sans text-[10px] leading-[1.3] tracking-[0.08em] uppercase text-ink-dim">
          {target.kind} inspector{target.hovering ? "" : " · selected"}
        </span>
      </div>

      <div class="mt-1 text-ink">{vertex ? vertex.id : edge!.id}</div>
      <div>
        {vertex
          ? `(${vertex.point.map(fmt).join(", ")}) mm · ${vertex.degree} incident edge${vertex.degree === 1 ? "" : "s"}`
          : `${fmt(edge!.length_mm)} mm${edge!.direction ? ` · ${directionLabel(edge!.direction)}` : ""}`}
      </div>

      {treatment && (
        <div id="edge-origin" class="mt-[5px] text-gold">
          from .{treatment.source?.method ?? treatment.kind}(…) · click to lock code
        </div>
      )}

      <div class="mt-[5px] text-accent">
        {selector
          ? `${vertex ? "vertices" : "selector"}: ${selector}`
          : `no unique directional ${vertex ? "vertex " : ""}selector`}
      </div>

      <button
        type="button"
        disabled={!selector}
        class="flex items-center gap-1.5 mt-[7px] px-1.5 py-0.5 bg-panel-2 text-ink
               border border-line rounded cursor-pointer hover:border-accent
               disabled:cursor-default disabled:text-ink-dim disabled:opacity-65
               disabled:hover:border-line"
        {...tip({
          title: `Copy ${target.kind === "vertex" ? "a vertex" : "an edge"} selector`,
          code: selector ? `${call}("${selector}")` : undefined,
          text: selector
            ? `A selector is re-resolved on every evaluation, so it survives an edit that renumbers the topology. The viewport's own ${vertex ? "vertex" : "edge@…"} ID never does.`
            : vertex
              ? "No directional condition identifies this corner on its own. Change the model, or reach for a different corner."
              : "No directional conjunction picks this edge out on its own. Add a stronger condition, or select a group and let the treatment take all of them.",
        })}
        onClick={() => void copySelector(selector)}
      >
        <Icon name="copy" class="size-3.5 shrink-0" />
        <span>copy {vertex ? "vertex " : ""}selector</span>
      </button>
    </Glass>
  );
}

/** A cardinal direction as the grammar spells it, or the vector when it is not one. */
function axisOf(direction: [number, number, number] | undefined): string | undefined {
  if (!direction) return undefined;
  const names = ["x", "y", "z"];
  for (let i = 0; i < 3; i++) {
    const others = direction.filter((_, j) => j !== i).every((v) => Math.abs(v) < 1e-6);
    // Named only when it *is* a cardinal axis. A face 2° off +Z called "+z"
    // would read as an invitation to write a selector that does not select it.
    if (others && Math.abs(Math.abs(direction[i]) - 1) < 1e-6) {
      return `${direction[i] > 0 ? "+" : "-"}${names[i]}`;
    }
  }
  return direction.map((v) => v.toFixed(2)).join(", ");
}

/**
 * What the pointer is on, or pinned to, when it is on a face.
 *
 * Says what the face *is* — measured off the B-rep by the kernel, not inferred
 * from the triangles on screen — and offers the shortest unique `.faces({ ... })`
 * selector when one exists. The face number itself is ephemeral in the same way
 * an `edge@…` ID is, so only the descriptive query is offered to copy.
 */
function FacePanel({
  face,
  hovering,
}: {
  face: { face: number; triangles: number };
  hovering: boolean;
}) {
  const total = S.snapshot.value?.faces;
  const allFaces = S.lastFaces.value ?? [];
  const described = allFaces[face.face];
  const axis = axisOf(described?.surface.direction);
  const selector = described ? suggestFaceSelector(described, allFaces) : undefined;
  return (
    <Glass variant="hud" layout="min-w-[184px] px-2.5 py-2 text-ink-dim font-mono text-tiny">
      <div class="flex items-center gap-1.5">
        <Icon name="tag" class="size-4 shrink-0 text-ink-dim" />
        <span class="font-sans text-[10px] leading-[1.3] tracking-[0.08em] uppercase text-ink-dim">
          face inspector{hovering ? "" : " · selected"}
        </span>
      </div>
      <div class="mt-1 text-ink">
        face {face.face + 1}
        {total ? ` of ${total}` : ""}
        {described ? ` · ${described.surface.kind}` : ""}
      </div>
      {described && (
        <div>
          {described.area_mm2.toFixed(1)} mm²
          {axis ? ` · ${axis}` : ""}
          {described.surface.radius !== undefined ? ` · r ${described.surface.radius} mm` : ""}
        </div>
      )}
      {described && (
        <div>
          at {described.centroid.map((v) => v.toFixed(1)).join(", ")}
          {" · "}
          {described.adjacent.length} neighbour{described.adjacent.length === 1 ? "" : "s"}
        </div>
      )}
      <div>{face.triangles.toLocaleString()} triangles</div>
      <div class="mt-[5px] text-accent">
        {selector ? `faces: ${selector}` : "no unique face selector"}
      </div>
      <button
        type="button"
        disabled={!selector}
        class="flex items-center gap-1.5 mt-[7px] px-1.5 py-0.5 bg-panel-2 text-ink
               border border-line rounded cursor-pointer hover:border-accent
               disabled:cursor-default disabled:text-ink-dim disabled:opacity-65
               disabled:hover:border-line"
        {...tip({
          title: "Copy a face selector",
          code: selector ? `.faces(${selector})` : undefined,
          text: selector
            ? "A face selector is re-resolved on every evaluation for .frame(), .edges(), or shell({ open }). The viewport's face number never survives a topology edit."
            : "No single face query picks this face out on its own. Tag its feature with .tag() and scope with `on`, or narrow with `band` / `nearest`.",
        })}
        onClick={() => void copySelector(selector)}
      >
        <Icon name="copy" class="size-3.5 shrink-0" />
        <span>copy face selector</span>
      </button>
    </Glass>
  );
}

async function copySelector(selector: string | undefined) {
  if (!selector || !navigator.clipboard) return;
  try {
    await navigator.clipboard.writeText(selector);
    S.setStatus(`copied ${selector}`);
  } catch {
    S.setStatus("could not copy selector", "failed");
  }
}
