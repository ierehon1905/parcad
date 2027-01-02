import { ADD_TO_CLAUDE, AGENT_CARDS, BLOB, CHATGPT, EXAMPLES, FAQS, GH, GLAMA, GUIDES, HOSTED, HOSTED_HOME, HUE, KNOB_CLIP, LICENCE, PLANS, PRIVACY, RELEASES, TERMS, WEB, asset, type Faq, type Hue } from "../content";
import { MediaFrame } from "./clip";
import { Button, Rail, SectionHead, Square, cn, relTo } from "./frame";

const CARD_ART: Record<Hue, string> = {
  accent: "from-accent/25 via-accent/5",
  tag: "from-tag/25 via-tag/5",
  gold: "from-gold/20 via-gold/5",
  good: "from-good/20 via-good/5",
  cut: "from-cut/25 via-cut/5",
  bad: "from-bad/20 via-bad/5",
};

export function Agents() {
  return (
    <section id="agents" className="py-20 md:py-28">
      <Rail className="space-y-12">
        <SectionHead label="Built so models can make models" hue="tag" title="A CAD MCP server for Claude, ChatGPT and Cursor">
          <p>
            Connect your AI to {HOSTED.replace("https://", "")}, or run the same server on your own machine at
            127.0.0.1:4242/mcp. The agent reads the language, then builds, measures and exports parts. Locally it works
            in the session you have open.
          </p>
        </SectionHead>
        <figure className="border border-line bg-black">
          <img src={asset("renders/agent-view.webp")} alt="What an agent is shown: four views at one scale, two sections, and faces coloured by tag" loading="lazy" className="w-full" />
        </figure>
        <figure>
          <MediaFrame media={KNOB_CLIP} />
          <figcaption className="mt-4 text-center text-[13.5px] text-ink-dim">A desk knob drawn in ParCAD, opened in ChatGPT. Its keys press.</figcaption>
        </figure>
        <div className="grid gap-4 md:grid-cols-2">
          {AGENT_CARDS.map((card) => (
            <article
              key={card.title}
              className={cn("relative flex min-h-64 flex-col overflow-hidden border bg-gradient-to-br to-transparent p-6 md:p-7", HUE[card.hue].border, CARD_ART[card.hue])}
            >
              <GridArt hue={card.hue} />
              <h3 className="relative text-[24px] leading-tight font-light tracking-tight">{card.title}</h3>
              <p className="relative mt-3 max-w-sm text-[14.5px] leading-relaxed text-ink-dim">{card.body}</p>
              {card.code && (
                <code className="relative mt-4 self-start border border-line bg-black/60 px-3 py-1.5 font-mono text-[12px] text-ink">{card.code}</code>
              )}
              <div className="relative mt-auto pt-6">
                <a
                  href={card.href}
                  target="_blank"
                  rel={relTo(card.href)}
                  className={cn(
                    "inline-flex border px-3 py-1.5 font-mono text-[11px] tracking-wider uppercase transition-colors hover:bg-white/5",
                    HUE[card.hue].border,
                    HUE[card.hue].text,
                  )}
                >
                  {card.cta}{" "}
                  <span aria-hidden className="ml-2 opacity-70">
                    ›
                  </span>
                </a>
              </div>
            </article>
          ))}
        </div>
      </Rail>
    </section>
  );
}

/** An isometric wireframe box in the corner of a card, in the card's hue. */
function GridArt({ hue }: { hue: Hue }) {
  const c = HUE[hue].hex;
  return (
    <svg aria-hidden viewBox="0 0 200 200" className="pointer-events-none absolute -right-6 -bottom-6 size-52 opacity-40">
      <g fill="none" stroke={c} strokeWidth="0.8">
        <path d="M100 30 L170 70 L170 150 L100 190 L30 150 L30 70 Z" />
        <path d="M30 70 L100 110 L170 70 M100 110 L100 190" />
        <path d="M65 50 L135 90 L135 170 M135 50 L65 90 L65 170" strokeDasharray="2 3" />
      </g>
      <g fill={c}>
        {[
          [100, 30],
          [170, 70],
          [30, 70],
          [100, 110],
          [100, 190],
        ].map(([x, y]) => (
          <rect key={`${x}-${y}`} x={x - 2.5} y={y - 2.5} width="5" height="5" />
        ))}
      </g>
    </svg>
  );
}

export function Plans() {
  return (
    <section id="install" className="py-20 md:py-28">
      <Rail className="space-y-14">
        <SectionHead hue="cut" title="Free. Four ways to run it">
          <p>Each one runs the same kernel, with the same tools and reports.</p>
        </SectionHead>
        <div className="grid gap-px border border-line bg-line md:grid-cols-2">
          {PLANS.map((plan) => (
            <div key={plan.name} className="flex flex-col bg-bg p-6 md:p-7">
              <div className="flex items-center gap-2.5 font-mono text-[11px] tracking-wider uppercase">
                <Square hue={plan.hue} className="size-2" />
                <span className={HUE[plan.hue].text}>{plan.name}</span>
              </div>
              <p className="mt-6 text-[44px] leading-none font-light tracking-tight">{plan.price}</p>
              <p className="mt-2 font-mono text-[11px] tracking-wider text-ink-faint uppercase">{plan.note}</p>
              <p className="mt-6 min-h-12 text-[14.5px] leading-relaxed text-ink-dim">{plan.blurb}</p>
              <div className="mt-6">
                {plan.cta.copy ? (
                  <Button variant="primary" copy={plan.cta.copy} layout="w-full justify-between">
                    {plan.cta.label}
                  </Button>
                ) : (
                  <Button variant="outline" href={plan.cta.href} layout="w-full justify-between">
                    {plan.cta.label}
                  </Button>
                )}
              </div>
              <p className="mt-8 mb-4 font-mono text-[10.5px] tracking-wider text-ink-faint uppercase">What you get</p>
              <ul className="space-y-3 text-[13.5px] leading-snug text-ink-dim">
                {plan.features.map((f) => (
                  <li key={f} className="flex gap-3">
                    <span className={cn("mt-[7px] size-1.5 shrink-0", HUE[plan.hue].bg)} />
                    {f}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
        <p className="max-w-2xl text-[13px] leading-relaxed text-ink-faint">
          {LICENCE}. Parts you make are yours. OpenCASCADE and its bindings are LGPL-2.1, so redistributing a binary carries
          obligations — <a className="underline decoration-line-strong underline-offset-4 hover:text-ink" href={`${BLOB}/NOTICE.md`}>NOTICE.md</a> spells them out.
          Builds are unsigned for now; the <a className="underline decoration-line-strong underline-offset-4 hover:text-ink" href={`${GH}#install-it`}>README</a> says how to open them.
        </p>
      </Rail>
    </section>
  );
}

export function Operations() {
  return (
    <section className="py-20 md:py-28">
      <Rail className="space-y-12">
        <div className="grid gap-8 md:grid-cols-2 md:gap-16">
          <SectionHead hue="accent" title="Operations for small mechanical parts" />
          <div className="space-y-4 self-end text-[15px] leading-relaxed text-ink-dim">
            <p>
              Fillet, chamfer, blended union, intersect, loft, sweep, helix, revolve, shell, draft, patterns and mirror,
              plus threads, thickened surfaces and fitted curves.
            </p>
            <p>Each operation lands with a case in eval/cases/ that records what it measured. When a change moves one of those numbers, a test fails before release.</p>
          </div>
        </div>
        <figure className="border border-line bg-black">
          <img src={asset("renders/features.webp")} alt="Fillet, chamfer, blended union, intersect, loft, sweep, helix, revolve, shell, draft, polar pattern and mirror, each built by the exact kernel" loading="lazy" className="w-full" />
        </figure>
      </Rail>
    </section>
  );
}

export function Examples() {
  return (
    <section id="examples" className="py-20 md:py-28">
      <Rail className="space-y-12">
        <div className="flex flex-wrap items-end justify-between gap-6">
          <SectionHead hue="good" title="Thirty-five example parts">
            <p>
              Each opens in ParCAD and is yours to change. Most are measured again before every release, so an example
              that stops building fails a test.
            </p>
          </SectionHead>
          <Button variant="quiet" href={`${GH}/tree/main/examples`}>
            All examples
          </Button>
        </div>
        <div className="grid grid-cols-2 border-t border-l border-line lg:grid-cols-3">
          {EXAMPLES.map((ex) => (
            <a
              key={ex.file}
              href={`${BLOB}/examples/${ex.file}.js`}
              target="_blank"
              rel="noreferrer"
              className="group relative flex flex-col border-r border-b border-line transition-colors hover:bg-white/[0.02] focus-visible:-outline-offset-2"
            >
              <Corner />
              <div className="aspect-square overflow-hidden bg-tile">
                <img
                  src={asset(`renders/${ex.file}.webp`)}
                  alt={ex.name}
                  loading="lazy"
                  className="h-full w-full object-contain transition-transform duration-500 group-hover:scale-[1.04]"
                />
              </div>
              <div className="flex flex-1 flex-col gap-2 border-t border-line p-3.5 md:p-5">
                <h3 className="text-[15px] leading-snug tracking-tight md:text-[16px]">{ex.name}</h3>
                <p className="text-[13.5px] leading-relaxed text-ink-dim max-sm:hidden">{ex.why}</p>
                <div className="mt-auto flex items-center justify-between pt-4 font-mono text-[11px]">
                  <span className="text-ink-faint max-md:hidden">{ex.file}.js</span>
                  <span className="text-good">{ex.stat}</span>
                </div>
              </div>
            </a>
          ))}
        </div>
      </Rail>
    </section>
  );
}

function Corner() {
  return <span aria-hidden className="absolute -right-[3px] -bottom-[3px] z-10 size-[5px] bg-ink-faint" />;
}

export function FAQ() {
  return (
    <section id="faq" className="py-20 md:py-28">
      <Rail className="space-y-12">
        <div className="flex flex-wrap items-end justify-between gap-6">
          <SectionHead hue="accent" title="Frequently asked questions">
            <p>For anything else, open an issue on GitHub.</p>
          </SectionHead>
          <Button variant="quiet" href={`${GH}/issues`}>
            Open an issue
          </Button>
        </div>
        <FaqGrid faqs={FAQS} columns={3} />
      </Rail>
    </section>
  );
}

export function FaqGrid({ faqs, columns }: { faqs: Faq[]; columns: 2 | 3 }) {
  return (
    <div className={cn("grid border-t border-l border-line md:grid-cols-2", columns === 3 && "lg:grid-cols-3")}>
      {faqs.map((f) => (
        <div key={f.q} className="relative flex flex-col gap-4 border-r border-b border-line p-6 md:p-7">
          <Corner />
          <h3 className="text-[21px] leading-snug font-light tracking-tight">{f.q}</h3>
          {f.a.map((p) => (
            <p key={p} className="text-[14px] leading-relaxed wrap-anywhere text-ink-dim">
              {p}
            </p>
          ))}
        </div>
      ))}
    </div>
  );
}

export function Footer() {
  const tree: { root: string; hue: Hue; links: [string, string][] }[] = [
    {
      root: "parcad",
      hue: "accent",
      links: [
        ["GitHub", GH],
        ["Releases", RELEASES],
        ["Examples", `${GH}/tree/main/examples`],
        ["Architecture", `${BLOB}/docs/ARCHITECTURE.md`],
        ["What's next", `${BLOB}/docs/NEXT.md`],
        ...GUIDES.map((g): [string, string] => [g.footer, asset(`${g.path}/`)]),
        ["Claude 3D Builds alternative", asset("claude-3d-builds-alternative/")],
        ["AI CAD tools compared", asset("ai-cad-tools/")],
        ["AI CAD benchmark", asset("ai-cad-benchmark/")],
      ],
    },
    {
      root: "agents",
      hue: "tag",
      links: [
        ["MCP setup", `${GH}#use-it-from-an-agent`],
        ["Glama", GLAMA],
        ["Perception", `${BLOB}/docs/PERCEPTION.md`],
        ["Writing for models", `${BLOB}/docs/WRITING_FOR_MODELS.md`],
        ["Field suite", `${GH}/tree/main/field`],
        ["llms.txt", asset("llms.txt")],
        ["Language reference", asset("docs/dsl.md")],
      ],
    },
    {
      root: "try it",
      hue: "good",
      links: [
        ["ParCAD in ChatGPT", CHATGPT],
        ["ParCAD for Claude", ADD_TO_CLAUDE],
        ["ParCAD web", WEB],
        ["Install", asset("#install")],
        ["Homebrew", `${GH}#install-it`],
        ["Hosted server", HOSTED_HOME],
        ["Build from source", `${GH}#build-it`],
        ["Contributing", `${BLOB}/CONTRIBUTING.md`],
      ],
    },
  ];
  return (
    <footer className="pt-20 pb-16 md:pt-28">
      <Rail className="space-y-20">
        <div className="relative overflow-hidden border border-tag/40 bg-gradient-to-br from-tag/25 via-accent/10 to-transparent p-8 md:p-12">
          <FooterArt />
          <h2 className="relative max-w-md text-[34px] leading-[1.05] font-light tracking-tight md:text-[48px]">Get started with ParCAD</h2>
          <p className="relative mt-4 max-w-md text-[15px] text-ink-dim">The editor and the OpenCASCADE kernel in a browser tab. No install, no account.</p>
          <div className="relative mt-8">
            <Button variant="outline" href={WEB} layout="bg-black/40">
              Open ParCAD web
            </Button>
          </div>
        </div>
        <nav aria-label="Footer" className="grid gap-12 sm:grid-cols-3">
          {tree.map((t) => (
            <div key={t.root} className="font-mono text-[11px] tracking-wider uppercase">
              <span className={cn("inline-block border px-2 py-1", HUE[t.hue].border, HUE[t.hue].text)}>{t.root}</span>
              <ul className={cn("ml-3 border-l pt-2", HUE[t.hue].border)}>
                {t.links.map(([label, href]) => (
                  <li key={label} className="relative flex items-center pt-2.5">
                    <span className={cn("h-px w-5", HUE[t.hue].bg, "opacity-50")} />
                    <a href={href} {...(href.startsWith("http") ? { target: "_blank", rel: relTo(href) } : {})} className="border border-line px-2 py-1 text-ink-dim transition-colors hover:border-line-strong hover:text-ink">
                      {label}
                    </a>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </nav>
        <div className="flex flex-wrap items-center justify-between gap-4 border-t border-line pt-6 font-mono text-[10.5px] tracking-wider text-ink-faint uppercase">
          <span>ParCAD · {LICENCE}</span>
          <span className="flex gap-4">
            <a href={PRIVACY} className="hover:text-ink">Privacy</a>
            <a href={TERMS} className="hover:text-ink">Terms</a>
          </span>
          <span>Uses Open CASCADE Technology</span>
        </div>
      </Rail>
    </footer>
  );
}

function FooterArt() {
  const nodes = [
    [360, 40],
    [460, 110],
    [560, 40],
    [460, 190],
    [620, 150],
    [380, 170],
  ];
  const edges = [
    [0, 1],
    [1, 2],
    [1, 3],
    [2, 4],
    [3, 4],
    [0, 5],
    [5, 3],
  ];
  return (
    <svg aria-hidden viewBox="0 0 640 230" preserveAspectRatio="xMaxYMid slice" className="pointer-events-none absolute inset-0 hidden h-full w-full md:block">
      <g stroke="#b79cff" strokeOpacity="0.45" fill="none">
        <circle cx="560" cy="40" r="70" />
        <circle cx="380" cy="170" r="46" />
        {edges.map(([a, b]) => (
          <line key={`${a}-${b}`} x1={nodes[a][0]} y1={nodes[a][1]} x2={nodes[b][0]} y2={nodes[b][1]} />
        ))}
      </g>
      {nodes.map(([x, y], i) => (
        <g key={i}>
          <rect x={x - 11} y={y - 11} width="22" height="22" fill="#000" stroke="#f5b942" strokeOpacity="0.8" />
          <rect x={x - 4} y={y - 4} width="8" height="8" fill="#f5b942" />
        </g>
      ))}
    </svg>
  );
}

