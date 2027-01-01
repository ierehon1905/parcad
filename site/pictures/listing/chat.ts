// The chat around the viewer, as MCP Apps has it: a page that opens a part (or the list of parts), gives the viewer
// its result, and passes the viewer's own calls on to the host.

const VIEWER_URI = "ui://parcad/viewer/2";

export async function startChat(host: string) {
  const call = await connect(host);
  const server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    idleTimeout: 120,
    async fetch(request) {
      const url = new URL(request.url);
      if (url.pathname === "/call") {
        const { method, params } = (await request.json()) as { method: string; params: unknown };
        return Response.json(await call(method, params));
      }
      if (url.pathname === "/viewer") {
        const read = await call("resources/read", { uri: VIEWER_URI });
        if (!read.result) throw new Error(`the host has no ${VIEWER_URI}`);
        return html(read.result.contents[0].text);
      }
      return html(chatPage(url.searchParams.get("part"), Number(url.searchParams.get("w")), Number(url.searchParams.get("h"))));
    },
  });
  return {
    address: (part: string | undefined, width: number, height: number) =>
      `http://127.0.0.1:${server.port}/?w=${width}&h=${height}${part ? `&part=${encodeURIComponent(part)}` : ""}`,
    stop: () => server.stop(true),
  };
}

const html = (text: string) => new Response(text, { headers: { "content-type": "text/html; charset=utf-8" } });

async function connect(host: string) {
  let last = 0;
  let session = "";
  const call = async (method: string, params: unknown): Promise<any> => {
    last += 1;
    const headers: Record<string, string> = { "content-type": "application/json", accept: "application/json, text/event-stream" };
    if (session) headers["mcp-session-id"] = session;
    const reply = await fetch(host, { method: "POST", headers, body: JSON.stringify({ jsonrpc: "2.0", id: last, method, params }) });
    session = reply.headers.get("mcp-session-id") ?? session;
    const text = await reply.text();
    const json = text.startsWith("{") ? text : text.split("\n").find((line) => line.startsWith("data: {"))?.slice("data: ".length);
    return JSON.parse(json ?? "{}");
  };
  await call("initialize", {
    protocolVersion: "2025-06-18",
    capabilities: { extensions: { "io.modelcontextprotocol/ui": { mimeTypes: ["text/html;profile=mcp-app"] } } },
    clientInfo: { name: "parcad-listing-pictures", version: "1" },
  });
  return call;
}

function chatPage(part: string | null, width: number, height: number) {
  const tool = part ? { name: "open_project", arguments: { name: part } } : { name: "my_parts", arguments: {} };
  const context = {
    theme: "dark",
    displayMode: "inline",
    availableDisplayModes: ["inline", "fullscreen"],
    containerDimensions: { width, height },
    platform: "web",
  };
  return `<!doctype html><meta charset="utf-8">
<style>html, body { margin: 0; background: #1f1e1d } iframe { border: 0; display: block; width: ${width}px; height: ${height}px }</style>
<iframe id="viewer" src="/viewer"></iframe>
<script>
const tool = ${JSON.stringify(tool)};
const pass = async (method, params) => (await fetch("/call", { method: "POST", body: JSON.stringify({ method, params }) })).json();
const send = (message) => viewer.contentWindow.postMessage({ jsonrpc: "2.0", ...message }, "*");
const opened = pass("tools/call", tool);
addEventListener("message", async ({ data }) => {
  if (data?.jsonrpc !== "2.0" || !data.method) return;
  if (data.method === "ui/initialize") {
    const result = { protocolVersion: data.params.protocolVersion, hostInfo: { name: "Claude", version: "1" }, hostCapabilities: { serverTools: {}, openLinks: {} }, hostContext: ${JSON.stringify(context)} };
    send({ id: data.id, result });
  } else if (data.method === "ui/notifications/initialized") {
    send({ method: "ui/notifications/tool-input", params: { arguments: tool.arguments } });
    const { result } = await opened;
    send({ method: "ui/notifications/tool-result", params: result });
    window.answered = true;
  } else if (data.method === "tools/call") {
    const { result, error } = await pass("tools/call", data.params);
    send(error ? { id: data.id, error } : { id: data.id, result });
  } else if (data.id !== undefined) {
    send({ id: data.id, result: {} });
  }
});
</script>`;
}
