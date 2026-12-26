// Take the pictures for the directory cards from the viewer people see in a chat:
//
//     PARCAD=target/release/parcad bun pictures/listing/shoot.ts [name …]
//
// PARCAD is a built `parcad` with its worker, and `parcad-photo-gpu` for the Photo tab, beside it.
// It is run on folders of its own, never on anyone's parts.
import { existsSync, mkdirSync, mkdtempSync, copyFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { withPage, type Page } from "../chrome";
import { keep, PUBLIC } from "./addresses";
import { startChat } from "./chat";
import { PICTURES, PRIVATE_SHELF, SHELF, type Step } from "./pictures";

const SCALE = 2;
const HOST_PORT = 4900 + Math.floor(Math.random() * 90);
/** After a step, for the part to come to rest. */
const REST_MS = 900;

const names = process.argv.slice(2);
const wanted = PICTURES.filter((picture) => !names.length || names.includes(picture.name));
if (!wanted.length) throw new Error(`no such picture: ${PICTURES.map((p) => p.name).join(", ")}`);
const parcad = resolve(process.env.PARCAD ?? join(import.meta.dir, "../../../target/release/parcad"));
if (!existsSync(parcad)) throw new Error(`no parcad at ${parcad}: set PARCAD to a built one`);
const privateParts = process.env.PARCAD_PRIVATE_PARTS;
if (!privateParts && wanted.some((picture) => !picture.part)) {
  throw new Error(`the list shows ${Object.keys(PRIVATE_SHELF).join(", ")}: set PARCAD_PRIVATE_PARTS to the folder with ${Object.values(PRIVATE_SHELF).join(", ")}`);
}

const work = mkdtempSync(join(tmpdir(), "parcad-listing-"));
const shelf = join(work, "parts");
const shelve = (title: string, script: string) => {
  mkdirSync(join(shelf, `${title}.parcad`), { recursive: true });
  copyFileSync(script, join(shelf, `${title}.parcad`, "part.js"));
};
for (const [title, script] of Object.entries(SHELF)) shelve(title, join(import.meta.dir, script));
if (privateParts) for (const [title, script] of Object.entries(PRIVATE_SHELF)) shelve(title, join(privateParts, script));
mkdirSync(join(work, "seed"));
mkdirSync(PUBLIC, { recursive: true });

const host = Bun.spawn([parcad, "serve", "--port", String(HOST_PORT)], {
  env: { ...process.env, PARCAD_PROJECTS_DIR: shelf, PARCAD_SEED_DIR: join(work, "seed"), PARCAD_HTTP_PORT: String(HOST_PORT) },
  stdout: "ignore",
  stderr: "ignore",
});
try {
  await answering(`http://127.0.0.1:${HOST_PORT}/api/health`);
  const chat = await startChat(`http://127.0.0.1:${HOST_PORT}/mcp`);
  for (const { name, part, size, steps } of wanted) {
    const [width, height] = size;
    const png = await withPage(width, height, SCALE, async (page) => {
      await page.send("Page.navigate", { url: chat.address(part, width, height) });
      while (!(await page.run("Boolean(window.answered)"))) await Bun.sleep(200);
      await Bun.sleep(2500);
      for (const step of steps) await take(page, step, width, height);
      await mouse(page, "mouseMoved", width / 2, height - 12); // off the part, which lights up under a pointer
      await Bun.sleep(REST_MS);
      return page.png();
    });
    console.log(keep(name, png));
  }
  chat.stop();
} finally {
  host.kill();
  await host.exited;
  rmSync(work, { recursive: true, force: true });
}

async function take(page: Page, step: Step, width: number, height: number) {
  if ("wait" in step) return Bun.sleep(step.wait);
  if ("press" in step) {
    const found = await page.run(`(() => {
      const buttons = [...viewer.contentDocument.querySelectorAll("button, [role=tab], [role=radio]")];
      const button = buttons.find((b) => b.textContent.trim() === ${JSON.stringify(step.press)});
      button?.click();
      return Boolean(button);
    })()`);
    if (!found) throw new Error(`the viewer has no button "${step.press}"`);
  }
  if ("section" in step) {
    // React hears a value only through the element's own setter.
    const found = await page.run(`(() => {
      const range = viewer.contentDocument.querySelector("input[type=range]");
      if (!range) return false;
      Object.getOwnPropertyDescriptor(viewer.contentWindow.HTMLInputElement.prototype, "value").set.call(range, ${step.section});
      range.dispatchEvent(new viewer.contentWindow.Event("input", { bubbles: true }));
      return true;
    })()`);
    if (!found) throw new Error("the viewer has no section slider: press an axis first");
  }
  if ("drag" in step) await stroke(page, step.drag, "left", 1);
  if ("pan" in step) await stroke(page, step.pan, "right", 2);
  if ("zoom" in step) await page.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: width / 2, y: height / 2, deltaX: 0, deltaY: step.zoom });
  await Bun.sleep(REST_MS);
}

async function stroke(page: Page, [x0, y0, x1, y1]: [number, number, number, number], button: "left" | "right", buttons: number) {
  const moves = 12;
  await mouse(page, "mousePressed", x0, y0, button, buttons);
  for (let i = 1; i <= moves; i++) await mouse(page, "mouseMoved", x0 + ((x1 - x0) * i) / moves, y0 + ((y1 - y0) * i) / moves, button, buttons);
  await mouse(page, "mouseReleased", x1, y1, button, 0);
}

function mouse(page: Page, type: string, x: number, y: number, button = "none", buttons = 0) {
  return page.send("Input.dispatchMouseEvent", { type, x, y, button, buttons, clickCount: type === "mouseMoved" ? 0 : 1 });
}

async function answering(url: string) {
  for (let tries = 0; tries < 60; tries++) {
    if (await fetch(url).then((r) => r.ok).catch(() => false)) return;
    await Bun.sleep(250);
  }
  throw new Error(`${parcad} did not answer on ${HOST_PORT}`);
}
