import { ARTICLES, AUTHOR, type Article, type Block } from "../articles";
import { HUE, SITE, asset } from "../content";
import { Button, Label, Rail, Rails, SideScroll, Square, cn } from "./frame";
import { socialCard } from "./head";
import { Nav } from "./hero";
import { Footer } from "./sections";

export function article(path: string): Article {
  return ARTICLES.find((a) => a.path === path)!;
}

export function articleMeta(a: Article) {
  const url = `${SITE}${a.path}/`;
  return [
    ...socialCard({ title: a.title, description: a.description, url }),
    {
      "script:ld+json": {
        "@context": "https://schema.org",
        "@type": "Article",
        headline: a.heading,
        description: a.description,
        url,
        datePublished: a.published,
        dateModified: a.updated,
        author: { "@type": "Person", name: AUTHOR, url: "https://github.com/ierehon1905" },
        publisher: { "@type": "Organization", name: "ParCAD", url: SITE },
      },
    },
  ];
}

const day = (iso: string) => new Date(`${iso}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });

export function ArticlePage({ article: a }: { article: Article }) {
  return (
    <div className="relative min-h-svh">
      <Rails />
      <Nav />
      <main id="top" className="relative overflow-x-clip pt-28 md:pt-36">
        <Rail>
          <article className="space-y-10">
            <header className="max-w-3xl space-y-6">
              <Label hue={a.hue}>{a.label}</Label>
              <h1 className="text-[38px] leading-[1.06] font-light tracking-tight text-balance md:text-[54px]">{a.heading}</h1>
              <p className="text-[13.5px] text-ink-faint">
                {AUTHOR}, {day(a.updated)}
              </p>
            </header>
            <section className={cn("max-w-3xl space-y-4 border p-6 md:p-8", HUE[a.hue].border, HUE[a.hue].tint)}>
              <h2 className="font-mono text-[11px] tracking-wider uppercase">Short answer</h2>
              <ul className="space-y-3 text-[16px] leading-relaxed md:text-[17px]">
                {a.answer.map((line) => (
                  <li key={line} className="flex gap-3.5">
                    <Square hue={a.hue} className="mt-[9px] size-2" />
                    {line}
                  </li>
                ))}
              </ul>
            </section>
            {a.blocks.map((block, i) => (
              <ArticleBlock key={i} block={block} hue={a.hue} />
            ))}
            <div className="flex flex-wrap gap-3">
              {a.actions.map((action, i) => (
                <Button key={action.label} variant={i === 0 ? "primary" : "outline"} href={action.href.startsWith("http") ? action.href : asset(action.href)} layout="h-11 px-5">
                  {action.label}
                </Button>
              ))}
            </div>
            <footer className="max-w-3xl space-y-3 border-t border-line pt-6 text-[13.5px] text-ink-dim">
              <h2 className="font-mono text-[11px] tracking-wider uppercase">Sources</h2>
              <ul className="flex flex-wrap gap-x-5 gap-y-2">
                {a.sources.map(([label, href]) => (
                  <li key={href}>
                    <a href={href} className="underline decoration-line-strong underline-offset-4 hover:text-ink">
                      {label}
                    </a>
                  </li>
                ))}
              </ul>
            </footer>
          </article>
        </Rail>
      </main>
      <Footer />
    </div>
  );
}

function ArticleBlock({ block, hue }: { block: Block; hue: Article["hue"] }) {
  if (block.kind === "heading") return <h2 className="max-w-3xl pt-6 text-[27px] leading-tight font-light tracking-tight md:text-[34px]">{block.body}</h2>;
  if (block.kind === "text") return <p className="max-w-2xl text-[16px] leading-relaxed text-ink-dim">{block.body}</p>;
  if (block.kind === "list")
    return (
      <ul className="max-w-2xl space-y-3 text-[16px] leading-relaxed text-ink-dim">
        {block.items.map((item) => (
          <li key={item} className="flex gap-3.5">
            <Square hue={hue} className="mt-[10px] size-1.5" />
            {item}
          </li>
        ))}
      </ul>
    );
  const wide = block.head.length > 4;
  return (
    <figure className={cn("space-y-3", !wide && "max-w-3xl")}>
      <figcaption className="text-[15px] tracking-tight">{block.caption}</figcaption>
      <SideScroll label={block.caption} className="border border-line">
        <table className={cn("w-full border-collapse text-left text-[14px] leading-snug", wide && "min-w-[980px]")}>
          <thead>
            <tr className="border-b border-line bg-panel text-[12.5px] text-ink-dim">
              {block.head.map((cell) =>
                cell ? (
                  <th key={cell} scope="col" className="px-4 py-3 font-normal">
                    {cell}
                  </th>
                ) : (
                  <td key="corner" />
                ),
              )}
            </tr>
          </thead>
          <tbody>
            {block.rows.map((row, r) => (
              <tr key={row[0]} className={cn("border-b border-line align-top last:border-b-0", r === block.ours && cn(HUE[hue].tint, "text-ink"))}>
                {row.map((cell, c) =>
                  c === 0 ? (
                    <th key={c} scope="row" className="px-4 py-3 font-medium text-ink">
                      {cell}
                    </th>
                  ) : (
                    <td key={c} className={cn("px-4 py-3", !wide && "font-mono tabular-nums", r !== block.ours && "text-ink-dim")}>
                      {cell}
                    </td>
                  ),
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </SideScroll>
    </figure>
  );
}
