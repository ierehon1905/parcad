import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

/** Called by the 3D viewer's own page. Pi doesn't read the mark that keeps them from a model. */
const PAGE_ONLY_TOOLS = {
  parts_page: "hidden",
  view_part: "hidden",
  watch_part: "hidden",
} as const;

/** Pi gives up after 60 s; the hosted server may queue, run the script and build for 110 s. */
const REQUEST_TIMEOUT_S = 180;

export default function parcad(pi: ExtensionAPI) {
  if (typeof pi.registerMcpServer !== "function") {
    throw new Error("pi-parcad needs Pi 0.99 or later, the first with MCP support. Update Pi and start it again.");
  }
  pi.registerMcpServer("parcad", {
    url: "https://mcp.parcad.dev/mcp",
    description:
      "ParCAD: design, measure and check physical parts for 3D printing and machining, and export 3MF, STEP or STL",
    timeout: REQUEST_TIMEOUT_S,
    toolExposure: PAGE_ONLY_TOOLS,
  });
}
