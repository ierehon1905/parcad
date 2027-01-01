// Draw the logo and the name on the picture a messenger shows of a shared part:
//
//     bun pictures/link-mark.ts
//
// crates/parcad-host/src/service/card.rs lays it over the part, pixel for pixel. Rerun this; never edit the PNG.
import { join } from "node:path";
import { withPage } from "./chrome";

const SITE = join(import.meta.dir, "..");
const OUT = join(SITE, "../crates/parcad-host/src/service/link-mark.png");
const WIDTH = 254;
const HEIGHT = 72;

const base64 = async (path: string): Promise<string> => Buffer.from(await Bun.file(path).arrayBuffer()).toString("base64");
const logo = await base64(join(SITE, "public/favicon.svg"));
const geist = await base64(join(SITE, "../app/public/fonts/geist.woff2"));
// The ink is the top of the logo's own ground.
const html = `<!doctype html><style>
@font-face { font-family: Geist; src: url(data:font/woff2;base64,${geist}); font-weight: 100 900 }
body { margin: 0; display: flex; align-items: center; gap: 18px; font: 500 46px/72px Geist; letter-spacing: -0.02em; color: #1e222a }
img { width: 72px; height: 72px }
</style><img src="data:image/svg+xml;base64,${logo}"><span>ParCAD</span>`;

await withPage(WIDTH, HEIGHT, 1, async (page) => {
  await page.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  const { frameTree } = (await page.send("Page.getFrameTree")).result;
  await page.send("Page.setDocumentContent", { frameId: frameTree.frame.id, html });
  await page.run("Promise.all([document.fonts.load('500 46px Geist'), document.images[0].decode()]).then(() => null)");
  const right = await page.run("document.querySelector('span').getBoundingClientRect().right");
  if (right > WIDTH) throw new Error(`the name ends at ${right} and the picture at ${WIDTH}: make WIDTH larger`);
  await Bun.write(OUT, await page.png());
});
