/**
 * The section switch and its slider on the viewport's glass, shared by the
 * window and the chat viewer so the two cannot drift apart. Why these controls
 * sit on the view at all is in view-tools.tsx.
 */

import { useComputed, useSignalEffect, type Signal } from "@preact/signals";
import type { ComponentChildren } from "preact";

import type { Bounds, Viewport } from "../viewport";
import { SEGMENT_TROUGH, Toggle } from "./components/Toggle";
import { Glass } from "./components/Glass";
import { Icon, type IconName } from "./icons";
import { tip } from "./tooltip";

/** A row: an icon that names the setting, then the setting; as tall as a row of segments, so every glass on the view is one height. */
export const ROW = "flex items-center gap-2 h-[30px] pl-1.5";

/** Where a section cuts: the window keeps these in its state, the chat viewer in its own. */
export interface SectionSignals {
  axis: Signal<"" | "x" | "y" | "z">;
  at: Signal<number>;
  keep: Signal<"below" | "above">;
}

/**
 * The section's controls on their glass, for whichever viewport `viewport` holds,
 * with `children` as further rows of the same kind.
 */
export function ViewToolsPanel({
  section,
  bounds: partBounds,
  viewport: viewportRef,
  children,
}: {
  section: SectionSignals;
  bounds: Signal<Bounds | undefined>;
  viewport: { current: Viewport | undefined };
  children?: ComponentChildren;
}) {
  // The plane is handed to three.js, which is not reactive: an effect is the
  // seam between the two, and it re-runs whenever any part of the cut changes.
  useSignalEffect(() => {
    const axis = section.axis.value;
    const bounds = partBounds.value;
    viewportRef.current?.setSection(
      axis === "" || !bounds ? undefined : { axis, atMm: section.at.value, keep: section.keep.value },
    );
  });

  // Both halves matter. Re-fitting is what makes one slider work for a 6 mm
  // part and a 600 mm one; keeping the position is what stops a section jumping
  // to the middle of the part on every keystroke, which is the difference
  // between a usable section and one you re-aim after every edit.
  const travel = useComputed(() => {
    const axis = section.axis.value;
    const bounds = partBounds.value;
    if (axis === "" || !bounds) return undefined;
    const min = bounds.min[axis];
    const max = bounds.max[axis];
    // A hundred steps across the part: fine enough to walk a plane through a
    // 2 mm wall, coarse enough that dragging it is not a slideshow.
    return { min, max, step: Math.max((max - min) / 100, 1e-4) };
  });

  useSignalEffect(() => {
    const range = travel.value;
    if (!range) return;
    const clamped = Math.min(Math.max(section.at.peek(), range.min), range.max);
    if (clamped !== section.at.peek()) section.at.value = clamped;
  });

  return (
    <Glass variant="hud" layout="flex flex-col gap-1 p-1 text-ink-dim text-tiny">
      <div
        class={ROW}
        {...tip({
          title: "Section",
          text: "Cut the part open on a plane, to see a wall or a pocket from inside. The same section an agent asks for by name through evaluate_part.",
        })}
      >
        <Icon name="section" class="size-4 shrink-0" />
        <span class="max-[30rem]:hidden">section</span>
        <Segments
          value={section.axis.value}
          options={[
            { value: "", label: "off", tip: { title: "No section", text: "The whole part." } },
            ...(["x", "y", "z"] as const).map((axis) => ({
              value: axis,
              label: axis.toUpperCase(),
              tip: { title: `Cut across ${axis.toUpperCase()}`, text: `Cut the part open on a plane square to the ${axis.toUpperCase()} axis, through its middle. Move the plane with the slider that appears.` },
            })),
          ]}
          onPick={(value) => {
            const axis = value as "" | "x" | "y" | "z";
            if (axis === section.axis.value) return;
            const bounds = partBounds.peek();
            if (axis !== "" && bounds) {
              // A fresh axis starts in the middle of the part, where a section
              // is most likely to cross something worth seeing — the same
              // default the kernel picks when an agent names an axis and no
              // position. Open it facing the camera: keeping the near half
              // instead puts the cut on the far side of the material, which
              // looks exactly like no section at all.
              section.at.value = (bounds.min[axis] + bounds.max[axis]) / 2;
              section.keep.value = viewportRef.current?.keepFacingCamera(axis) ?? "below";
            }
            section.axis.value = axis;
          }}
        />
      </div>

      {travel.value && (
        <div class={ROW}>
          {/* As long as the row above leaves it: the glass keeps its width, or it covers what stands beside it in a narrow card. */}
          <input
            type="range"
            min={travel.value.min}
            max={travel.value.max}
            step={travel.value.step}
            value={section.at.value}
            class="w-0 min-w-0 flex-1 p-0"
            onInput={(e) => (section.at.value = Number(e.currentTarget.value))}
          />
          {/* Holds its width as the slider moves, so the flip button beside it
              does not shuffle sideways while you drag. */}
          <span class="font-mono text-ink min-w-[7ch] text-right">
            {section.at.value.toFixed(1)} mm
          </span>
          <button
            type="button"
            class="flex p-1 rounded border border-line bg-panel-2 cursor-pointer hover:border-accent"
            {...tip({ title: "Flip the cut", text: "Keep the other half." })}
            onClick={() => (section.keep.value = section.keep.value === "below" ? "above" : "below")}
          >
            <Icon name="flip" class="size-3.5 shrink-0" />
          </button>
        </div>
      )}
      {children}
    </Glass>
  );
}

/** A closed set of choices, all of them visible at once. */
function Segments({
  value,
  options,
  onPick,
}: {
  value: string;
  options: { value: string; icon?: IconName; label: string; tip?: { title: string; text: string } }[];
  onPick: (value: string) => void;
}) {
  return (
    <div class={SEGMENT_TROUGH}>
      {options.map((option) => (
        <Toggle
          key={option.value}
          size="segment"
          pressed={option.value === value}
          onClick={() => onPick(option.value)}
          {...(option.tip ? tip(option.tip) : {})}
        >
          {option.icon && <Icon name={option.icon} class="size-3.5 shrink-0" />}
          <span>{option.label}</span>
        </Toggle>
      ))}
    </div>
  );
}
