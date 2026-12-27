// A headless Chrome of our own for the picture scripts: one page, driven over the DevTools protocol.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
/** A reply later than this is a Chrome that hung, which it does now and then. */
const REPLY_MS = 60_000;

export interface Page {
  send(method: string, params?: object): Promise<any>;
  /** The value of an expression in the page, promises awaited. */
  run(expression: string): Promise<any>;
  png(): Promise<Uint8Array>;
}

/** Open a page `width` × `height`, hand it to `use`, and leave no Chrome behind however that ends. */
export async function withPage<T>(width: number, height: number, scale: number, use: (page: Page) => Promise<T>): Promise<T> {
  const profile = mkdtempSync(join(tmpdir(), "parcad-chrome-"));
  const port = 9400 + Math.floor(Math.random() * 500);
  const chrome = Bun.spawn(
    [CHROME, "--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--use-angle=metal", "--hide-scrollbars", `--window-size=${width},${height}`, "about:blank"],
    { stdout: "ignore", stderr: "ignore" },
  );
  try {
    const { page, close } = await connect(port);
    await page.send("Page.enable");
    await page.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: scale, mobile: false });
    // The pictures are in English, and the chat viewer speaks the browser's language: this machine's, unless told.
    await page.send("Emulation.setUserAgentOverride", { userAgent: await page.run("navigator.userAgent"), acceptLanguage: "en-US" });
    const result = await use(page);
    close();
    return result;
  } finally {
    chrome.kill(9);
    await chrome.exited;
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
}

async function connect(port: number): Promise<{ page: Page; close: () => void }> {
  let target: { webSocketDebuggerUrl: string } | undefined;
  for (let tries = 0; tries < 60 && !target; tries++) {
    await Bun.sleep(200);
    const targets = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json()).catch(() => []);
    target = targets.find((t: { type: string }) => t.type === "page");
  }
  if (!target) throw new Error(`Chrome did not answer on ${port}: set CHROME to its binary`);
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
    new Promise<any>((done, fail) => {
      last += 1;
      const late = setTimeout(() => fail(new Error(`Chrome did not answer ${method}: run it again`)), REPLY_MS);
      waiting.set(last, (reply) => {
        clearTimeout(late);
        done(reply);
      });
      socket.send(JSON.stringify({ id: last, method, params }));
    });
  const run = async (expression: string) => {
    const reply = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (reply.result?.exceptionDetails) throw new Error(JSON.stringify(reply.result.exceptionDetails).slice(0, 600));
    return reply.result?.result?.value;
  };
  const png = async () => Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64");
  return { page: { send, run, png }, close: () => socket.close() };
}
