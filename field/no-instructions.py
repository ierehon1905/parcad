#!/usr/bin/env python3
"""The server under test, as a client that shows a model no server instructions.

    field/no-instructions.py LISTEN_PORT UPSTREAM_PORT

Forwards everything to the MCP server on UPSTREAM_PORT and drops `instructions`
from its reply to `initialize` and `server/discover`. README.md, "A model that
is shown no instructions", says which clients this stands for.
"""
import http.client
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HOP = {"connection", "keep-alive", "transfer-encoding", "content-length", "host"}
CONNECTS = (b'"initialize"', b'"server/discover"')


def without_instructions(body: bytes) -> bytes:
    def strip(text: str) -> str:
        try:
            message = json.loads(text)
        except ValueError:
            return text
        if isinstance(message, dict) and isinstance(message.get("result"), dict):
            message["result"].pop("instructions", None)
        return json.dumps(message)

    text = body.decode("utf-8")
    if text.lstrip().startswith("{"):
        return strip(text).encode("utf-8")
    # A reply sent as server-sent events carries the message on its data lines.
    lines = []
    for line in text.split("\n"):
        if line.startswith("data:"):
            line = "data: " + strip(line[len("data:"):].lstrip())
        lines.append(line)
    return "\n".join(lines).encode("utf-8")


def proxy(upstream_port: int):
    class Proxy(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_):
            pass

        def relay(self):
            length = int(self.headers.get("content-length") or 0)
            body = self.rfile.read(length) if length else b""
            upstream = http.client.HTTPConnection("127.0.0.1", upstream_port, timeout=600)
            headers = {k: v for k, v in self.headers.items() if k.lower() not in HOP}
            headers["Host"] = f"127.0.0.1:{upstream_port}"
            upstream.request(self.command, self.path, body=body or None, headers=headers)
            reply = upstream.getresponse()
            self.send_response(reply.status)
            for key, value in reply.getheaders():
                if key.lower() not in HOP:
                    self.send_header(key, value)
            if any(connect in body for connect in CONNECTS):
                data = without_instructions(reply.read())
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
            else:
                self.send_header("Transfer-Encoding", "chunked")
                self.end_headers()
                try:
                    while chunk := reply.read1(65536):
                        self.wfile.write(f"{len(chunk):x}\r\n".encode() + chunk + b"\r\n")
                        self.wfile.flush()
                    self.wfile.write(b"0\r\n\r\n")
                except (BrokenPipeError, ConnectionResetError):
                    pass
            upstream.close()

        do_GET = do_POST = do_DELETE = do_OPTIONS = do_PUT = relay

    return Proxy


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), proxy(int(sys.argv[2]))).serve_forever()
