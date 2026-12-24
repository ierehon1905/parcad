/**
 * The photo over the view, and the few choices that are about it: where the
 * part stands, what it is made of, and a copy to keep.
 */

import { useEffect, useRef } from "preact/hooks";

import type { Processor } from "../backend";
import * as photo from "../photo-view";
import * as S from "../state";
import { Glass } from "./components/Glass";
import { Segments } from "./components/Segments";
import { Toggle } from "./components/Toggle";
import { Icon } from "./icons";
import { tip } from "./tooltip";
import { ROW } from "./view-tools-panel";

const CANVAS_ID = "photo";

const SCENES: Record<string, { label: string; text: string }> = {
  studio: { label: "Studio", text: "A white sweep under soft boxes." },
  window: { label: "Window", text: "Daylight from one side: ribs and layers stand out." },
  clay: { label: "Clay", text: "Every body in one grey, to judge the form alone." },
  dark: { label: "Dark", text: "Rim light on black." },
  outdoor: { label: "Outdoor", text: "Low sun and an open sky." },
};

const PROCESSORS: Record<Processor, { label: string; text: string }> = {
  gpu: { label: "GPU", text: "Traced on the graphics card, live as you turn the part." },
  cpu: { label: "CPU", text: "Traced on the processor: one photo, a second or more after the part comes to rest." },
};

const words = (name: string) => {
  const spaced = name.replace(/_/g, " ").replace(/\b(pla|petg|tpu)\b/g, (plastic) => plastic.toUpperCase());
  return spaced[0].toUpperCase() + spaced.slice(1);
};

/** Under the panels and over the model, whose canvas still takes the pointer. */
export function PhotoCanvas() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const viewport = S.viewportRef.current;
    if (!viewport || !canvas.current) return;
    viewport.setPicking(false);
    const stop = photo.follow(viewport, canvas.current);
    return () => {
      stop();
      viewport.setPicking(true);
    };
  }, []);
  return <canvas id={CANVAS_ID} ref={canvas} class="absolute inset-0 size-full pointer-events-none opacity-0" />;
}

export function PhotoTools() {
  const offer = photo.offer.value;
  if (!offer) return null;
  const ready = photo.settled.value;
  const printedInLines = !photo.material.value || offer.printed_in_lines.includes(photo.material.value);
  return (
    <Glass variant="hud" layout="flex flex-col gap-1 p-1 text-ink-dim text-tiny">
      <Segments
        fill
        value={photo.scene.value}
        options={offer.scenes.map((name) => ({ value: name, label: SCENES[name]?.label ?? words(name), tip: { title: SCENES[name]?.label ?? name, text: SCENES[name]?.text ?? "" } }))}
        onPick={(name) => (photo.scene.value = name)}
      />
      <div class={ROW}>
        <label for="photo-material">Material</label>
        <select
          id="photo-material"
          class="flex-1 min-w-0"
          disabled={photo.scene.value === "clay"}
          value={photo.material.value}
          onChange={(e) => (photo.material.value = e.currentTarget.value)}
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
            pressed={photo.layerLines.value}
            onClick={() => (photo.layerLines.value = !photo.layerLines.value)}
            {...tip({ title: "Layer lines", text: "As it comes off the printer: 0.2 mm layers, along the way each body stands on the bed." })}
          >
            Layers
          </Toggle>
        )}
      </div>
      <div class="flex items-center justify-between gap-2 h-[30px]">
        {offer.processors.length > 1 && (
          <Segments
            value={photo.tracedOn()}
            options={offer.processors.map((on) => ({ value: on, label: PROCESSORS[on].label, tip: { title: PROCESSORS[on].label, text: PROCESSORS[on].text } }))}
            onPick={(on) => void photo.traceOn(on as Processor)}
          />
        )}
        <button
          type="button"
          class="flex items-center gap-1.5 min-h-6 px-2 rounded text-ink cursor-pointer hover:text-accent disabled:opacity-45 disabled:cursor-default"
          disabled={!ready}
          onClick={() => void photo.keep(document.getElementById(CANVAS_ID) as HTMLCanvasElement)}
          {...tip({ title: "Save the photo", text: "A PNG of exactly this view, once it has stopped changing." })}
        >
          <Icon name="save" class="size-3.5 shrink-0" />
          <span>Save PNG</span>
        </button>
      </div>
      {(photo.failed.value ?? photo.staged.value?.fell_back) && (
        <p class="m-0 px-1.5 pb-1 max-w-[260px] text-bad">{photo.failed.value ?? `On the CPU: ${photo.staged.value?.fell_back}`}</p>
      )}
    </Glass>
  );
}
