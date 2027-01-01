import { useEffect, useState } from "react";
import { ADD_TO_CLAUDE, CHATGPT, FILM, GH, HERO_CLIP, HOSTED, HUE, NAV, REFUSAL, SHOWCASE, WEB, asset } from "../content";
import { countCopy } from "../counts";
import { MediaFrame } from "./clip";
import { Code } from "./code";
import { Button, Rail, SectionHead, Square, cn } from "./frame";
import { PartViewer } from "./part-viewer";

export function Nav() {
  return (
    <header className="fixed inset-x-0 top-0 z-50 px-3 pt-3 md:pt-4">
      <nav className="mx-auto flex h-12 max-w-[1100px] items-center gap-2 border border-line bg-black/80 pr-1.5 pl-1.5 backdrop-blur-md">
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
  const [copied, setCopied] = useState(false);
  return (
    <p className="mt-5 text-[13.5px] text-ink-dim">
      Cursor, Codex, Antigravity and any MCP client:{" "}
      <button
        type="button"
        className="font-mono text-[12.5px] text-ink underline decoration-line-strong underline-offset-4 hover:decoration-ink"
        onClick={() => {
          countCopy(HOSTED);
          navigator.clipboard?.writeText(HOSTED).then(() => {
            setCopied(true);
            setTimeout(() => setCopied(false), 1400);
          });
        }}
      >
        {copied ? "copied" : HOSTED.replace("https://", "")}
      </button>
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
      <span className="opacity-60 transition-transform group-hover:translate-x-0.5">›</span>
    </a>
  );
}

/** The same parts as code, for a reader who writes it. */
export function InCode() {
  return (
    <section id="code" className="scroll-mt-20 pt-20 md:pt-28">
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
          <pre className="overflow-x-auto whitespace-pre text-ink-dim">
            <span className="text-bad">error </span>
            {REFUSAL}
          </pre>
        </div>
      </Rail>
    </section>
  );
}

function Showcase() {
  const [active, setActive] = useState(0);
  const [auto, setAuto] = useState(true);
  const item = SHOWCASE[active];
  const hue = HUE[item.hue];
  // The viewer stays mounted under image tabs, so its WebGL context and mesh cache survive a tab change.
  const [lastMesh, setLastMesh] = useState(SHOWCASE.find((s) => s.visual.kind === "stl")!.visual.src);
  useEffect(() => {
    if (item.visual.kind === "stl") setLastMesh(item.visual.src);
  }, [item]);

  useEffect(() => {
    if (!auto) return;
    const t = setTimeout(() => setActive((i) => (i + 1) % SHOWCASE.length), 9000);
    return () => clearTimeout(t);
  }, [active, auto]);

  return (
    <div className="mt-12 md:mt-14">
      <Rail className="px-0 md:px-0">
        <div role="tablist" className="flex overflow-x-auto border-y border-line md:grid md:grid-cols-5">
          {SHOWCASE.map((s, i) => {
            const on = i === active;
            return (
              <button
                key={s.id}
                role="tab"
                aria-selected={on}
                onClick={() => {
                  setActive(i);
                  setAuto(false);
                }}
                className={cn(
                  "relative flex h-11 min-w-36 shrink-0 items-center gap-2.5 border-r border-line px-4 font-mono text-[11px] tracking-wider uppercase transition-colors last:border-r-0",
                  on ? cn(HUE[s.hue].tint, HUE[s.hue].text) : "text-ink-dim hover:bg-white/[0.03] hover:text-ink",
                )}
              >
                <Square hue={s.hue} className="size-2" />
                {s.label}
                {on && auto && (
                  <span key={active} className={cn("absolute inset-x-0 bottom-0 h-px origin-left animate-tab-progress", HUE[s.hue].bg)} />
                )}
              </button>
            );
          })}
        </div>

        <div className="grid border-b border-line md:h-[600px] md:grid-cols-[11fr_13fr]">
          <div className="flex min-w-0 flex-col border-line md:border-r">
            <div className="flex h-10 items-center justify-between border-b border-line px-4 font-mono text-[11px] text-ink-faint">
              <span>{item.file}</span>
              <span className={hue.text}>{item.lang === "js" ? "part.js" : "MCP"}</span>
            </div>
            <Code key={item.id} source={item.code} lang={item.lang} className="min-h-0 flex-1 bg-panel py-4 pr-4" />
            <p className="border-t border-line px-5 py-4 text-[13.5px] leading-relaxed text-ink-dim">{item.caption}</p>
          </div>

          <div className="relative h-[380px] overflow-hidden bg-tile md:h-auto">
            <PartViewer src={lastMesh} paused={item.visual.kind !== "stl"} />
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
            <dl className="pointer-events-none absolute bottom-3 left-3 grid grid-cols-[auto_auto] gap-x-4 gap-y-1 border border-line bg-black/70 px-3 py-2.5 font-mono text-[11px] backdrop-blur-sm">
              {item.readout.map(([k, v]) => (
                <div key={k} className="contents">
                  <dt className="tracking-wider text-ink-faint uppercase">{k}</dt>
                  <dd className="text-ink">{v}</dd>
                </div>
              ))}
            </dl>
          </div>
        </div>
      </Rail>
    </div>
  );
}
