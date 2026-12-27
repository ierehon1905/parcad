/** The worker `part-apart.ts` runs a part's script in: a port in, the reply back on it. */

import { runPart, type RunRequest } from "./part-run";

addEventListener(
  "message",
  ({ ports: [port] }) => {
    port.onmessage = ({ data }: MessageEvent<{ id: number; request: RunRequest }>) => {
      port.postMessage({ id: data.id, reply: runPart(data.request) });
    };
    port.postMessage("ready");
  },
  { once: true },
);
