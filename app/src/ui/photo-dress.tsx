/**
 * Where a photographed part stands and what it is made of: the same choices in
 * the window and in the chat viewer.
 */

import type { Signal } from "@preact/signals";

import { Segments } from "./components/Segments";
import { Toggle } from "./components/Toggle";
import { tip } from "./tooltip";
import { ROW } from "./view-tools-panel";

export interface DressSignals {
  scene: Signal<string>;
  /** Empty: each body in what its script gives it. */
  material: Signal<string>;
  layerLines: Signal<boolean>;
}

export interface DressOffer {
  scenes: string[];
  materials: string[];
  /** The materials a printer leaves its lines on. */
  printed_in_lines: string[];
}

const SCENES: Record<string, { label: string; text: string }> = {
  studio: { label: "Studio", text: "A white sweep under soft boxes." },
  window: { label: "Window", text: "Daylight from one side: ribs and layers stand out." },
  clay: { label: "Clay", text: "Every body in one grey, to judge the form alone." },
  dark: { label: "Dark", text: "Rim light on black." },
  outdoor: { label: "Outdoor", text: "Low sun and an open sky." },
};

const words = (name: string) => {
  const spaced = name.replace(/_/g, " ").replace(/\b(pla|petg|tpu)\b/g, (plastic) => plastic.toUpperCase());
  return spaced[0]!.toUpperCase() + spaced.slice(1);
};

export function PhotoDress({ dress, offer }: { dress: DressSignals; offer: DressOffer }) {
  const printedInLines = !dress.material.value || offer.printed_in_lines.includes(dress.material.value);
  return (
    <>
      <Segments
        fill
        value={dress.scene.value}
        options={offer.scenes.map((name) => ({ value: name, label: SCENES[name]?.label ?? words(name), tip: { title: SCENES[name]?.label ?? name, text: SCENES[name]?.text ?? "" } }))}
        onPick={(name) => (dress.scene.value = name)}
      />
      <div class={ROW}>
        <label for="photo-material">Material</label>
        <select
          id="photo-material"
          class="flex-1 min-w-0"
          disabled={dress.scene.value === "clay"}
          value={dress.material.value}
          onChange={(e) => (dress.material.value = e.currentTarget.value)}
        >
          <option value="">As in the script</option>
          {offer.materials.map((name) => (
            <option key={name} value={name}>
              {words(name)}
            </option>
          ))}
        </select>
        {printedInLines && (
          <Toggle
            size="segment"
            pressed={dress.layerLines.value}
            onClick={() => (dress.layerLines.value = !dress.layerLines.value)}
            {...tip({ title: "Layer lines", text: "As it comes off the printer: 0.2 mm layers, along the way each body stands on the bed." })}
          >
            Layers
          </Toggle>
        )}
      </div>
    </>
  );
}
