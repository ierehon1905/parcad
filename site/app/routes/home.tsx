import type { Route } from "./+types/home";
import { Divider, Rails } from "../components/frame";
import { Features } from "../components/features";
import { CARD, socialCard } from "../components/head";
import { Hero, InCode, Nav } from "../components/hero";
import { Agents, Examples, FAQ, Footer, Operations, Plans } from "../components/sections";
import { DESCRIPTION, FAQS, GH, HOSTED, LICENCE, RELEASES, SITE, TITLE, WEB } from "../content";

export const meta: Route.MetaFunction = () => [
  ...socialCard({ title: TITLE, description: DESCRIPTION, url: SITE }),
  { tagName: "link", rel: "alternate", type: "text/markdown", href: `${SITE}index.html.md` },
  {
    "script:ld+json": {
      "@context": "https://schema.org",
      // Google takes the site's name in a search result from WebSite.
      "@graph": [
        { "@type": "WebSite", name: "ParCAD", url: SITE },
        {
          "@type": "SoftwareApplication",
          "@id": `${SITE}#software`,
          name: "ParCAD",
          alternateName: "parcad",
          description: DESCRIPTION,
          url: SITE,
          image: CARD,
          applicationCategory: "DesignApplication",
          applicationSubCategory: "CAD",
          operatingSystem: "macOS, Linux, Windows, Web",
          downloadUrl: RELEASES,
          installUrl: WEB,
          license: `https://spdx.org/licenses/${LICENCE}-or-later.html`,
          isAccessibleForFree: true,
          sameAs: GH,
          keywords: "CAD MCP server, AI CAD, text to CAD, parametric CAD, JavaScript CAD, OpenCASCADE, 3D printing, STEP, 3MF",
          featureList: [
            `A hosted MCP server at ${HOSTED} with GitHub or Google sign-in`,
            "Works with Claude, ChatGPT, Cursor, Codex, Antigravity and other MCP clients",
            "Parts written in JavaScript and built on an exact OpenCASCADE B-rep kernel",
            "A print check on every build: walls, overhangs, bridges, loose pieces and bed contact",
            "Measured reports: size, volume, wall thickness, fit, and clearance of moving parts",
            "One part in several versions, each checked before it is saved",
            "STEP, 3MF and STL export",
            "Runs in the browser, as a desktop app, or headless",
          ],
          publisher: { "@type": "Organization", name: "Maging Studio", url: SITE },
          offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
        },
        {
          "@type": "FAQPage",
          mainEntity: FAQS.map((f) => ({
            "@type": "Question",
            name: f.q,
            acceptedAnswer: { "@type": "Answer", text: f.a.join(" ") },
          })),
        },
      ],
    },
  },
];

export default function Home() {
  return (
    <div className="relative min-h-svh">
      <Rails />
      <Nav />
      <main className="relative overflow-x-clip">
        <Hero />
        <Divider hue="gold" className="mt-20 md:mt-28" />
        <Features />
        <Divider hue="good" />
        <Examples />
        <Divider hue="tag" />
        <Agents />
        <Divider hue="accent" />
        <InCode />
        <Operations />
        <Divider hue="cut" />
        <Plans />
        <Divider hue="accent" />
        <FAQ />
        <Divider hue="tag" />
      </main>
      <Footer />
    </div>
  );
}
