import { SITE } from "../content";

// Crawlers fetch the card from an absolute URL, so it names the deployed site rather than BASE_URL.
export const CARD = `${SITE}og.png`;
const CARD_ALT = "ParCAD: open-source CAD your AI can check. A desk knob with three keys, modelled in ParCAD.";

/** The tags every page carries: its title, its one address, and the card a shared link unfurls as. */
export function socialCard({ title, description, url }: { title: string; description: string; url: string }) {
  return [
    { title },
    { name: "description", content: description },
    { property: "og:type", content: "website" },
    { property: "og:site_name", content: "ParCAD" },
    { property: "og:locale", content: "en_US" },
    { property: "og:url", content: url },
    { property: "og:title", content: title },
    { property: "og:description", content: description },
    { property: "og:image", content: CARD },
    { property: "og:image:type", content: "image/png" },
    { property: "og:image:width", content: "1200" },
    { property: "og:image:height", content: "630" },
    { property: "og:image:alt", content: CARD_ALT },
    { name: "twitter:card", content: "summary_large_image" },
    { name: "twitter:image", content: CARD },
    { name: "twitter:image:alt", content: CARD_ALT },
    { tagName: "link", rel: "canonical", href: url },
  ];
}
