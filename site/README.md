# The ParCAD landing page

The front page, and one page each for a reader who came for
[ChatGPT](https://parcad.dev/chatgpt/), [Claude](https://parcad.dev/claude/) or
[3D printing](https://parcad.dev/3d-printing/). React Router in SPA mode with
Tailwind v4, and three.js for the viewport in "Under the hood", imported only
once the page has painted.

Every word is in `app/content.ts`. A page of the second kind is one entry in
`GUIDES`, a route file beside `app/routes/chatgpt.tsx`, a line in `routes.ts`
and its path in `react-router.config.ts`'s `prerender`; the sitemap, `llms.txt`,
the footer and the links between the pages follow from the entry. Give a page a
question of its own to answer: two pages on one question compete in search.

Two more pages answer questions people put to an AI:
[which CAD tool to use](https://parcad.dev/ai-cad-tools/) and
[the benchmark](https://parcad.dev/ai-cad-benchmark/). They are entries in
`app/articles.ts`, each opening on its short answer and also written as Markdown.
A row about somebody else's tool comes from that project's own page, with the
date it was checked; the benchmark's requests and grader are in
`eval/head-to-head/`. After a deploy, `./indexnow.sh` tells Bing what changed.

```bash
bun install --frozen-lockfile
bun run dev          # http://localhost:5173
bun run build        # build/client, static
bun run typecheck
bun run test         # the text colours against their backgrounds; the build runs it too
```

## Readable and usable by everyone

The page is held to the numbers of WCAG 2.2 level AA. Say so nowhere on the page:
no one has gone through it with a real screen reader.

- A text colour has a contrast of at least 4.5 on each background in `app/app.css`,
  the lightest included. `test/contrast.test.ts` holds that, and the three levels
  of text apart. Never thin a text colour with an opacity: `text-ink-faint/60` is
  a fourth, unmeasured grey.
- What moves by itself has a `PauseButton`, and with reduced motion it waits.
- What a mouse does, the keyboard does: the arrow keys change the tab and turn the part.
- A box that scrolls by itself is a `SideScroll`.
- `scroll-padding-top` in `app/app.css` is what keeps a section, or a link reached
  by Tab, out from under the fixed header.

## For models

`bun run build` ends with `llms.ts`, which writes beside the page:
[`llms.txt`](https://llmstxt.org), the page as `index.html.md`, every
`read_docs` topic as `docs/<topic>.md`, all of it in `llms-full.txt`, and
`sitemap.xml`, which lists only the pages a person lands on. The page's words come from `app/content.ts` and the topics from
`cargo run -p parcad-host --example docs_pages`, the same Rust that serves the
tool, so the build needs the Rust toolchain. It also writes `robots.txt`, which
names the sitemap; parcad.dev's root is this page, so crawlers find both.

## Deploying

`.github/workflows/web.yml` builds every push to `main`, and called by a release or dispatched by hand, publishes this page at <https://parcad.dev/> and
ParCAD web at <https://parcad.dev/app/>, together, as one Cloudflare Worker of
static files: `layout.sh` lays them out in `dist/`, and `wrangler.toml` deploys
that and routes `parcad.dev/*` to it. To check a layout by hand:

```bash
bun run build                       # and ParCAD web: web/README.md, "The site"
./layout.sh build/client ../app/dist-web dist
bun x wrangler dev                  # http://localhost:8787, served as parcad.dev serves it
```

`layout.sh` also writes `/.well-known/security.txt`, where to report a
vulnerability, good for 300 days from that build (`tools/security-txt.ts`, which
the edge uses too). The deploy refuses a `dist/` without it.

parcad.dev's DNS record and the hosted server's tunnel are OpenTofu in a private
repository; the record exists only so that the route has a proxied hostname to
match. The favicons at the root are load-bearing: claude.ai draws the hosted
connector's mark from Google's favicon service for parcad.dev
(docs/HOSTING.md, "The connector's icon"), so they stay at these paths.
`tools/make-icons.sh` writes them.

The site was on GitHub Pages at `ierehon1905.github.io/parcad/` until 2026-11.
The workflow's last job keeps `moved.html` there as every page, which sends
each old address to the same path here.

## Where every picture and number came from

Nothing on the page is drawn by hand: every part was built by ParCAD, and every
number is one it measured.

| file | how it was made |
|---|---|
| `public/renders/<example>.webp`, the gallery | `pictures/shoot.ts`: the meshes `export_part` wrote, one STL per body, drawn in headless Chrome. `pictures/parts.ts` holds the colours and where each body sits; the jar's cap is raised 26 mm to show the thread |
| `renders/hole-coupon.webp` | the same, from `eval/scripts/hole-coupon.js` |
| `public/media/vase-loop.mp4` | cut from the film, rendered in Blender from the meshes ParCAD built. `evaluate_part` on the first vase: 8661.638 mm² facing down under 45° from the bed; on the redrawn one: 0, `passed`. The red is drawn in Blender by the same 45° rule |
| `public/media/chatgpt-knob.mp4` | one live take of ParCAD in ChatGPT, its waits cut |
| `public/listing/*.png` | `pictures/listing/shoot.ts`: the chat viewer itself at 2x. See "The pictures on the directory cards" |
| `media/split-for-print.mp4` | drawn from the meshes of the stem before and after the split; every bubble is quoted from one session |
| `media/latch.mp4` | a recorded Claude session, its waits cut |
| `media/versions.mp4`, `media/code-to-part.mp4` | the app's own window, frame by frame |
| `public/parts/*.stl` | `export_part`, `format: "stl"`; `bracket.stl` is the README's short bracket, not `examples/bracket.js` |
| `renders/bracket-regions.webp` | `evaluate_part`, `views: ["iso"]`, `regions: true` |
| `renders/manifold-section.webp` | the same, `section: { axis: "y" }` |
| `renders/features.webp`, `agent-view.webp` | `docs/images/*.png` |
| `public/og.png`, the link preview | `./og-card.sh`, from `pictures/desk-knob.jpg`; rerun it, never edit the PNG |
| the logo on a shared part's picture, `crates/parcad-host/src/service/link-mark.png` | `bun pictures/link-mark.ts`; rerun it, never edit the PNG |

Each clip has a still beside it under the same name, shown until it plays. To
redraw the gallery, export each body from a running ParCAD to
`<example>[-<body>].stl` in one folder, then:

```bash
bun pictures/shoot.ts <that folder> /tmp/gallery
for f in /tmp/gallery/*.png; do cwebp -q 84 "$f" -o public/renders/$(basename "${f%.png}").webp; done
```

The readouts and gallery figures in `app/content.ts` are the `measured` block
of the tools' own replies, and the refusal text is a real one: the README
bracket with `.expect({ count: 3 })`. When an example or the kernel changes,
redraw the picture and copy the new numbers: a stale figure here is the same
defect as a stale graph in `examples/`.

## The pictures on the directory cards

Claude's directory shows screenshots of the chat viewer on ParCAD's card, each
with the request it answers, and takes them as addresses on parcad.dev.
`pictures/listing/pictures.ts` is the one list: the request, the part, what the
picture is there to show, how the viewer stood, and which card shows which.

An address never changes what it shows, because a directory approves a picture
at its address. The file is named by a hash of itself, a new picture gets a new
name, and the old file stays until the card that shows it is replaced.

To add or change one:

1. Edit `pictures.ts`. A new part goes in `pictures/listing/parts/`, built by an
   agent from the very words of the request.
2. `PARCAD=target/release/parcad bun pictures/listing/shoot.ts <name>` takes it
   and writes its address in `addresses.json`. Look at it at full size: a piece
   standing crooked on the bed shows there and not in a thumbnail.
3. `bun pictures/listing/card.ts claude` checks the set against what the
   directory takes and prints the addresses and requests for the form. The
   site's build runs the same check.
4. Deploy the site, open each address, then send the form.
5. When the directory has approved the new card, delete the files `card.ts`
   says are kept for the old one.

The list of parts also shows a part whose script is not published here: set
`PARCAD_PRIVATE_PARTS` to the folder that has it. Another directory is another
entry in `CARDS`.
