#!/usr/bin/env python3
"""A parcad MCP client in one file, for the bench runner and scorer.

`parcad call` is the same three POSTs of JSON (crates/parcad-cli/src/call.rs),
and the shell is the right place for one call; a scoring pass makes hundreds,
so this keeps the socket rather than the process.
"""
import json
import os
import urllib.error
import urllib.request

PROTOCOL = "2026-07-28"


class Refused(Exception):
    """The host answered, and said no. The message is written for whoever caused it."""


class Parcad:
    def __init__(self, port=None, host="127.0.0.1"):
        self.url = f"http://{host}:{port or os.environ.get('PARCAD_HTTP_PORT', '4242')}/mcp"
        self._id = 0
        self._session = None
        self.request("initialize", {
            "protocolVersion": PROTOCOL, "capabilities": {},
            "clientInfo": {"name": "parcad-bench", "version": "1"},
        })
        self._post({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def _post(self, body):
        data = json.dumps(body).encode()
        headers = {"Content-Type": "application/json",
                   "Accept": "application/json, text/event-stream",
                   "MCP-Protocol-Version": PROTOCOL}
        if self._session:
            headers["Mcp-Session-Id"] = self._session
        # SEP-2243: from protocol 2026-07-28 the method, and a tool call's name,
        # are repeated as headers so a proxy can route without reading the body.
        # The host refuses a request without them.
        if body.get("method"):
            headers["Mcp-Method"] = body["method"]
            if body["method"] == "tools/call":
                headers["Mcp-Name"] = body["params"]["name"]
        req = urllib.request.Request(self.url, data=data, headers=headers, method="POST")
        try:
            with urllib.request.urlopen(req, timeout=600) as reply:
                session = reply.headers.get("mcp-session-id")
                if session:
                    self._session = session
                text = reply.read().decode(errors="replace")
        except urllib.error.HTTPError as e:
            text = e.read().decode(errors="replace")
            try:
                raise Refused(json.loads(text)["error"]["message"])
            except (ValueError, KeyError):
                raise Refused(f"the host answered {e.code}: {text.strip()[:400]}")
        if not text.strip():
            return None
        # An event stream when the host cannot answer in one JSON body.
        if text.lstrip().startswith("event:") or text.lstrip().startswith("data:"):
            for line in text.splitlines():
                if line.startswith("data:"):
                    return json.loads(line[5:].strip())
            return None
        return json.loads(text)

    def request(self, method, params):
        self._id += 1
        if method != "initialize":
            params = dict(params, _meta={
                "io.modelcontextprotocol/protocolVersion": PROTOCOL,
                "io.modelcontextprotocol/clientCapabilities": {},
            })
        message = self._post({"jsonrpc": "2.0", "id": self._id, "method": method, "params": params})
        if message is None:
            raise Refused(f"{method}: the host sent an empty reply")
        if "error" in message:
            raise Refused(message["error"].get("message", f"{method} was refused"))
        return message["result"]

    def call(self, tool, **arguments):
        """One tool call. Returns its structured reply; a refusal raises Refused."""
        result = self.request("tools/call", {"name": tool, "arguments": arguments})
        if result.get("isError"):
            raise Refused(_text_of(result))
        if result.get("structuredContent") is not None:
            return result["structuredContent"]
        text = _text_of(result)
        try:
            return json.loads(text)
        except ValueError:
            return {"text": text}


def _text_of(result):
    return "".join(block.get("text", "") for block in result.get("content", [])
                   if isinstance(block, dict))
