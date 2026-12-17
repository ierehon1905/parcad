// Redraw the gallery from exported meshes, in headless Chrome:
//
//     bun pictures/shoot.ts <folder of STLs> <folder to write PNGs in> [file …]
//
// The STLs are export_part's own, one per body, named <example>[-<body>].stl.
import { spawn } from "bun";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { PICTURES } from "./parts";

const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const DEBUG_PORT = 9388;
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

const chrome = spawn(
  [CHROME, "--headless=new", `--remote-debugging-port=${DEBUG_PORT}`, `--user-data-dir=${join(work, "chrome")}`, "--no-first-run", "--use-angle=metal", "--hide-scrollbars", `--window-size=${SIZE},${SIZE}`, "about:blank"],
  { stdout: "ignore", stderr: "ignore" },
);

try {
  const page = await connect();
  await page.send("Page.enable");
  await page.send("Emulation.setDeviceMetricsOverride", { width: SIZE, height: SIZE, deviceScaleFactor: 1, mobile: false });
  await page.send("Page.navigate", { url: `http://127.0.0.1:${PAGE_PORT}/` });
  while (!(await page.run("typeof window.__draw === 'function'"))) await Bun.sleep(200);
  for (const picture of PICTURES) {
    if (only.length && !only.includes(picture.file)) continue;
    await page.run(`window.__draw(${JSON.stringify(picture)})`);
    const shot = await page.send("Page.captureScreenshot", { format: "png" });
    await Bun.write(join(out, `${picture.file}.png`), Buffer.from(shot.result.data, "base64"));
    console.log(picture.file);
  }
  page.close();
} finally {
  chrome.kill();
  await chrome.exited;
  server.stop(true);
  rmSync(work, { recursive: true, force: true });
}

async function connect() {
  let target: { webSocketDebuggerUrl: string } | undefined;
  for (let tries = 0; tries < 60 && !target; tries++) {
    await Bun.sleep(200);
    const targets = await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`).then((r) => r.json()).catch(() => []);
    target = targets.find((t: { type: string }) => t.type === "page");
  }
  if (!target) throw new Error(`Chrome did not answer on ${DEBUG_PORT}: set CHROME to its binary`);
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((open) => (socket.onopen = open));
  const waiting = new Map<number, (reply: any) => void>();
  let last = 0;
  socket.onmessage = (event) => {
    const reply = JSON.parse(String(event.data));
    waiting.get(reply.id)?.(reply);
    waiting.delete(reply.id);
  };
  const send = (method: string, params: object = {}) =>
    new Promise<any>((done) => {
      last += 1;
      waiting.set(last, done);
      socket.send(JSON.stringify({ id: last, method, params }));
    });
  const run = async (expression: string) => {
    const reply = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (reply.result?.exceptionDetails) throw new Error(JSON.stringify(reply.result.exceptionDetails).slice(0, 600));
    return reply.result?.result?.value;
  };
  return { send, run, close: () => socket.close() };
}
