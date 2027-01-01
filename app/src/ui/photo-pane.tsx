/**
 * The photo over the view, and the few choices that are about it: where the
 * part stands, what it is made of, and a copy to keep.
 */

import { useEffect, useRef } from "preact/hooks";

import type { Processor } from "../backend";
import * as here from "../photo-here";
import * as photo from "../photo-view";
import * as S from "../state";
import { Glass } from "./components/Glass";
import { Segments } from "./components/Segments";
import { Icon } from "./icons";
import { PhotoDress } from "./photo-dress";
import { PhotoWait } from "./timed-wait";
import { tip } from "./tooltip";

const CANVAS_ID = "photo";

const PROCESSORS: Record<Processor, { label: string; text: string }> = {
  gpu: { label: "GPU", text: "Traced on the graphics card, live as you turn the part." },
  cpu: { label: "CPU", text: "Traced on the processor: one photo, a second or more after the part comes to rest." },
};

/** Under the panels and over the model, whose canvas still takes the pointer. */
export function PhotoCanvas() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const viewport = S.viewportRef.current;
    if (!viewport || !canvas.current) return;
    viewport.setPicking(false);
    const stop = here.tracedHere.peek() ? here.followHere(viewport, canvas.current) : photo.follow(viewport, canvas.current);
    return () => {
      stop();
      viewport.setPicking(true);
    };
  }, []);
  return <canvas id={CANVAS_ID} ref={canvas} class="absolute inset-0 size-full pointer-events-none opacity-0" />;
}

export function PhotoTools() {
  const mine = here.tracedHere.value;
  const offer = photo.offer.value;
  const dresses = mine ? here.offers.value : offer;
  if (!offer) return null;
  const ready = photo.settled.value;
  const wrong = photo.failed.value ?? (photo.staged.value?.fell_back && `On the CPU: ${photo.staged.value.fell_back}`);
  if (!dresses) {
    return (
      <Glass variant="hud" layout={`max-w-[260px] px-2.5 py-1.5 text-tiny ${wrong ? "text-bad" : "text-ink-dim"}`}>
        {wrong ?? <PhotoWait key={here.photosAsked.value} buildMs={S.longestBuildMs.value} />}
      </Glass>
    );
  }
  const picture = () => (mine ? here.pictureHere() : new Promise<Blob | null>((done) => (document.getElementById(CANVAS_ID) as HTMLCanvasElement).toBlob(done, "image/png")));
  return (
    <Glass variant="hud" layout="flex flex-col gap-1 p-1 text-ink-dim text-tiny">
      <PhotoDress dress={photo} offer={dresses} />
      <div class="flex items-center justify-between gap-2 h-[30px]">
        {!mine && offer.processors.length > 1 && (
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
          onClick={() => void photo.keep(picture)}
          {...tip({ title: "Save the photo", text: "A PNG of exactly this view, once it has stopped changing." })}
        >
          <Icon name="save" class="size-3.5 shrink-0" />
          <span>Save PNG</span>
        </button>
      </div>
      {wrong && <p class="m-0 px-1.5 pb-1 max-w-[260px] text-bad">{wrong}</p>}
      {mine && here.preparing.value && !wrong && (
        <div class="px-1.5 pb-1">
          <PhotoWait key={here.photosAsked.value} buildMs={S.longestBuildMs.value} />
        </div>
      )}
    </Glass>
  );
}
