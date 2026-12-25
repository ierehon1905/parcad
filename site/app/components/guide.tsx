import { useState } from "react";
import { FEATURES, GUIDES, HUE, SITE, asset, type Guide } from "../content";
import { countCopy } from "../counts";
import { MediaFrame } from "./clip";
import { FeatureRows } from "./features";
import { Button, Divider, Label, Rail, Rails, SectionHead, Square, cn } from "./frame";
import { Nav } from "./hero";
import { socialCard } from "./head";
import { FaqGrid, Footer } from "./sections";

export function guide(path: string): Guide {
  return GUIDES.find((g) => g.path === path)!;
}

export function guideMeta(g: Guide) {
  const url = `${SITE}${g.path}/`;
  return [
    ...socialCard({ title: g.title, description: g.description, url }),
    {
      "script:ld+json": {
        "@context": "https://schema.org",
        "@graph": [
          { "@type": "WebPage", name: g.title, description: g.description, url, about: { "@id": `${SITE}#software` } },
          {
            "@type": "BreadcrumbList",
            itemListElement: [
              { "@type": "ListItem", position: 1, name: "ParCAD", item: SITE },
              { "@type": "ListItem", position: 2, name: g.label, item: url },
            ],
          },
        ],
      },
    },
  ];
}

export function GuidePage({ guide: g }: { guide: Guide }) {
  const features = g.features.map((id) => FEATURES.find((f) => f.id === id)!);
  return (
    <div className="relative min-h-svh">
      <Rails />
      <Nav />
      <main id="top" className="relative overflow-x-clip">
        <section className="pt-28 pb-16 md:pt-36 md:pb-24">
          <Rail className="grid items-center gap-10 md:grid-cols-12 md:gap-12">
            <div className="space-y-6 md:col-span-5">
              <Label hue={g.hue}>{g.label}</Label>
              <h1 className="text-[40px] leading-[1.04] font-light tracking-tight text-balance md:text-[54px]">{g.heading}</h1>
              <p className="text-[15px] leading-relaxed text-ink-dim md:text-[17px]">{g.lead}</p>
              <div className="flex flex-wrap gap-3 pt-2">
                {g.actions.map((action, i) => (
                  <Button key={action.label} variant={i === 0 ? "primary" : "outline"} href={action.href} copy={action.copy} layout="h-11 px-5">
                    {action.label}
                  </Button>
                ))}
              </div>
            </div>
            <div className="md:col-span-7">
              <MediaFrame media={g.clip} eager className={g.clip.square ? "mx-auto max-w-[520px]" : undefined} />
              <p className={cn("mt-4 text-[13.5px] leading-relaxed text-ink-dim", g.clip.square && "mx-auto max-w-[520px]")}>{g.caption}</p>
            </div>
          </Rail>
        </section>
        <Divider hue={g.hue} />
        <section className="py-20 md:py-24">
          <Rail className="space-y-12">
            <SectionHead hue={g.hue} title={g.stepsTitle} />
            <ol className="grid gap-px border border-line bg-line md:grid-cols-3">
              {g.steps.map((step, i) => (
                <li key={step.title} className="flex min-w-0 flex-col gap-3 bg-bg p-6 md:p-7">
                  <span className={cn("font-mono text-[13px]", HUE[g.hue].text)}>{i + 1}</span>
                  <h3 className="text-[21px] leading-snug font-light tracking-tight">{step.title}</h3>
                  <p className="text-[14.5px] leading-relaxed text-ink-dim">{step.body}</p>
                  {step.code && <CopyLine text={step.code} />}
                </li>
              ))}
            </ol>
            <div className="space-y-4">
              <h3 className="font-mono text-[11px] tracking-wider text-ink-dim uppercase">Try asking</h3>
              <div className="grid gap-3 md:grid-cols-3">
                {g.prompts.map((prompt) => (
                  <CopyPrompt key={prompt} text={prompt} />
                ))}
              </div>
            </div>
          </Rail>
        </section>
        {g.rules && (
          <>
            <Divider hue={g.hue} />
            <section className="py-20 md:py-24">
              <Rail className="space-y-10">
                <SectionHead hue={g.hue} title={g.rules.title}>
                  <p>{g.rules.note}</p>
                </SectionHead>
                <dl className="border-t border-line">
                  {g.rules.rows.map(([what, how]) => (
                    <div key={what} className="grid gap-1 border-b border-line py-4 md:grid-cols-[220px_1fr] md:gap-8">
                      <dt className="flex items-center gap-3 text-[17px] tracking-tight">
                        <Square hue={g.hue} className="size-2" />
                        {what}
                      </dt>
                      <dd className="text-[15px] leading-relaxed text-ink-dim">{how}</dd>
                    </div>
                  ))}
                </dl>
              </Rail>
            </section>
          </>
        )}
        <Divider hue="tag" />
        <section className="py-20 md:py-24">
          <Rail>
            <FeatureRows features={features} />
          </Rail>
        </section>
        <Divider hue="accent" />
        <section className="py-20 md:py-24">
          <Rail className="space-y-12">
            <SectionHead hue="accent" title="Questions" />
            <FaqGrid faqs={g.faqs} columns={2} />
            <p className="flex flex-wrap gap-x-6 gap-y-2 text-[15px] text-ink-dim">
              {GUIDES.filter((other) => other !== g).map((other) => (
                <a key={other.path} href={asset(`${other.path}/`)} className="underline decoration-line-strong underline-offset-4 hover:text-ink">
                  {other.heading}
                </a>
              ))}
            </p>
          </Rail>
        </section>
      </main>
      <Footer />
    </div>
  );
}

function useCopy(text: string) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    countCopy(text);
    navigator.clipboard?.writeText(text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    });
  };
  return { copied, copy };
}

function CopyLine({ text }: { text: string }) {
  const { copied, copy } = useCopy(text);
  return (
    <button type="button" onClick={copy} className="mt-auto flex w-full min-w-0 items-start justify-between gap-3 border border-line bg-panel px-3 py-2.5 text-left font-mono text-[12px] leading-relaxed text-ink transition-colors hover:border-line-strong">
      <span className="min-w-0 wrap-anywhere">{text}</span>
      <span className="text-ink-faint">{copied ? "copied" : "copy"}</span>
    </button>
  );
}

function CopyPrompt({ text }: { text: string }) {
  const { copied, copy } = useCopy(text);
  return (
    <button type="button" onClick={copy} className="flex flex-col justify-between gap-5 border border-line bg-panel p-5 text-left transition-colors hover:border-line-strong">
      <span className="text-[15.5px] leading-relaxed">{text}</span>
      <span className="font-mono text-[11px] tracking-wider text-ink-faint uppercase">{copied ? "copied" : "copy"}</span>
    </button>
  );
}
