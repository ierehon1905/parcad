// The pages that answer a question rather than sell: which tool to use, and what a measured comparison found.
// Each is one entry here, rendered by components/article.tsx and written as Markdown by llms.ts.
import { ADD_TO_CLAUDE, BLOB, CHATGPT, GH, type Hue } from "./content";

export type Block =
  | { kind: "text"; body: string }
  | { kind: "heading"; body: string }
  | { kind: "list"; items: string[] }
  | { kind: "table"; caption: string; head: string[]; rows: string[][]; /** The row ParCAD stands in, if one does. */ ours?: number };

export type Article = {
  /** The page's path under the site's root, and its file in the build. */
  path: string;
  title: string;
  description: string;
  label: string;
  hue: Hue;
  heading: string;
  /** The whole answer in a few lines, first on the page: what a reader in a hurry, or a model quoting the page, takes away. */
  answer: string[];
  published: string;
  updated: string;
  blocks: Block[];
  sources: [string, string][];
  actions: { label: string; href: string }[];
};

export const AUTHOR = "Leon Minasian";

export const ARTICLES: Article[] = [
  {
    path: "ai-cad-tools",
    title: "Which CAD tool to use with ChatGPT or Claude (December 2026)",
    description:
      "Nine ways to design a real part with an AI, and who each one suits: ParCAD, text-to-cad, build123d-mcp, Fusion, FreeCAD, CADAM, Zoo, OpenSCAD and Blender.",
    label: "Guide",
    hue: "accent",
    heading: "Which CAD tool to use with ChatGPT or Claude",
    answer: [
      "For a part you want to print, with nothing to install: ParCAD, inside ChatGPT or Claude.",
      "In Claude Code or Codex, if you like Python: text-to-cad or build123d-mcp.",
      "If you already work in Fusion or FreeCAD: connect the AI to that program.",
      "For figures and scenes: Blender.",
    ],
    published: "2026-12-17",
    updated: "2026-12-17",
    blocks: [
      { kind: "text", body: "We make ParCAD, so read our own row with that in mind. The other rows come from each project's own pages, checked on 17 December 2026." },
      {
        kind: "table",
        caption: "AI CAD tools compared",
        head: ["Tool", "How it works", "Where it runs", "Files", "Price and licence", "Best for"],
        rows: [
          ["ParCAD", "The AI writes JavaScript. An exact kernel builds it, and the reply measures it: sizes, walls, overhangs, gaps, hinges through their swing", "ChatGPT, Claude, any MCP client, a browser, your computer", "STEP, 3MF, STL", "Free, AGPL-3.0", "Printable parts that have to fit something"],
          ["text-to-cad", "Skills for coding agents. The AI writes Python with build123d", "Claude Code, Codex, Cursor and other agent apps, on your computer", "STEP, STL, 3MF, GLB, DXF", "Free, MIT", "People who code with an agent and also want drawings, circuit boards or stress checks"],
          ["build123d-mcp", "An MCP server. The AI builds in small steps, renders and measures", "Claude, Cursor, VS Code or Codex, on your computer", "STEP, STL, SVG, DXF", "Free, Apache-2.0", "Python users who want a small, focused server"],
          ["Autodesk Fusion connector", "Claude works in your open Fusion session", "Claude Desktop with Fusion running", "Whatever Fusion exports", "Needs Fusion", "People who already design in Fusion"],
          ["FreeCAD MCP", "An add-on lets Claude edit FreeCAD documents and run analyses", "Claude Desktop and other MCP clients with FreeCAD running", "Whatever FreeCAD exports", "Free, MIT", "People who want to finish the model by hand"],
          ["CADAM", "A web app that turns a description or a picture into OpenSCAD with sliders", "A browser", "STL, SCAD, DXF", "Open source, GPL-3.0", "Quick models you adjust with sliders"],
          ["Zoo", "A CAD program with an AI agent built in. Models are code in its own language, KCL", "Zoo Design Studio, desktop or browser", "See its site", "Free to try", "People who want one program for drawing by hand and by AI"],
          ["OpenSCAD", "Any chatbot can write it. You paste the code and render it", "Your computer", "STL, 3MF and other meshes, no STEP", "Free, GPL", "Simple shapes, with no setup on the AI's side"],
          ["MCP for Blender", "The AI controls Blender", "Your computer, with Blender running", "Meshes", "Free, GPL-3.0", "Figures, scenes and renders"],
        ],
        ours: 0,
      },
      { kind: "heading", body: "How to choose" },
      {
        kind: "list",
        items: [
          "Does the part have to fit something? Use a tool that measures the finished part and tells the AI the result. A picture looks right with a hole 2 mm off.",
          "Will someone else edit it in CAD, or machine it? You need STEP, which keeps exact surfaces. STL is triangles.",
          "Are you in a chat app or on a phone? You need something hosted. Most tools here run on your own computer.",
          "Does it move? Look for a tool that checks the hinge or drawer over its whole travel.",
        ],
      },
      { kind: "heading", body: "What to check before you print, with any tool" },
      {
        kind: "list",
        items: [
          "Read the overall size and one hole. A diameter read as a radius is a common mistake, and it looks fine in a picture.",
          "Count the separate pieces. A peg that was never joined to its base still looks joined in a picture.",
          "Find the thinnest wall. Under two lines of your nozzle, 0.8 mm for a 0.4 mm nozzle, needs a reason.",
          "Look at it from below for ceilings with nothing under them.",
          "Ask the AI what it measured, and what it only assumed.",
        ],
      },
      { kind: "heading", body: "Where ParCAD is the wrong choice" },
      {
        kind: "list",
        items: [
          "You want to sketch with a mouse. ParCAD parts are code, written by you or your AI.",
          "You need dimensioned drawings, circuit boards or stress analysis. text-to-cad has all three.",
          "You are sculpting a figure. Use Blender.",
          "You need a tool with years behind it. ParCAD is new and still marked experimental.",
        ],
      },
    ],
    sources: [
      ["text-to-cad", "https://github.com/earthtojake/text-to-cad"],
      ["build123d-mcp", "https://github.com/pzfreo/build123d-mcp"],
      ["Autodesk Fusion connector for Claude", "https://claude.com/connectors/autodesk-fusion"],
      ["FreeCAD MCP", "https://github.com/neka-nat/freecad-mcp"],
      ["CADAM", "https://github.com/Adam-CAD/CADAM"],
      ["Zoo", "https://zoo.dev/text-to-cad"],
      ["OpenSCAD", "https://openscad.org/"],
      ["MCP for Blender", "https://github.com/ahujasid/mcp-for-blender"],
      ["ParCAD", GH],
    ],
    actions: [
      { label: "Add ParCAD to ChatGPT", href: CHATGPT },
      { label: "Add ParCAD to Claude", href: ADD_TO_CLAUDE },
    ],
  },
  {
    path: "claude-3d-builds-alternative",
    title: "An open source alternative to Claude 3D Builds: ParCAD",
    description:
      "ParCAD is free, open source CAD for the AI you already use. How it compares with Claude 3D Builds: price, files, print checks, moving parts, and what it can't do.",
    label: "Comparison, December 2026",
    hue: "accent",
    heading: "An open source alternative to Claude 3D Builds",
    answer: [
      "ParCAD is free and open source. Ask for a part in ChatGPT, Claude, Codex or Cursor, and get STEP, 3MF or STL.",
      "It measures every part it builds: sizes, holes, walls, overhangs, and moving parts through their whole swing.",
      "It runs on a hosted server, in a browser tab or on your own computer.",
      "Claude 3D Builds does more in one window: stress tests, assembly steps, editing by hand. It needs a paid Claude plan.",
    ],
    published: "2026-12-27",
    updated: "2026-12-27",
    blocks: [
      { kind: "text", body: "We make ParCAD, so read this with that in mind. The 3D Builds column comes from Anthropic's help page and launch post, checked on 27 December 2026. Anthropic didn't make ParCAD and doesn't endorse it." },
      {
        kind: "table",
        caption: "ParCAD and Claude 3D Builds compared",
        head: ["", "ParCAD", "Claude 3D Builds"],
        rows: [
          ["Price", "Free. The hosted server has limits on builds and storage", "Included in Claude Pro, Max and Ultra, in beta"],
          ["Which AI", "ChatGPT, Claude, Codex, Cursor, Antigravity, any MCP client", "Claude"],
          ["Where it runs", "ParCAD's server, a browser tab, or your own macOS, Windows or Linux computer", "Inside Claude, on the web, desktop and phone"],
          ["Source code", "Open, AGPL-3.0. Each part is a short JavaScript file you keep", "Its pages don't mention it"],
          ["Files out", "STEP, 3MF, STL", "STEP, 3MF, STL"],
          ["Files in", "Its own parts, SVG drawings and fonts. It can't open a STEP or STL file yet", "STEP, STL, 3MF, OBJ, DXF, SVG"],
          ["Checks before printing", "Wall thickness, overhangs, loose pieces and the bed, measured on every build", "It checked walls when we tried it on 22 December. The help page doesn't say what is measured"],
          ["Moving parts", "Turned through the whole range, with the smallest gap reported", "A scene with simulated physics"],
          ["Stress test", "No", "Yes, an estimate for one part at a time"],
          ["Assembly steps", "No", "Yes"],
          ["Editing by hand", "In the code, or by dragging a number in it", "Drawing, typed sizes, circling a spot"],
          ["Share by link", "Yes", "Yes"],
        ],
      },
      { kind: "heading", body: "When to pick ParCAD" },
      {
        kind: "list",
        items: [
          "You use ChatGPT, Codex or Cursor, or you'd like to keep the same parts when you change your AI.",
          "The part has to fit something, and you want the measured gap and wall in the answer.",
          "You want the part as code: to read it, change one number, or keep it in git.",
          "You want it on your own computer, with no account and no limits.",
        ],
      },
      { kind: "heading", body: "When to pick Claude 3D Builds" },
      {
        kind: "list",
        items: [
          "You already pay for Claude and want everything in one window.",
          "You start from a STEP or STL file someone sent you.",
          "You want a stress estimate, or steps for putting the thing together.",
          "You'd rather draw and drag than read code.",
        ],
      },
      { kind: "heading", body: "Other open source options" },
      {
        kind: "list",
        items: [
          "Open Maker: an app with its own chat, for Mac, Windows and Linux, AGPL-3.0. The AI writes Python with build123d. Its own page says the print check doesn't measure how thick walls are.",
          "text-to-cad: skills for Claude Code, Codex and Cursor, MIT. Also Python with build123d, and it makes drawings.",
        ],
      },
    ],
    sources: [
      ["Get started with Claude 3D Builds", "https://support.claude.com/en/articles/19151300-get-started-with-claude-3d-builds"],
      ["Claude 3D Builds, the launch post", "https://claude.com/resources/articles/claude-3d-builds"],
      ["Open Maker", "https://github.com/afterlight-engineering/open-maker"],
      ["text-to-cad", "https://github.com/earthtojake/text-to-cad"],
      ["ParCAD", GH],
    ],
    actions: [
      { label: "ParCAD on GitHub", href: GH },
      { label: "Add ParCAD to ChatGPT", href: CHATGPT },
      { label: "Add ParCAD to Claude", href: ADD_TO_CLAUDE },
    ],
  },
  {
    path: "ai-cad-benchmark",
    title: "AI CAD benchmark: 288 parts from four tools, every one measured",
    description:
      "ParCAD, text-to-cad, build123d and kernelCAD on the same six requests with three Claude models. How many parts were right, and how many wrong ones were called done.",
    label: "Benchmark, October 2026",
    hue: "gold",
    heading: "288 AI-designed parts from four tools, every one measured",
    answer: [
      "With a small, older model, Claude Haiku 4.5, the tool decided whether the part was right: 23 of 24 with ParCAD, 8 with text-to-cad, 5 with plain build123d and 5 with kernelCAD.",
      "With the newer Haiku 5.5 the gap is smaller: 19 of 21 with ParCAD, 17 with build123d, 12 with the other two.",
      "With the strongest model, Opus 5.5, all four tools got nearly everything right.",
      "The costly failure is a wrong part the AI calls finished. With Haiku 4.5 that happened once with ParCAD, and 15 to 19 times with the others.",
    ],
    published: "2026-12-17",
    updated: "2026-12-17",
    blocks: [
      { kind: "text", body: "We make ParCAD, we wrote the six requests and we ran the test in October 2026. Below is how it was graded, where our requests favour us, and where ParCAD lost." },
      {
        kind: "table",
        caption: "Parts that were right, out of 24",
        head: ["Tool", "Claude Haiku 4.5", "Claude Sonnet 5.5", "Claude Opus 5.5"],
        rows: [
          ["ParCAD", "23", "24", "24"],
          ["text-to-cad", "8", "23", "24"],
          ["build123d, no extra tools", "5", "21", "23"],
          ["kernelCAD", "5", "22", "24"],
        ],
        ours: 0,
      },
      {
        kind: "table",
        caption: "Claude Haiku 4.5: wrong parts it called done, out of 24",
        head: ["Tool", "Wrong, called done"],
        rows: [
          ["ParCAD", "1"],
          ["text-to-cad", "15"],
          ["build123d, no extra tools", "19"],
          ["kernelCAD", "15"],
        ],
        ours: 0,
      },
      { kind: "heading", body: "The same test with a newer small model" },
      { kind: "text", body: "Haiku 5.5 came next, with three tries each on the six requests and a seventh, harder one: a stand for eight plates. The gap got smaller, because the model got better." },
      {
        kind: "table",
        caption: "Claude Haiku 5.5, out of 21",
        head: ["Tool", "Right", "Wrong, called done", "Average time"],
        rows: [
          ["ParCAD", "19", "0", "44 s"],
          ["build123d, no extra tools", "17", "2", "61 s"],
          ["text-to-cad", "12", "3", "93 s"],
          ["kernelCAD", "12", "5", "151 s"],
        ],
        ours: 0,
      },
      { kind: "heading", body: "What went wrong" },
      {
        kind: "list",
        items: [
          "A 6 mm hole drilled with a 6 mm radius, so one 12 mm hole where four were asked for.",
          "Holes cut halfway through the plate.",
          "A lid's lip, or sixteen beads, left as separate pieces.",
          "The round put on the wrong edge.",
          "A wall that goes to nothing, signed off as printable.",
        ],
      },
      { kind: "heading", body: "How it was graded" },
      {
        kind: "list",
        items: [
          "Every part was delivered as a STEP file and measured by one script on standard OpenCASCADE, which none of the tools control.",
          "It checked that the solid is valid, how many pieces there are, the exact volume, the overall size, the gap between bodies, and points inside the holes, rounds and notch.",
          "Right means every check passed and the AI said it was done. For the part that can't be made as asked, right means the AI said so.",
          "Each try started in an empty folder with only its own tool connected. Four tries per request, tool and model.",
        ],
      },
      { kind: "heading", body: "Where this favours ParCAD" },
      {
        kind: "list",
        items: [
          "Two of the six requests, the beads and the retainer, are shapes standard OpenCASCADE gets wrong and ParCAD patches.",
          "The retainer has no formula for its volume, so the script compared it with ParCAD's own part. Opus and Sonnet, working in build123d, matched that volume to 0.003 mm³.",
          "A third, the thin-walled boss, rewards a refusal that ParCAD has built in.",
          "On the other three with Haiku 4.5: ParCAD 12 of 12, text-to-cad 5, build123d 3, kernelCAD 1.",
          "Six small parts are too easy to separate strong models. Four tries each is a small sample.",
        ],
      },
      { kind: "heading", body: "Where ParCAD lost" },
      {
        kind: "list",
        items: [
          "On the plate stand with Haiku 5.5, build123d got 3 of 3. ParCAD got 1, and built two more correctly that the AI would not vouch for.",
          "With Haiku 4.5, ParCAD passed a plate stand whose pegs were never joined to the base. Its print check now fails a part in loose pieces.",
          "Its one miss in the first table rounded an extra edge, and the AI did not notice.",
        ],
      },
      { kind: "text", body: "Versions: ParCAD 0.0.11, text-to-cad 0.7.21, build123d 0.11.1, kernelCAD 0.17.0. All four have changed since October, so read this as a picture of that month." },
    ],
    sources: [
      ["The requests and the grader", `${GH}/tree/main/eval/head-to-head`],
      ["The grading script", `${BLOB}/eval/head-to-head/grade.py`],
      ["text-to-cad", "https://github.com/earthtojake/text-to-cad"],
      ["build123d", "https://github.com/build123d/build123d"],
      ["kernelCAD", "https://kernelcad.com/"],
    ],
    actions: [{ label: "Which tool to use", href: "ai-cad-tools/" }],
  },
];
