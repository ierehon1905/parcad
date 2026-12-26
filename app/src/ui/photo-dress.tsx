/**
 * Where a photographed part stands and what it is made of: the same choices in
 * the window and in the chat viewer.
 */

import type { Signal } from "@preact/signals";

import { words } from "../words";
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

/** A scene or a material of a newer server's, by its own name. */
const spelled = (name: string) => name[0]!.toUpperCase() + name.slice(1).replace(/_/g, " ");

function sceneOf(name: string) {
  const [title, text] = (words.value.scenes as Record<string, [string, string] | undefined>)[name] ?? [spelled(name), ""];
  return { value: name, label: title, tip: { title, text } };
}

const materialOf = (name: string) => (words.value.materials as Record<string, string | undefined>)[name] ?? spelled(name);

export function PhotoDress({ dress, offer }: { dress: DressSignals; offer: DressOffer }) {
  const printedInLines = !dress.material.value || offer.printed_in_lines.includes(dress.material.value);
  return (
    <>
      <Segments
        fill
        value={dress.scene.value}
        options={offer.scenes.map(sceneOf)}
        onPick={(name) => (dress.scene.value = name)}
      />
      <div class={ROW}>
        <label for="photo-material">{words.value.material}</label>
        <select
          id="photo-material"
          class="flex-1 min-w-0"
          disabled={dress.scene.value === "clay"}
          value={dress.material.value}
          onChange={(e) => (dress.material.value = e.currentTarget.value)}
        >
          <option value="">{words.value.asInScript}</option>
          {offer.materials.map((name) => (
            <option key={name} value={name}>
              {materialOf(name)}
            </option>
          ))}
        </select>
        {printedInLines && (
          <Toggle
            size="segment"
            pressed={dress.layerLines.value}
            onClick={() => (dress.layerLines.value = !dress.layerLines.value)}
            {...tip({ title: words.value.layerLines, text: words.value.layerLinesText })}
          >
            {words.value.layers}
          </Toggle>
        )}
      </div>
    </>
  );
}
