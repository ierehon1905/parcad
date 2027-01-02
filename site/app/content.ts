// Every number on this page comes from a measured kernel report:
// see site/README.md for how the meshes, renders and readouts were produced.

export const GH = "https://github.com/ierehon1905/parcad";
export const BLOB = `${GH}/blob/main`;
export const RELEASES = `${GH}/releases`;
export const SITE = "https://parcad.dev/";
export const WEB = `${SITE}app/`;
/** The hosted MCP server: sign-in through its edge (edge/), parts in a per-account folder. */
export const HOSTED = "https://mcp.parcad.dev/mcp";
/** The hosted server's own page: what it is, how to connect, what it keeps. */
export const HOSTED_HOME = "https://mcp.parcad.dev/";
/** The hosted service's pages, served by its sign-in edge (edge/src/pages.ts). */
export const PRIVACY = "https://mcp.parcad.dev/privacy";
export const TERMS = "https://mcp.parcad.dev/terms";
/** ParCAD's listing in ChatGPT's plugin directory: installs the hosted server with no URL to paste. */
export const CHATGPT = "https://chatgpt.com/plugins/plugin_asdk_app_6afa3e76a9a481919a4854e2446d5801";
/** ParCAD's plugin in Claude's directory: the hosted server and its skills, with no URL to paste. */
export const ADD_TO_CLAUDE = "https://claude.ai/customize/plugins/id/e19acf47-0fdd-4672-9187-24df2ddd174d%40anthropic-plugin-directory?via=directory";
/** The hosted server on Glama, which checks its health; awesome-remote-mcp-servers lists only servers whose site links here. */
export const GLAMA = "https://glama.ai/mcp/connectors/dev.parcad/parcad";

export const LICENCE = "AGPL-3.0";

export const TITLE = "ParCAD: open source CAD MCP server for Claude, ChatGPT and Cursor";
export const DESCRIPTION =
  "Ask ChatGPT or Claude for a part. ParCAD builds it on an exact CAD kernel, measures it and finds what won't print. Export STEP, 3MF or STL. Free and open source.";

export const asset = (path: string) => `${import.meta.env.BASE_URL}${path}`;

export type GetItOption = { os: string; label: string; copy?: string; href?: string };

export const GET_IT: GetItOption[] = [
  { os: "ChatGPT · nothing to install", label: "Add ParCAD to ChatGPT", href: CHATGPT },
  { os: "Claude · nothing to install", label: "Add ParCAD to Claude", href: ADD_TO_CLAUDE },
  { os: "Cursor, Codex, Antigravity, any MCP client", label: "mcp.parcad.dev/mcp", copy: HOSTED },
  { os: "macOS · Linux", label: "brew install parcad", copy: "brew tap ierehon1905/parcad && brew install parcad" },
  { os: "Desktop app · Windows, macOS, Linux", label: "Download from Releases", href: RELEASES },
  { os: "Browser · no account", label: "Open ParCAD web", href: WEB },
];

/** How each client connects to the hosted server, for llms.txt and the page's Markdown. */
export const CONNECT: { client: string; how: string; code?: string }[] = [
  { client: "ChatGPT", how: `Install ParCAD from the plugin directory (${CHATGPT}) and sign in with GitHub or Google. The part shows up in 3D right in the chat.` },
  { client: "Claude (web and desktop)", how: `Open ParCAD in Claude's plugin directory (${ADD_TO_CLAUDE}) and press Add. Under Connectors on the same page, connect it and sign in with GitHub or Google.` },
  { client: "Claude Code", how: "One line, then sign in when /mcp asks.", code: `claude mcp add --transport http parcad ${HOSTED}` },
  { client: "Codex", how: "Add it, then sign in.", code: `codex mcp add parcad --url ${HOSTED} && codex mcp login parcad` },
  { client: "Antigravity", how: "Install the plugin (server and skills), then sign in with GitHub or Google. The part shows up in 3D right in the chat.", code: `agy plugin install ${GH}/tree/main/packaging/antigravity-plugin` },
  { client: "Cursor and other clients", how: "Add a remote MCP server with the URL. The client opens the sign-in page itself." },
];

export type Hue = "accent" | "gold" | "good" | "cut" | "tag" | "bad";

export const HUE: Record<Hue, { bg: string; text: string; border: string; tint: string; hex: string }> = {
  accent: { bg: "bg-accent", text: "text-accent", border: "border-accent/50", tint: "bg-accent/10", hex: "#6ea8fe" },
  gold: { bg: "bg-gold", text: "text-gold", border: "border-gold/50", tint: "bg-gold/10", hex: "#f5b942" },
  good: { bg: "bg-good", text: "text-good", border: "border-good/50", tint: "bg-good/10", hex: "#7bd88f" },
  cut: { bg: "bg-cut", text: "text-cut", border: "border-cut/50", tint: "bg-cut/10", hex: "#c99454" },
  tag: { bg: "bg-tag", text: "text-tag", border: "border-tag/50", tint: "bg-tag/10", hex: "#b79cff" },
  bad: { bg: "bg-bad", text: "text-bad", border: "border-bad/50", tint: "bg-bad/10", hex: "#ff6b6b" },
};

export const NAV: { label: string; href: string; hue: Hue }[] = [
  { label: "ChatGPT", href: "chatgpt/", hue: "good" },
  { label: "Claude", href: "claude/", hue: "cut" },
  { label: "3D printing", href: "3d-printing/", hue: "gold" },
  { label: "Examples", href: "#examples", hue: "tag" },
  { label: "Install", href: "#install", hue: "accent" },
];

export type Visual = { kind: "stl"; src: string } | { kind: "image"; src: string; alt: string };

export type Showcase = {
  id: string;
  label: string;
  hue: Hue;
  file: string;
  lang: "js" | "json";
  code: string;
  visual: Visual;
  readout: [string, string][];
  caption: string;
};

export const SHOWCASE: Showcase[] = [
  {
    id: "selectors",
    label: "Selectors",
    hue: "gold",
    file: "bracket.js",
    lang: "js",
    code: `const plate = box(80, 60, 8).tag("plate");
const wall = box(8, 60, 40).at(-36, 0, 20).tag("wall");

const body = union(plate, wall, { blend: 6 });   // the blend is the fillet
const drilled = body.cut(
  ...grid(2, 2, 36, 40).map(([x, y]) => cylinder(3, 32).at(x, y)),
);

return drilled
  .edges({
    curve: "circle",
    role: "hole",
    adjacentTo: { faceNormal: "+z" },
  })
  .expect({ count: 4 })   // four rims, or the build stops
  .fillet(0.8);`,
    visual: { kind: "stl", src: "parts/bracket.stl" },
    readout: [
      ["Size", "80 × 60 × 44 mm"],
      ["Volume", "55 231.168 mm³"],
      ["Bodies", "1"],
      ["Watertight", "yes"],
    ],
    caption: "The selector matches the four hole rims on the top face. Move a hole and it matches them again; lose one and the build stops at .expect()",
  },
  {
    id: "bodies",
    label: "Two bodies",
    hue: "good",
    file: "spur-gears.js",
    lang: "js",
    code: `const m = 2;
const pinionTeeth = 20;
const wheelTeeth = 30;
const width = 8;
const backlash = 0.1;
const centres = (m * (pinionTeeth + wheelTeeth)) / 2;

const pinion = extrude(
  spurGearOutline({ module: m, teeth: pinionTeeth, backlash }),
  width,
)
  .cut(cylinder(5 / 2, width * 2))
  .tag("pinion");

const wheel = extrude(
  spurGearOutline({ module: m, teeth: wheelTeeth, backlash }),
  width,
)
  .cut(cylinder(8 / 2, width * 2))
  .rotate("z", 180 / wheelTeeth)
  .at(centres, 0, 0)
  .tag("wheel");

return { pinion, wheel };`,
    visual: { kind: "stl", src: "parts/spur-gears.stl" },
    readout: [
      ["Pinion ↔ wheel", "clear"],
      ["Clearance", "0.094 mm"],
      ["Bodies", "2"],
      ["Volume", "31 375.868 mm³"],
    ],
    caption: "0.1 mm of backlash predicts 0.1 · cos 20° = 0.094 mm between the flanks. The kernel measures 0.094 mm",
  },
  {
    id: "sections",
    label: "Sections",
    hue: "cut",
    file: "tools/call · evaluate_part",
    lang: "json",
    code: `{
  "name": "evaluate_part",
  "arguments": {
    "script": "…examples/manifold-block.js…",
    "views": ["iso"],
    "section": { "axis": "y" }
  }
}`,
    visual: { kind: "image", src: "renders/manifold-section.webp", alt: "A cross-drilled manifold block cut open on a plane, cut faces in orange" },
    readout: [
      ["Size", "80 × 50 × 40 mm"],
      ["Volume", "145 263.889 mm³"],
      ["Cut", "y, through the middle"],
      ["Watertight", "yes"],
    ],
    caption: "Cut the block on a plane to check that the drilled galleries meet. The cut applies to the picture only",
  },
  {
    id: "tags",
    label: "Tags",
    hue: "tag",
    file: "bracket.js",
    lang: "js",
    code: `const plate = box(w, d, t).tag("plate");

const wall = box(t, d, wallH)
  .at(-(w - t) / 2, 0, (wallH + t) / 2 - t / 2)
  .tag("wall");

const drilled = body
  .cut(...grid(2, 2, 36, 40).map(([x, y]) => hole.at(x, y)))
  .tag("mount_holes");

return chamferedBase
  .vertices(">X and >Y and <Z")
  .expect({ count: 1 })
  .fillet(2)
  .tag("outer_corner_round");`,
    visual: { kind: "image", src: "renders/bracket-regions.webp", alt: "The bracket with every face coloured by the tag that built it" },
    readout: [
      ["Tags", "7 in the model"],
      ["View", "regions: true"],
      ["Survives", "booleans, fillets, rotations"],
      ["Volume", "55 074.791 mm³"],
    ],
    caption: "A tag names the faces a node made and follows them through booleans, fillets and rotations. Colour by tag to see which feature owns each surface",
  },
  {
    id: "export",
    label: "Export",
    hue: "accent",
    file: "tools/call · export_part",
    lang: "json",
    code: `{ "name": "export_part",
  "arguments": { "script": "…examples/flange.js…", "format": "stl" } }

{
  "format": "stl",
  "measured": {
    "bodies": 1,
    "deflection_mm": 0.01,
    "kind": "solid",
    "size": [149.995, 149.998, 26.0],
    "voids": 0,
    "volume_mm3": 255309.668,
    "watertight": true
  }
}`,
    visual: { kind: "stl", src: "parts/flange.stl" },
    readout: [
      ["Formats", "STEP · 3MF · STL"],
      ["Deflection", "0.01 mm"],
      ["Volume", "255 309.668 mm³"],
      ["Watertight", "yes"],
    ],
    caption: "An ASME B16.5 slip-on flange. The reply measures the file the kernel just wrote",
  },
];

export const REFUSAL = `expected 3 edge(s), but matched 4. The model's topology
changed; inspect the current edges and update the selector
or expectation. The edges matched, shortest first:
  18.84 mm arc at (-18.00, -20.00, 4.00), convex 90°
  18.84 mm arc at (-18.00, 20.00, 4.00), convex 90°
  18.84 mm arc at (18.00, -20.00, 4.00), convex 90°
  18.84 mm arc at (18.00, 20.00, 4.00), convex 90°`;

/** A muted loop under public/media: the recording, and the frame shown until it plays. */
export type Clip = { kind: "clip"; name: string; alt: string; square?: boolean; /** Its own captions run along the bottom, so the pause button goes to the top. */ captioned?: boolean };
export type Media = Clip | { kind: "image"; src: string; alt: string; square?: boolean };

export type Feature = { id: string; title: string; body: string; hue: Hue; media: Media };

/** One vase from the request to the print, out of the film; both vases were put to the print check. */
export const HERO_CLIP: Clip = {
  kind: "clip",
  name: "vase-loop",
  alt: "A vase beside its code answers short requests: it twists, grows taller, is checked for printing with the places that lean too far in red, is redrawn without them, and prints layer by layer.",
};

/** The whole film, with its music. */
export const FILM = "https://youtu.be/nlEJSS6Bhkw";

/** A desk knob drawn in ParCAD, opened in ChatGPT: one live take, its waits cut. */
export const KNOB_CLIP: Clip = {
  kind: "clip",
  name: "chatgpt-knob",
  alt: "A desk knob with three keys, modelled in ParCAD, opened in 3D inside a ChatGPT conversation. The keys press one after another.",
};

export const FEATURES: Feature[] = [
  {
    id: "print-check",
    title: "It finds what won't print",
    body: "ParCAD measures walls, overhangs and loose pieces on every build. Here 108 mm² of a ceiling had nothing under it. Claude split the part at that ceiling, and 0.8 mm² is left hanging.",
    hue: "bad",
    media: { kind: "clip", name: "split-for-print", square: true, alt: "A conversation beside a part: ParCAD marks 108 square millimetres hanging in the air, Claude splits the part in two, and three screws hold the pieces together" },
  },
  {
    id: "motion",
    title: "Moving parts are checked through the whole swing",
    body: "This lid prints in place. ParCAD turned it through its whole range and found 0.4 mm of air at the tightest point. Then it checked that the added latch catches, by 0.52 mm.",
    hue: "good",
    media: { kind: "clip", name: "latch", captioned: true, alt: "Claude adds a snap latch to a hinged box while ParCAD swings the lid shut and measures the gap and the bite" },
  },
  {
    id: "versions",
    title: "One part, several versions",
    body: "Flat keys, long keys and a smaller body are one part here. Pick a version and it rebuilds. Fix something once and every version gets it, each checked before you save.",
    hue: "tag",
    media: { kind: "clip", name: "versions", alt: "The desk knob switching between flat keys, long keys and a smaller body in ParCAD" },
  },
  {
    id: "code",
    title: "Point at a face, see the line that made it",
    body: "Hold ⌘ over the part and its code lights up. Point at a line and the faces it made light up. A long script your AI wrote becomes something you can find your way around.",
    hue: "accent",
    media: { kind: "clip", name: "code-to-part", alt: "The pointer moves over the desk knob and the line of code behind each face lights up, then the other way round" },
  },
  {
    id: "holes",
    title: "Holes that fit your screws",
    body: "Printers make holes tighter than drawn. Print this coupon once, tell your AI which hole fitted, and it draws the holes in your parts to match your printer.",
    hue: "gold",
    media: { kind: "image", src: "renders/hole-coupon.webp", square: true, alt: "A test plate with rows of holes for M2 and M3 screws, each row in steps of 0.1 mm, upright and on its side" },
  },
];

export type AgentCard = { title: string; body: string; hue: Hue; cta: string; href: string; code?: string };

export const AGENT_CARDS: AgentCard[] = [
  {
    title: "One URL, nothing to install",
    body: "Install ParCAD in ChatGPT, Claude or Antigravity, or add mcp.parcad.dev/mcp to Cursor, Codex or any MCP client, and sign in with GitHub or Google. In ChatGPT, Claude and Antigravity the part shows up in 3D right in the chat.",
    hue: "accent",
    code: `claude mcp add --transport http parcad ${HOSTED}`,
    cta: "How to connect",
    href: `${GH}#use-it-from-an-agent`,
  },
  {
    title: "Pictures made for reading",
    body: "Four views at one scale, sections through the inside, and faces coloured by the tag that built them, drawn for a model that reads images.",
    hue: "tag",
    cta: "What an agent sees",
    href: `${BLOB}/docs/PERCEPTION.md`,
  },
  {
    title: "Or on your own machine",
    body: "Install with Homebrew and add one line to Claude Code or Codex, or one click in Cursor and VS Code. ParCAD web can also hand your client a link to its tab.",
    hue: "gold",
    code: "claude mcp add parcad -- parcad mcp",
    cta: "Setup guide",
    href: `${GH}#use-it-from-an-agent`,
  },
  {
    title: "Tested on small models",
    body: "Each tool reply goes to a small model over MCP, in both thinking modes. A trial counts as SOUND only when the model reached the right answer by the route the case requires.",
    hue: "good",
    cta: "Read the method",
    href: `${BLOB}/docs/WRITING_FOR_MODELS.md`,
  },
];

export type Plan = { name: string; hue: Hue; price: string; note: string; blurb: string; cta: { label: string; href?: string; copy?: string }; features: string[] };

export const PLANS: Plan[] = [
  {
    name: "Hosted",
    hue: "tag",
    price: "Free",
    note: "Sign in with GitHub or Google",
    blurb: "Add one URL to your AI client and it can build parts. Nothing to install.",
    cta: { label: "Copy the URL", copy: HOSTED },
    features: [
      "Claude, ChatGPT, Cursor, Codex, Antigravity or any MCP client",
      "In ChatGPT, Claude and Antigravity, the part in 3D right in the chat",
      "Your parts in your own account",
      "Limits on builds and storage per account",
      "A part unused for 30 days is deleted, so download what you keep",
    ],
  },
  {
    name: "Desktop app",
    hue: "accent",
    price: "Free",
    note: "Releases · macOS, Linux, Windows",
    blurb: "The editor, the viewport and the MCP server in one window.",
    cta: { label: "Download", href: RELEASES },
    features: [
      "macOS Apple silicon, Linux .deb and .AppImage, Windows .msi",
      "Every build measures the whole eval corpus before upload",
      "UI and MCP on 127.0.0.1:4242, shared live with your agent",
      "Parts are plain .js files you can edit in any editor",
    ],
  },
  {
    name: "Headless",
    hue: "gold",
    price: "Free",
    note: "Homebrew, macOS and Linux",
    blurb: "The same host without a window, for your browser or your agent.",
    cta: { label: "brew install parcad", copy: "brew tap ierehon1905/parcad && brew install parcad" },
    features: [
      "parcad serve — the whole app at 127.0.0.1:4242",
      "parcad mcp — stdio for clients that launch servers",
      "parcad tools and parcad call — every tool from a shell",
      "brew services start parcad keeps one up from login",
    ],
  },
  {
    name: "ParCAD web",
    hue: "good",
    price: "Free",
    note: "Nothing to install",
    blurb: "The desktop editor and kernel, compiled to WebAssembly, in a browser tab.",
    cta: { label: "Open in browser", href: WEB },
    features: [
      "Every seed part, the op palette, sections and inspection",
      "Export STEP, 3MF and STL as downloads",
      "Connect an AI client with a link",
      "Parts live in that browser's storage",
      "Heavy parts get 60 s, or up to 600 when an agent asks",
    ],
  },
];

export type Example = { file: string; name: string; why: string; stat: string };

export const EXAMPLES: Example[] = [
  { file: "pleated-shade", name: "Pleated lampshade", why: "A loft surface through fitted sections, thickened into a wall", stat: "192 × 181 × 199 mm" },
  { file: "screw-top-jar", name: "Screw-top jar, M40 × 3", why: "A modelled thread on the neck and in the cap, in three heights that share one cap", stat: "0.25 mm thread clearance" },
  { file: "twisted-planter", name: "Twisted planter", why: "One smooth loft through 25 six-lobed sections, with an even wall and a floor", stat: "2 mm wall" },
  { file: "plate-stand", name: "Stand for eight plates", why: "A redesign of a print whose pegs broke: each peg is a cone blended into the base", stat: "passes the print check" },
  { file: "flange", name: "ASME B16.5 slip-on flange", why: "A bolt circle, and one cut whose provenance reaches five rims", stat: "255 309.668 mm³" },
  { file: "spur-gears", name: "Spur gear pair, module 2", why: "Involute flanks checked against the formula, meshed at their centre distance", stat: "0.094 mm flank gap" },
  { file: "manifold-block", name: "Hydraulic manifold", why: "Cross-drilled galleries that have to actually intersect", stat: "145 263.889 mm³" },
  { file: "pipe-tee", name: "Socket-weld pipe tee", why: "A saddle intersection curve, blended inside and out", stat: "134 874.458 mm³" },
  { file: "wash-bottle", name: "Wash bottle", why: "A spline shoulder, and a spout bored along its own spline", stat: "52 922.598 mm³" },
  { file: "knurled-knob", name: "Knurled knob, D-bore", why: "A D-bore by intersection and 24 flutes", stat: "9 285.196 mm³" },
  { file: "hydraulic-line", name: "Bent hydraulic line", why: "Straight runs and real bend radii, bored along the same route", stat: "19 057.366 mm³" },
  { file: "heat-sink", name: "Extruded heat sink", why: "One fin shape placed nine times from a single graph node", stat: "44 907.727 mm³" },
];

export type Faq = { q: string; a: string[] };

export const FAQS: Faq[] = [
  {
    q: "How do I connect ParCAD to Claude or ChatGPT?",
    a: [
      `Press Add to ChatGPT or Add to Claude at the top of this page and sign in with GitHub or Google. Claude Code, Codex and Antigravity take one line, and any other client takes the address ${HOSTED}.`,
      "Nothing to install. Your parts live in your own account.",
    ],
  },
  {
    q: "Can an AI design 3D-printable parts with it?",
    a: [
      "Yes, that's what it's for. The agent writes the part as JavaScript, and ParCAD builds it on an exact kernel and checks it: the sizes you asked for, wall thickness, what it stands on, whether it fits the thing it holds, and whether a hinge or drawer moves without hitting anything.",
      "Export 3MF for Bambu Studio, OrcaSlicer, PrusaSlicer or Cura.",
    ],
  },
  {
    q: "Is ParCAD the same as PartCAD?",
    a: ["No. PartCAD is a package manager for CAD models. ParCAD is a CAD app and an MCP server, at parcad.dev."],
  },
  {
    q: "Is it ready for real parts?",
    a: [
      "It's experimental: one author, and the DSL still changes. Every operation is checked against measured geometry in the eval corpus, but none of it has had years of use yet.",
      "Measure a part before you machine it.",
    ],
  },
  {
    q: "How does it compare to CadQuery, build123d and OpenSCAD?",
    a: [
      "Those projects are older and more mature. ParCAD differs in three ways: selectors describe geometry and check how many edges they match; the viewport, measurements and STEP export come from one B‑rep; and every report carries measured numbers an agent can read.",
    ],
  },
  {
    q: "What is it for?",
    a: [
      "Small mechanical parts: brackets, flanges, manifolds, heat sinks, enclosures — things you print or machine one of. Units are millimetres.",
    ],
  },
  {
    q: "Which agents can use it?",
    a: [
      "Any MCP client. The hosted server works with Claude, ChatGPT, Cursor, Codex, Antigravity or anything that connects to a URL. On your own machine, parcad mcp works with Claude Code, Codex, Cursor, VS Code and Claude Desktop. Start the agent on read_docs, which returns the whole language in one call.",
    ],
  },
  {
    q: "What can I export?",
    a: [
      "STEP for exact surfaces, 3MF for a slicer with each body as its own named object, and STL for a bare mesh. The 3MF follows the open 3MF standard, ISO/IEC 25422. Each export reports the file's size, volume, watertightness and the deflection of every triangle.",
    ],
  },
  {
    q: "Is it free, and how is it licensed?",
    a: [
      "Free. The app, the CLI, ParCAD web and the hosted server cost nothing. The hosted server has limits on builds and storage per account.",
      "GNU AGPL-3.0 or later. The parts you make are yours: part scripts and everything ParCAD exports from them can be licensed however you like, and the seed parts are MIT. Releases through v0.0.9 stay MIT or Apache-2.0.",
      "OpenCASCADE and its bindings are LGPL-2.1, so redistributing a binary carries obligations; NOTICE.md spells them out.",
    ],
  },
];

export type Step = { title: string; body: string; code?: string };
export type Guide = {
  /** The page's path under the site's root, and its file in the build. */
  path: string;
  title: string;
  description: string;
  label: string;
  /** What the footer calls the page, beside the links that install ParCAD. */
  footer: string;
  hue: Hue;
  heading: string;
  lead: string;
  actions: { label: string; href?: string; copy?: string }[];
  clip: Clip;
  /** What the clip shows, under it. */
  caption: string;
  stepsTitle: string;
  steps: Step[];
  prompts: string[];
  /** The features from the front page this reader came for, by id, the first one first; the clip above already shows its own. */
  features: string[];
  rules?: { title: string; rows: [string, string][]; note: string };
  faqs: Faq[];
};

const featureClip = (id: string) => FEATURES.find((f) => f.id === id)!.media as Clip;

export const GUIDES: Guide[] = [
  {
    path: "chatgpt",
    title: "CAD in ChatGPT: design 3D-printable parts with ParCAD",
    description:
      "Add ParCAD to ChatGPT and ask for a part in plain words. It opens in 3D in the chat, measured and checked for printing. Download STL, 3MF or STEP. Free.",
    label: "ParCAD in ChatGPT",
    footer: "Guide: ChatGPT",
    hue: "good",
    heading: "Design 3D-printable parts in ChatGPT",
    lead: "Ask for a part in plain words. It opens in 3D right in the chat, measured and checked for printing, and you download the file for your slicer.",
    actions: [{ label: "Add to ChatGPT", href: CHATGPT }],
    clip: KNOB_CLIP,
    caption: "A desk knob drawn in ParCAD, opened in ChatGPT. Its keys press.",
    stepsTitle: "Three steps, nothing to install on your computer",
    steps: [
      { title: "Add ParCAD", body: "Open ParCAD in ChatGPT's plugin directory and press Install." },
      { title: "Sign in", body: "Use GitHub or Google. Your parts are saved in your own account." },
      { title: "Ask for a part", body: "Say what it's for and the sizes you know. Turn it around in the chat, ask for changes, then ask for the file." },
    ],
    prompts: [
      "I need a little box for my SD cards, 60 by 40 and 20 tall, with a lid on a hinge that prints in place",
      "make a hook for a 30 mm towel rail that prints without supports",
      "show me the manifold block, I want to see where the drilled holes meet inside",
    ],
    features: ["print-check", "motion", "holes"],
    faqs: [
      { q: "Can ChatGPT make an STL file?", a: ["With ParCAD it can. ChatGPT writes the part, ParCAD builds it as an exact solid and exports STL, 3MF or STEP. Each export comes with its measured size and volume."] },
      { q: "Can I change a part later?", a: ["Yes. Parts are saved in your account, so ask ChatGPT to open one by name and change it. The same part opens in ParCAD web when you sign in there.", "A part unused for 30 days is deleted, so download what you keep."] },
      { q: "Will it print?", a: ["ParCAD measures wall thickness, overhangs and loose pieces on every build and says what may fail, with ways to fix it. Your slicer still decides supports and settings."] },
      { q: "What does it cost?", a: ["Nothing. ParCAD is free and open source. The hosted server has limits on builds and storage per account."] },
    ],
  },
  {
    path: "claude",
    title: "CAD for Claude and Claude Code: the ParCAD MCP server",
    description:
      "Connect Claude to open source CAD with one URL. Claude writes the part, ParCAD builds and measures it, and it shows up in 3D in the chat. STEP, 3MF and STL.",
    label: "ParCAD for Claude",
    footer: "Guide: Claude",
    hue: "cut",
    heading: "CAD for Claude and Claude Code",
    lead: "Add ParCAD to Claude and ask for a part. Claude writes it, ParCAD builds it on an exact kernel, measures it and shows it in 3D in the chat.",
    actions: [
      { label: "Add to Claude", href: ADD_TO_CLAUDE },
      { label: "mcp.parcad.dev/mcp", copy: HOSTED },
    ],
    clip: featureClip("motion"),
    caption: "Claude adds a latch to a box whose lid prints in place. ParCAD swings the lid shut: 0.4 mm of air at the tightest point, and the latch catches by 0.52 mm.",
    stepsTitle: "Pick where you use Claude",
    steps: [
      { title: "Claude on the web or desktop", body: "Press Add to Claude, then Add on ParCAD's page in the directory. On the same page, connect it under Connectors and sign in with GitHub or Google." },
      { title: "Claude Code", body: "One line, then /mcp to sign in.", code: `claude mcp add --transport http parcad ${HOSTED}` },
      { title: "Claude Code, on your own machine", body: "No account and no limits. Install ParCAD with Homebrew, then add it. Your parts are files in a folder, and you watch Claude work at 127.0.0.1:4242.", code: "claude mcp add parcad -- parcad mcp" },
    ],
    prompts: [
      "I need a little box for my SD cards, 60 by 40 and 20 tall, with a lid that prints in place. make sure the lid opens all the way",
      "add a latch so the lid clicks closed, and check it actually catches",
      "split this so both halves print without supports, held by the screws that are already there",
    ],
    features: ["print-check", "code", "versions"],
    faqs: [
      { q: "Does it work on Claude's free plan?", a: ["Yes. Claude's plugin directory is open on every plan, and ParCAD is free."] },
      { q: "What can Claude do with it?", a: ["Read the language, write a part, build it, look at it from any side or cut open, measure walls and gaps, check a hinge or a drawer over its whole travel, save it and export STEP, 3MF or STL."] },
      { q: "How is this different from asking Claude for OpenSCAD?", a: ["Claude gets measurements back on every build: sizes, walls, clearances, what hangs in the air. When a part misses what you asked for, the reply says where, and Claude fixes it before you see it."] },
      { q: "Where do my parts live?", a: ["On the hosted server, in your own account, and a part unused for 30 days is deleted. On your own machine, in a folder of plain .js files."] },
    ],
  },
  {
    path: "3d-printing",
    title: "AI CAD for 3D printing: parts checked before you print | ParCAD",
    description:
      "Your AI designs the part, ParCAD checks it for thin walls, overhangs, loose pieces and holes that fit your screws. Opens in Bambu Studio, OrcaSlicer and Cura.",
    label: "For 3D printing",
    footer: "Guide: 3D printing",
    hue: "gold",
    heading: "AI CAD that checks the part before you print it",
    lead: "Tell your AI what you need. ParCAD measures every build for thin walls, overhangs and loose pieces, and your AI fixes them while it's still a file.",
    actions: [
      { label: "Add to ChatGPT", href: CHATGPT },
      { label: "Add to Claude", href: ADD_TO_CLAUDE },
    ],
    clip: featureClip("print-check"),
    caption: "108 mm² of this ceiling had nothing under it. Claude split the part there, and 0.8 mm² is left hanging.",
    stepsTitle: "From a sentence to the slicer",
    steps: [
      { title: "Ask for the part", body: "Name your printer and filament, the thing it holds and the screws you have." },
      { title: "Choose how to fix what hangs", body: "ParCAD builds and measures each way out: turn the part, split it, step the bridge, point a sideways hole. You pick one." },
      { title: "Open the 3MF", body: "Each body is a separate named object in Bambu Studio, OrcaSlicer, PrusaSlicer or Cura." },
    ],
    prompts: [
      "a wall hook for a 30 mm towel rail, two M4 screws, has to print in PETG with no supports",
      "my printer makes holes too tight. give me something to print so you know what size to draw",
      "this bracket needs supports. show me what it would take to print without them",
    ],
    features: ["holes", "motion", "versions"],
    rules: {
      title: "What the print check measures",
      rows: [
        ["Walls", "Under 0.3 mm fails, under 0.8 mm is flagged, with the spot and the measured thickness"],
        ["Overhangs", "Faces under 45° from the bed, or the angle you say your printer can do, in mm²"],
        ["Bridges", "How far each ceiling spans, and what hangs where a hole cuts it"],
        ["Loose pieces", "A body that came out in several pieces, with the size of each"],
        ["Bed contact", "How much of the part touches the bed"],
      ],
      note: "A failed check blocks the export until you say you want the file anyway. Layer settings and supports stay with your slicer.",
    },
    faqs: [
      { q: "Can AI design parts I can print?", a: ["Yes. The weak spot is usually the part nobody measured: a wall too thin, a ceiling with nothing under it, a hole too tight for its screw. ParCAD measures those on every build and tells your AI what to fix."] },
      { q: "Which slicers does it work with?", a: ["Any that opens 3MF or STL. Bambu Studio, OrcaSlicer, PrusaSlicer and Cura all do."] },
      { q: "Why are my printed holes too small?", a: ["Most printers draw holes tighter than the file. Print ParCAD's test plate, see which hole fits your screw, and tell your AI. It sizes the holes it draws for you from then on in that part."] },
      { q: "Does it know my printer?", a: ["It knows what you tell it. Say what angle your printer does without support, or which test hole fitted, and the checks use your number."] },
    ],
  },
];
