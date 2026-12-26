// Redraw the gallery from exported meshes, in headless Chrome:
//
//     bun pictures/shoot.ts <folder of STLs> <folder to write PNGs in> [file …]
//
// The STLs are export_part's own, one per body, named <example>[-<body>].stl.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { withPage } from "./chrome";
import { PICTURES } from "./parts";

const PAGE_PORT = 4388;
const SIZE = 900;

const [stlArg, outArg, ...only] = process.argv.slice(2);
if (!stlArg || !outArg) throw new Error("usage: bun pictures/shoot.ts <folder of STLs> <folder to write PNGs in> [file …]");
const stls = resolve(stlArg);
const out = resolve(outArg);
mkdirSync(out, { recursive: true });

const work = mkdtempSync(join(tmpdir(), "parcad-pictures-"));
const built = await Bun.build({ entrypoints: [join(import.meta.dir, "scene.ts")], outdir: work, target: "browser" });
if (!built.success) throw new AggregateError(built.logs, "scene.ts does not build");

const server = Bun.serve({
  port: PAGE_PORT,
  hostname: "127.0.0.1",
  async fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === "/") return new Response(`<!doctype html><style>body{margin:0}</style><body><script type="module" src="/scene.js"></script>`, { headers: { "content-type": "text/html" } });
    const file = path.startsWith("/stl/") ? Bun.file(join(stls, path.slice(5))) : Bun.file(join(work, path));
    return (await file.exists()) ? new Response(file) : new Response(`no ${path}`, { status: 404 });
  },
});

try {
  await withPage(SIZE, SIZE, 1, async (page) => {
    await page.send("Page.navigate", { url: `http://127.0.0.1:${PAGE_PORT}/` });
    while (!(await page.run("typeof window.__draw === 'function'"))) await Bun.sleep(200);
    for (const picture of PICTURES) {
      if (only.length && !only.includes(picture.file)) continue;
      await page.run(`window.__draw(${JSON.stringify(picture)})`);
      await Bun.write(join(out, `${picture.file}.png`), await page.png());
      console.log(picture.file);
    }
  });
} finally {
  server.stop(true);
  rmSync(work, { recursive: true, force: true });
}
