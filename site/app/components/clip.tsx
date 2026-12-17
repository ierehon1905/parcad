import { useEffect, useRef } from "react";
import { asset, type Clip as ClipData, type Media } from "../content";
import { cn } from "./frame";

/** A muted loop that loads when it is near the screen and plays only while it is on it. With reduced motion it waits for a press. */
export function Clip({ clip, eager = false, className }: { clip: ClipData; eager?: boolean; className?: string }) {
  const video = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    const el = video.current!;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      el.controls = true;
      return;
    }
    const io = new IntersectionObserver(
      ([entry]) => {
        // Scrolled past before it loaded, play() ends in an AbortError; only a browser that forbids playing needs the controls.
        if (entry.isIntersecting) el.play().catch((e: DOMException) => (el.controls = e.name === "NotAllowedError"));
        else el.pause();
      },
      { threshold: 0.35 },
    );
    io.observe(el);
    return () => io.disconnect();
  }, []);

  return (
    <video
      ref={video}
      src={asset(`media/${clip.name}.mp4`)}
      poster={asset(`media/${clip.name}.webp`)}
      aria-label={clip.alt}
      muted
      loop
      playsInline
      preload={eager ? "auto" : "none"}
      className={cn("block h-full w-full object-cover", className)}
    />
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
