import { useEffect, useRef, useState } from "react";
import { ADD_TO_CLAUDE, CHATGPT, FILM, GH, HERO_CLIP, HOSTED, HUE, NAV, REFUSAL, SHOWCASE, WEB, asset } from "../content";
import { MediaFrame } from "./clip";
import { Code } from "./code";
import { useCopy } from "./copy";
import { Button, PauseButton, Rail, SectionHead, SideScroll, Square, cn } from "./frame";
import { PartViewer } from "./part-viewer";

export function Nav() {
  return (
    <header className="fixed inset-x-0 top-0 z-50 px-3 pt-3 md:pt-4">
      <nav aria-label="Main" className="mx-auto flex h-12 max-w-[1100px] items-center gap-2 border border-line bg-black/80 pr-1.5 pl-1.5 backdrop-blur-md">
        <a href={asset("")} className="flex items-center gap-2.5 pr-3">
          <img src={asset("favicon.svg")} alt="" className="size-8" />
          <span className="text-[15px] font-medium tracking-tight">ParCAD</span>
        </a>
        <div className="hidden flex-1 items-center gap-1 lg:flex">
          {NAV.map((item) => (
            <a
              key={item.href}
              href={asset(item.href)}
              className="flex items-center gap-2 px-2.5 py-1.5 font-mono text-[11px] tracking-wider text-ink-dim uppercase transition-colors hover:bg-white/5 hover:text-ink"
            >
              <Square hue={item.hue} className="size-2" />
              {item.label}
            </a>
          ))}
          <a
            href={GH}
            target="_blank"
            rel="noreferrer"
            className="flex items-center gap-2 px-2.5 py-1.5 font-mono text-[11px] tracking-wider text-ink-dim uppercase transition-colors hover:bg-white/5 hover:text-ink"
          >
            <span className="inline-block size-2 bg-ink" />
            GitHub
          </a>
        </div>
        <div className="ml-auto">
          <Button variant="outline" href={WEB} layout="h-8">
            Open ParCAD web
          </Button>
        </div>
      </nav>
    </header>
  );
}

export function Hero() {
  return (
    <section id="top" className="relative pt-28 md:pt-36">
      <Rail className="text-center">
        <Announcement />
        <h1 className="mx-auto max-w-5xl text-[40px] leading-[1.06] font-light tracking-tight text-balance md:text-[62px]">
          Ask your AI for a part. <span className="md:block">ParCAD checks it before you print</span>
        </h1>
        <p className="mx-auto mt-6 max-w-2xl text-[15px] leading-relaxed text-ink-dim md:text-[17px]">
          Free, open source CAD for ChatGPT, Claude and Cursor. Say what you need in plain words: your AI writes the part,
          ParCAD builds it, measures it and points at what won't print.
        </p>
        <div className="mt-9 flex flex-wrap items-center justify-center gap-3">
          <Button variant="primary" href={CHATGPT} layout="h-11 px-5">
            Add to ChatGPT
          </Button>
          <Button variant="outline" href={ADD_TO_CLAUDE} layout="h-11 px-5">
            Add to Claude
          </Button>
          <Button variant="outline" href={ASSISTANT} layout="h-11 px-5">
            Try in browser
          </Button>
        </div>
        <CopyAddress />
      </Rail>
      <Rail className="mt-12 md:mt-16">
        <MediaFrame media={HERO_CLIP} eager />
        <p className="mt-4 text-center text-[13.5px] text-ink-dim">
          Red is what won't print. ParCAD finds it, your AI fixes it.{" "}
          <a href={FILM} target="_blank" rel="noreferrer" className="whitespace-nowrap text-ink underline decoration-line-strong underline-offset-4 hover:decoration-ink">
            Watch the film
          </a>
        </p>
      </Rail>
    </section>
  );
}

/** The one line every other client needs. */
function CopyAddress() {
  const { copied, copy, said } = useCopy(HOSTED);
  return (
    <p className="mt-5 text-[13.5px] text-ink-dim">
      Cursor, Codex, Antigravity and any MCP client:{" "}
      <button
        type="button"
        className="font-mono text-[12.5px] text-ink underline decoration-line-strong underline-offset-4 hover:decoration-ink"
        aria-label={`Copy ${HOSTED.replace("https://", "")}`}
        onClick={copy}
      >
        {copied ? "copied" : HOSTED.replace("https://", "")}
      </button>
      {said}
    </p>
  );
}

/** ParCAD web opened on its assistant, whichever tab the visitor's browser last chose there. */
const ASSISTANT = `${WEB}#assistant`;

/** What is new, above the headline, in the words ParCAD web's own invitation uses. */
function Announcement() {
  return (
    <a
      href={ASSISTANT}
      className="group mb-8 inline-flex max-w-full items-center gap-3 border border-accent/40 bg-accent/10 py-1.5 pr-3.5 pl-1.5 text-left text-[13.5px] leading-snug text-ink transition-colors hover:bg-accent/15"
    >
      <span className="shrink-0 bg-accent px-1.5 py-0.5 font-mono text-[10.5px] tracking-wider text-black uppercase">New</span>
      <span>Describe a part and the assistant builds it. Free.</span>
      <span aria-hidden className="opacity-60 transition-transform group-hover:translate-x-0.5">
        ›
      </span>
    </a>
  );
}

/** The same parts as code, for a reader who writes it. */
export function InCode() {
  return (
    <section id="code" className="pt-20 md:pt-28">
      <Rail>
        <SectionHead label="Under the hood" hue="accent" title="A part is a short script you can read">
          <p>
            Your AI writes JavaScript, and so can you. You describe an edge in words, like the hole rims on the top face,
            and the description still works after you move a hole. If an edit changes what it matches, the build stops and
            says so.
          </p>
        </SectionHead>
      </Rail>
      <Showcase />
      <Rail className="px-0 md:px-0">
        <div className="border-b border-line bg-panel p-5 font-mono text-[11.5px] leading-relaxed md:p-7 md:text-[12.5px]">
          <p className="mb-4 text-ink-faint">The same bracket, told to expect three edges</p>
          <SideScroll as="pre" label="The error" className="whitespace-pre text-ink-dim">
            <span className="text-bad">error </span>
            {REFUSAL}
          </SideScroll>
        </div>
      </Rail>
    </section>
  );
}

function Showcase() {
  const [active, setActive] = useState(0);
  // The tabs take turns until someone chooses one or starts reading it; the pause stops them and the turntable.
  const [chosen, setChosen] = useState(false);
  const [moving, setMoving] = useState(true);
  const [inView, setInView] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const auto = moving && !chosen;
  const item = SHOWCASE[active];
  const hue = HUE[item.hue];
  // The viewer stays mounted under image tabs, so its WebGL context and mesh cache survive a tab change.
  const [lastMesh, setLastMesh] = useState(SHOWCASE.find((s) => s.visual.kind === "stl")!.visual.src);
  useEffect(() => {
    if (item.visual.kind === "stl") setLastMesh(item.visual.src);
  }, [item]);

  useEffect(() => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) setMoving(false);
    const io = new IntersectionObserver(([entry]) => setInView(entry.isIntersecting));
    io.observe(root.current!);
    return () => io.disconnect();
  }, []);

  // Only while it is on the screen: each tab is as tall as its code, and a change above moves the text being read below.
  useEffect(() => {
    if (!auto || !inView) return;
    const t = setTimeout(() => setActive((i) => (i + 1) % SHOWCASE.length), 9000);
    return () => clearTimeout(t);
  }, [active, auto, inView]);

  const choose = (i: number) => {
    setActive(i);
    setChosen(true);
  };
  const onTabKey = (e: React.KeyboardEvent) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const last = SHOWCASE.length - 1;
    const to = { ArrowRight: active === last ? 0 : active + 1, ArrowLeft: active === 0 ? last : active - 1, Home: 0, End: last }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    choose(to);
    tabs.current[to]?.focus();
  };

  return (
    <div ref={root} className="mt-12 md:mt-14">
      <Rail className="px-0 md:px-0">
        <div role="tablist" aria-label="Examples in code" onKeyDown={onTabKey} onFocus={() => setChosen(true)} className="flex overflow-x-auto border-y border-line md:grid md:grid-cols-5">
          {SHOWCASE.map((s, i) => {
            const on = i === active;
            return (
              <button
                key={s.id}
                ref={(el) => {
                  tabs.current[i] = el;
                }}
                type="button"
                role="tab"
                id={`code-tab-${s.id}`}
                aria-selected={on}
                aria-controls="code-panel"
                tabIndex={on ? 0 : -1}
                onClick={() => choose(i)}
                className={cn(
                  "relative flex h-11 min-w-36 shrink-0 items-center gap-2.5 border-r border-line px-4 font-mono text-[11px] tracking-wider uppercase transition-colors last:border-r-0 focus-visible:-outline-offset-2",
                  on ? cn(HUE[s.hue].tint, HUE[s.hue].text) : "text-ink-dim hover:bg-white/[0.03] hover:text-ink",
                )}
              >
                <Square hue={s.hue} className="size-2" />
                {s.label}
                {on && auto && inView && (
                  <span key={active} className={cn("absolute inset-x-0 bottom-0 h-px origin-left animate-tab-progress", HUE[s.hue].bg)} />
                )}
              </button>
            );
          })}
        </div>

        <div role="tabpanel" id="code-panel" aria-labelledby={`code-tab-${item.id}`} className="grid border-b border-line md:h-[600px] md:grid-cols-[11fr_13fr]">
          <div onFocus={() => setChosen(true)} className="flex min-w-0 flex-col border-line md:border-r">
            <div className="flex h-10 items-center justify-between border-b border-line px-4 font-mono text-[11px] text-ink-faint">
              <span>{item.file}</span>
              <span className={hue.text}>{item.lang === "js" ? "part.js" : "MCP"}</span>
            </div>
            <Code key={item.id} source={item.code} lang={item.lang} label={`The code of ${item.file}`} className="min-h-0 flex-1 bg-panel py-4 pr-4" />
            <p className="border-t border-line px-5 py-4 text-[13.5px] leading-relaxed text-ink-dim">{item.caption}</p>
          </div>

          <div className="relative h-[380px] overflow-hidden bg-tile md:h-auto">
            <PartViewer src={lastMesh} label={`${item.label}: the part in 3D. The arrow keys turn it.`} paused={item.visual.kind !== "stl"} turning={moving} />
            {item.visual.kind === "image" && (
              <img
                key={item.visual.src}
                src={asset(item.visual.src)}
                alt={item.visual.alt}
                className="absolute inset-0 h-full w-full bg-tile object-contain p-6"
              />
            )}
            <span className="pointer-events-none absolute top-3 right-4 font-mono text-[10.5px] tracking-wider text-ink-faint uppercase">
              {item.visual.kind === "stl" ? "Exported mesh · drag to orbit" : "Kernel render"}
            </span>
            <dl className="pointer-events-none absolute bottom-3 left-3 grid max-w-[calc(100%-4.75rem)] grid-cols-[auto_auto] gap-x-4 gap-y-1 border border-line bg-black/85 px-3 py-2.5 font-mono text-[11px] backdrop-blur-sm">
              {item.readout.map(([k, v]) => (
                <div key={k} className="contents">
                  <dt className="tracking-wider text-ink-faint uppercase">{k}</dt>
                  <dd className="text-ink">{v}</dd>
                </div>
              ))}
            </dl>
            {(!chosen || item.visual.kind === "stl") && <PauseButton paused={!moving} what="the examples" onPress={() => setMoving(!moving)} />}
          </div>
        </div>
      </Rail>
    </div>
  );
}
