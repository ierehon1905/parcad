import { FEATURES, type Feature } from "../content";
import { MediaFrame } from "./clip";
import { Rail, SectionHead, Square, cn } from "./frame";

export function Features() {
  return (
    <section id="features" className="scroll-mt-20 py-20 md:py-28">
      <Rail className="space-y-16 md:space-y-24">
        <SectionHead label="What ParCAD adds" hue="gold" title="Your AI draws it. ParCAD measures it">
          <p>Every build is measured on the finished solid, and your AI reads the result before it answers you.</p>
        </SectionHead>
        <FeatureRows features={FEATURES} />
      </Rail>
    </section>
  );
}

export function FeatureRows({ features }: { features: Feature[] }) {
  return (
    <div className="space-y-16 md:space-y-28">
      {features.map((feature, i) => (
        <article key={feature.id} className="grid items-center gap-7 md:grid-cols-12 md:gap-12">
          <div className={cn("md:col-span-7", i % 2 === 1 && "md:order-2")}>
            <MediaFrame media={feature.media} className={feature.media.square ? "mx-auto max-w-[540px]" : undefined} />
          </div>
          <div className="space-y-4 md:col-span-5">
            <Square hue={feature.hue} className="size-4" />
            <h3 className="text-[28px] leading-[1.12] font-light tracking-tight text-balance md:text-[34px]">{feature.title}</h3>
            <p className="max-w-md text-[15px] leading-relaxed text-ink-dim md:text-base">{feature.body}</p>
          </div>
        </article>
      ))}
    </div>
  );
}
