/**
 * A part's script, run where it reaches nothing of the page.
 *
 * A page signed in to an account holds the sign-in, and a part copied from a
 * public link is a stranger's script. So there it runs in a worker of an empty
 * frame: a sandbox with an origin of its own, which has none of the page's
 * storage, under a policy that lets nothing be loaded or sent. The worker is
 * the frame's, so that a script cannot navigate either, and a loop that never
 * ends is stopped instead of holding the page. One part gets one frame: what a
 * script did to it is gone before another part's source comes in.
 * docs/notes/share-a-part/README.md, "A stranger's script".
 */

import code from "./part-apart.worker.ts?worker&url";
import type { RunReply, RunRequest } from "./part-run";

/** What the host gives a script too (docs/HOSTING.md, "Limits"). */
const RUN_MS = 30_000;
const START_MS = 15_000;

const POLICY = "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; worker-src blob:";
/** Takes the worker's code and the port it answers on, and hands both on. A module worker does not start in a sandbox, and the built one is a single file. */
const FRAME =
  `<!doctype html><meta http-equiv="Content-Security-Policy" content="${POLICY}"><script>` +
  `addEventListener("message", ({ data, ports }) => {` +
  ` const url = URL.createObjectURL(new Blob([data], { type: "text/javascript" }));` +
  ` new Worker(url).postMessage(null, ports);` +
  `}, { once: true });</script>`;

interface Apart {
  part: string | undefined;
  run(request: RunRequest): Promise<RunReply>;
  close(): void;
}

let open: Apart | undefined;
let script: Promise<string> | undefined;

/** Run `request`, a build of `part`, the open part's path. */
export async function runApart(part: string | undefined, request: RunRequest): Promise<RunReply> {
  if (open?.part !== part) {
    open?.close();
    open = undefined;
  }
  script ??= fetch(code).then((answer) => {
    if (!answer.ok) throw new Error(`${code} answered ${answer.status}`);
    return answer.text();
  });
  script.catch(() => (script = undefined));
  const text = await script;
  if (open?.part !== part || !open) open = start(part, text);
  return open.run(request);
}

function start(part: string | undefined, text: string): Apart {
  const { port1: port, port2: theirs } = new MessageChannel();
  const frame = document.createElement("iframe");
  frame.sandbox.add("allow-scripts");
  frame.hidden = true;
  frame.srcdoc = FRAME;
  const waiting = new Map<number, (reply: RunReply) => void>();
  let ready: () => void;
  const started = new Promise<void>((resolve) => (ready = resolve));
  port.onmessage = ({ data }: MessageEvent<"ready" | { id: number; reply: RunReply }>) => {
    if (data === "ready") return ready();
    waiting.get(data.id)?.(data.reply);
    waiting.delete(data.id);
  };
  frame.addEventListener("load", () => frame.contentWindow?.postMessage(text, "*", [theirs]), { once: true });
  document.body.append(frame);

  let runs = 0;
  const apart: Apart = {
    part,
    async run(request) {
      await within(START_MS, started, "this browser did not start the part's script: reload the page, or open the part in another browser");
      const id = ++runs;
      const reply = new Promise<RunReply>((resolve) => waiting.set(id, resolve));
      port.postMessage({ id, request });
      return within(RUN_MS, reply, `the script ran for ${RUN_MS / 1000} s without finishing, and was stopped: look for a loop that never ends`);
    },
    close() {
      port.close();
      frame.remove();
    },
  };
  /** Past its time the frame goes with whatever it is still running. */
  async function within<T>(ms: number, work: Promise<T>, otherwise: string): Promise<T> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<never>((_, reject) => {
      timer = setTimeout(() => {
        apart.close();
        if (open === apart) open = undefined;
        reject(new Error(otherwise));
      }, ms);
    });
    return Promise.race([work, late]).finally(() => clearTimeout(timer));
  }
  return apart;
}
