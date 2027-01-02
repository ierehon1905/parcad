import { useEffect, useRef, useState } from "react";
import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import { HUE, SITE, type Hue } from "../content";
import { useCopy } from "./copy";

export const cn = (...classes: ClassValue[]) => twMerge(clsx(classes));

/** A new tab's `rel`: a page of ours sees where the visit came from, since ParCAD web counts the ones this page sent. */
export const relTo = (href = "") => (href.startsWith(SITE) ? "noopener" : "noreferrer");

/** The content rail. Its edges line up with the page-long rails drawn by <Rails />. */
export function Rail({ className, children }: { className?: string; children: React.ReactNode }) {
  return <div className={cn("mx-auto w-full max-w-[1200px] px-5 md:px-12", className)}>{children}</div>;
}

export function Rails() {
  return (
    <div aria-hidden className="pointer-events-none absolute inset-0 -z-0">
      <div className="mx-auto h-full max-w-[1200px] border-x border-line" />
    </div>
  );
}

/** A full-bleed hairline with a square where it crosses each rail. */
export function Divider({ hue, className }: { hue?: Hue; className?: string }) {
  const dot = cn("absolute top-1/2 size-[7px] -translate-y-1/2", hue ? HUE[hue].bg : "bg-ink-faint");
  return (
    <div aria-hidden className={cn("relative h-px w-full bg-line", className)}>
      <div className="relative mx-auto h-px max-w-[1200px]">
        <span className={cn(dot, "-left-[3.5px]")} />
        <span className={cn(dot, "-right-[3.5px]")} />
      </div>
    </div>
  );
}

export function Square({ hue, className }: { hue: Hue; className?: string }) {
  return <span aria-hidden className={cn("inline-block size-2.5 shrink-0", HUE[hue].bg, className)} />;
}

export function Label({ hue, children }: { hue: Hue; children: React.ReactNode }) {
  return (
    <span className={cn("inline-flex border px-2.5 py-1 font-mono text-[11px] tracking-wider uppercase", HUE[hue].border, HUE[hue].text, HUE[hue].tint)}>
      {children}
    </span>
  );
}

const BUTTON = {
  primary: "bg-accent text-black hover:bg-[#8dbbff] border-accent",
  outline: "border-line-strong text-ink hover:bg-white/5",
  quiet: "border-line text-ink-dim hover:text-ink hover:border-line-strong",
};

type ButtonProps = {
  variant?: keyof typeof BUTTON;
  href?: string;
  copy?: string;
  icon?: React.ReactNode;
  layout?: string;
  children: React.ReactNode;
};

/** A link, or — given `copy` — a button that puts that text on the clipboard. */
export function Button({ variant = "outline", href, copy, icon, layout, children }: ButtonProps) {
  const { copied, copy: put, said } = useCopy(copy ?? "");
  const className = cn(
    "group inline-flex h-9 items-center gap-2.5 border px-3.5 font-mono text-[11.5px] tracking-wider uppercase transition-colors",
    BUTTON[variant],
    layout,
  );
  const tail = copy ? (
    <span className="ml-1">{copied ? "copied" : <CopyGlyph />}</span>
  ) : (
    <span aria-hidden className="ml-1 opacity-60 transition-transform group-hover:translate-x-0.5">
      ›
    </span>
  );
  if (copy) {
    return (
      <>
        <button type="button" className={cn(className, "normal-case tracking-normal")} onClick={put}>
          {icon}
          {children}
          {tail}
        </button>
        {said}
      </>
    );
  }
  const external = href?.startsWith("http");
  return (
    <a className={className} href={href} {...(external ? { target: "_blank", rel: relTo(href) } : {})}>
      {icon}
      {children}
      {tail}
    </a>
  );
}

function CopyGlyph() {
  return (
    <svg role="img" aria-label="copy" viewBox="0 0 16 16" className="inline size-3.5 opacity-60" fill="none" stroke="currentColor" strokeWidth="1.3">
      <rect x="5.5" y="5.5" width="8" height="8" />
      <path d="M10.5 5.5v-3h-8v8h3" />
    </svg>
  );
}

/** Stops what moves by itself beside it, and starts it again. Its place is a corner of that. */
export function PauseButton({ paused, what, atTop, onPress }: { paused: boolean; what: string; atTop?: boolean; onPress: () => void }) {
  return (
    <button
      type="button"
      aria-label={`${paused ? "Play" : "Pause"} ${what}`}
      onClick={onPress}
      className={cn(
        "absolute right-1.5 grid size-8 place-items-center border border-line-strong bg-black/70 text-ink transition-colors hover:bg-black md:right-3 md:size-9",
        atTop ? "top-1.5 md:top-3" : "bottom-1.5 md:bottom-3",
      )}
    >
      <svg aria-hidden viewBox="0 0 16 16" className="size-4" fill="currentColor">
        <path d={paused ? "M5 2.5 L13 8 L5 13.5 Z" : "M4 3 h2.6 v10 H4 Z M9.4 3 H12 v10 H9.4 Z"} />
      </svg>
    </button>
  );
}

/** A box that scrolls when its content is too wide or too tall, and a tab stop while it has something to scroll: Safari gives it none. */
export function SideScroll({ as: Tag = "div", label, className, children }: { as?: "div" | "pre"; label: string; className?: string; children: React.ReactNode }) {
  const box = useRef<HTMLDivElement & HTMLPreElement>(null);
  const [scrolls, setScrolls] = useState(false);
  useEffect(() => {
    const el = box.current!;
    const measure = () => setScrolls(el.scrollWidth > el.clientWidth || el.scrollHeight > el.clientHeight);
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    document.fonts.ready.then(measure);
    return () => ro.disconnect();
  }, []);
  return (
    <Tag ref={box} className={cn("overflow-x-auto focus-visible:-outline-offset-2", className)} {...(scrolls ? { tabIndex: 0, role: "group", "aria-label": label } : {})}>
      {children}
    </Tag>
  );
}

export function SectionHead({ label, hue, title, children, className }: { label?: string; hue: Hue; title: string; children?: React.ReactNode; className?: string }) {
  return (
    <div className={cn("max-w-2xl space-y-5", className)}>
      {label && <Label hue={hue}>{label}</Label>}
      <h2 className="text-[34px] leading-[1.08] font-light tracking-tight text-balance md:text-[44px]">{title}</h2>
      {children && <div className="space-y-4 text-[15px] leading-relaxed text-ink-dim md:text-base">{children}</div>}
    </div>
  );
}
