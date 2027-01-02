import { useEffect, useRef, useState } from "react";
import { asset, type Clip as ClipData, type Media } from "../content";
import { PauseButton, cn } from "./frame";

/** A muted loop that loads when it is near the screen and plays only while it is on it, until someone pauses it. With reduced motion it waits for a press, on the browser's own controls. */
export function Clip({ clip, eager = false, className }: { clip: ClipData; eager?: boolean; className?: string }) {
  const video = useRef<HTMLVideoElement>(null);
  const [controls, setControls] = useState(false);
  const [paused, setPaused] = useState(false);

  useEffect(() => {
    const el = video.current!;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setControls(true);
      return;
    }
    if (paused) {
      el.pause();
      return;
    }
    const io = new IntersectionObserver(
      ([entry]) => {
        // Scrolled past before it loaded, play() ends in an AbortError; only a browser that forbids playing needs the controls.
        if (entry.isIntersecting) el.play().catch((e: DOMException) => setControls(e.name === "NotAllowedError"));
        else el.pause();
      },
      { threshold: 0.35 },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [paused]);

  return (
    <div className="relative h-full w-full">
      <video
        ref={video}
        src={asset(`media/${clip.name}.mp4`)}
        poster={asset(`media/${clip.name}.webp`)}
        aria-label={clip.alt}
        controls={controls}
        muted
        loop
        playsInline
        preload={eager ? "auto" : "none"}
        className={cn("block h-full w-full object-cover focus-visible:-outline-offset-2", className)}
      />
      {!controls && <PauseButton paused={paused} what="the clip" atTop={clip.captioned} onPress={() => setPaused(!paused)} />}
    </div>
  );
}

export function MediaFrame({ media, eager, className }: { media: Media; eager?: boolean; className?: string }) {
  return (
    <div className={cn("overflow-hidden border border-line bg-tile", media.square ? "aspect-square" : "aspect-video", className)}>
      {media.kind === "clip" ? (
        <Clip clip={media} eager={eager} />
      ) : (
        <img src={asset(media.src)} alt={media.alt} loading="lazy" className="h-full w-full object-contain" />
      )}
    </div>
  );
}
